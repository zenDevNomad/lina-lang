package de.ralsr.lina.camel;

import de.ralsr.lina.LinaPrograms;
import de.ralsr.lina.LinaResult;
import de.ralsr.lina.LinaRunInfo;
import de.ralsr.lina.LinaRunOptions;
import de.ralsr.lina.LinaScript;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.Map;
import org.apache.camel.Category;
import org.apache.camel.Exchange;
import org.apache.camel.ExchangePattern;
import org.apache.camel.Message;
import org.apache.camel.component.ResourceEndpoint;
import org.apache.camel.spi.UriEndpoint;
import org.apache.camel.spi.UriParam;

/**
 * Runs a Lina script on each exchange. The script is compiled once per
 * endpoint (when the endpoint starts) and shared by all exchanges. The body
 * becomes {@code payload}, headers {@code headers}, exchange properties
 * {@code properties} and exchange variables {@code variables} (see
 * {@link LinaBinding});
 * the output bytes become the body, with the script's output media type as
 * {@code Content-Type}. A script that writes {@code application/java} sets
 * the body to Java objects (maps, lists, strings, numbers, …).
 */
@UriEndpoint(firstVersion = "0.1.0", scheme = "lina", title = "Lina", syntax = "lina:resourceUri",
        producerOnly = true, remote = false, category = {Category.TRANSFORMATION},
        headersClass = LinaConstants.class)
public class LinaEndpoint extends ResourceEndpoint {

    /** Scripts from headers are compiled once per distinct source, up to this many. */
    private static final int HEADER_SCRIPT_CACHE = 64;

    @UriParam(defaultValue = "false", description = "Whether a script or resource URI may come from the"
            + " CamelLinaScript or CamelLinaResourceUri header. Enabling this lets message senders run code.")
    private boolean allowTemplateFromHeader;
    @UriParam(description = "The media type of the body, such as application/xml. Defaults to the Content-Type"
            + " header, then to the script's input directive, then to application/json.")
    private String inputMediaType;
    @UriParam(defaultValue = LinaConstants.HEADERS, label = "advanced",
            description = "The input that holds the message headers; empty to bind none.")
    private String headersInput = LinaConstants.HEADERS;
    @UriParam(defaultValue = LinaConstants.PROPERTIES, label = "advanced",
            description = "The input that holds the exchange properties; empty to bind none.")
    private String propertiesInput = LinaConstants.PROPERTIES;
    @UriParam(defaultValue = LinaConstants.VARIABLES, label = "advanced",
            description = "The input that holds the exchange variables; empty to bind none.")
    private String variablesInput = LinaConstants.VARIABLES;
    @UriParam(label = "limits", description = "Nested function calls a run may make (0: the component's).")
    private long maxCallDepth;
    @UriParam(label = "limits", description = "Evaluation steps a run may take (0: the component's).")
    private long maxSteps;
    @UriParam(label = "limits", description = "The longest string a run may build, in bytes (0: the component's).")
    private long maxStringBytes;
    @UriParam(label = "limits", description = "The most items an array or object may hold (0: the component's).")
    private long maxCollectionLen;
    @UriParam(label = "limits", description = "The most bytes a run's output may have (0: the component's).")
    private long maxOutputBytes;
    @UriParam(label = "limits",
            description = "The deepest nesting of arrays and objects the JSON reader accepts (0: the component's).")
    private long maxJsonDepth;
    @UriParam(label = "limits", description = "The most heap memory a run may hold, in bytes (0: the component's).")
    private long maxMemoryBytes;
    @UriParam(label = "limits", javaType = "java.time.Duration",
            description = "Wall-clock time a run may take (0: the component's).")
    private long timeout;
    @UriParam(description = "The time zone of now(); defaults to the component's, else UTC.")
    private String timeZone;

    private volatile LinaScript script;
    private volatile LinaRunOptions runOptions;
    private final Map<String, LinaScript> headerScripts = new LinkedHashMap<>(16, 0.75f, true) {
        @Override
        protected boolean removeEldestEntry(Map.Entry<String, LinaScript> eldest) {
            // An evicted script may still be running; it is freed once unreachable.
            return size() > HEADER_SCRIPT_CACHE;
        }
    };

    public LinaEndpoint() {}

    public LinaEndpoint(String uri, LinaComponent component, String resourceUri) {
        super(uri, component, resourceUri);
    }

    @Override
    public LinaComponent getComponent() {
        return (LinaComponent) super.getComponent();
    }

    @Override
    public boolean isRemote() {
        return false;
    }

    @Override
    public ExchangePattern getExchangePattern() {
        return ExchangePattern.InOut;
    }

    @Override
    protected String createEndpointUri() {
        return "lina:" + getResourceUri();
    }

    @Override
    protected void doStart() throws Exception {
        super.doStart();
        runOptions = getComponent().withProperties(limits().apply(getComponent().baseRunOptions()));
        if (!allowTemplateFromHeader) {
            // Fail at start-up, not on the first message, if the script does not compile.
            if (isContentCache()) {
                script();
            } else {
                compileResource().close();
            }
        }
    }

    @Override
    protected void doStop() throws Exception {
        super.doStop();
        clearScripts();
    }

    /**
     * Drops the compiled scripts so the next exchange recompiles the resource.
     * Runs in progress keep their script; it is freed once unreachable.
     */
    @Override
    public void clearContentCache() {
        super.clearContentCache();
        getInternalLock().lock();
        try {
            script = null;
            headerScripts.clear();
        } finally {
            getInternalLock().unlock();
        }
    }

    /** Frees the compiled scripts; no exchange is in flight once the endpoint stops. */
    private void clearScripts() {
        getInternalLock().lock();
        try {
            if (script != null) {
                script.close();
                script = null;
            }
            headerScripts.values().forEach(LinaScript::close);
            headerScripts.clear();
        } finally {
            getInternalLock().unlock();
        }
    }

    LinaSettings.Limits limits() {
        return new LinaSettings.Limits(maxCallDepth, maxSteps, maxStringBytes, maxCollectionLen, maxOutputBytes,
                maxJsonDepth, maxMemoryBytes, timeout, timeZone)
                .orElse(getComponent().limits());
    }

    /** The endpoint's compiled script, compiled once and cached. */
    LinaScript script() throws IOException {
        LinaScript current = script;
        if (current != null) {
            return current;
        }
        getInternalLock().lock();
        try {
            if (script == null) {
                script = compileResource();
            }
            return script;
        } finally {
            getInternalLock().unlock();
        }
    }

    private LinaScript compileResource() throws IOException {
        String source;
        try (InputStream in = getResourceAsInputStream()) {
            source = new String(in.readAllBytes(), StandardCharsets.UTF_8);
        }
        return LinaPrograms.loadOrCompile(getComponent().engine(), source, getResourceUri(), runOptions.limits());
    }

    private LinaScript headerScript(String source) {
        getInternalLock().lock();
        try {
            LinaScript cached = headerScripts.get(source);
            if (cached == null) {
                cached = LinaPrograms.loadOrCompile(getComponent().engine(), source,
                        "<header " + LinaConstants.LINA_SCRIPT + ">", runOptions.limits());
                headerScripts.put(source, cached);
            }
            return cached;
        } finally {
            getInternalLock().unlock();
        }
    }

    LinaEndpoint findOrCreateEndpoint(String uri, String newResourceUri) {
        String newUri = uri.replace(getResourceUri(), newResourceUri);
        return getCamelContext().getEndpoint(newUri, LinaEndpoint.class);
    }

    @Override
    protected void onExchange(Exchange exchange) throws Exception {
        Message message = exchange.getMessage();
        LinaScript current = null;
        boolean transientScript = false;
        if (allowTemplateFromHeader) {
            String uri = message.getHeader(LinaConstants.LINA_RESOURCE_URI, String.class);
            if (uri != null) {
                message.removeHeader(LinaConstants.LINA_RESOURCE_URI);
                findOrCreateEndpoint(getEndpointUri(), uri).onExchange(exchange);
                return;
            }
            String source = message.getHeader(LinaConstants.LINA_SCRIPT, String.class);
            if (source != null) {
                message.removeHeader(LinaConstants.LINA_SCRIPT);
                current = headerScript(source);
            }
        }
        if (current == null) {
            if (isContentCache()) {
                current = script();
            } else {
                // Without the content cache the resource is read and compiled per exchange.
                current = compileResource();
                transientScript = true;
            }
        }
        try {
            LinaBinding binding = new LinaBinding(inputMediaType, headersInput, propertiesInput, variablesInput);
            // Java output is one value, so a stream body is read whole.
            InputStream stream = current.writesValue() ? null : binding.streamedPayload(exchange, current);
            if (stream != null) {
                // A stream body is read record by record when the script streams.
                ByteArrayOutputStream out = new ByteArrayOutputStream();
                LinaRunInfo info = current.run(binding.inputs(exchange, current, false), stream,
                        binding.mediaType(message, current), out, runOptions);
                message.setBody(out.toByteArray());
                message.setHeader(Exchange.CONTENT_TYPE, info.mediaType());
            } else {
                LinaResult result = current.run(binding.inputs(exchange, current), runOptions);
                message.setBody(result.isValue() ? result.value() : result.bytes());
                message.setHeader(Exchange.CONTENT_TYPE, LinaBinding.contentType(result));
            }
        } finally {
            if (transientScript) {
                current.close();
            }
        }
    }

    public boolean isAllowTemplateFromHeader() {
        return allowTemplateFromHeader;
    }

    public void setAllowTemplateFromHeader(boolean allowTemplateFromHeader) {
        this.allowTemplateFromHeader = allowTemplateFromHeader;
    }

    public String getInputMediaType() {
        return inputMediaType;
    }

    public void setInputMediaType(String inputMediaType) {
        this.inputMediaType = inputMediaType;
    }

    public String getHeadersInput() {
        return headersInput;
    }

    public void setHeadersInput(String headersInput) {
        this.headersInput = headersInput;
    }

    public String getPropertiesInput() {
        return propertiesInput;
    }

    public void setPropertiesInput(String propertiesInput) {
        this.propertiesInput = propertiesInput;
    }

    public String getVariablesInput() {
        return variablesInput;
    }

    public void setVariablesInput(String variablesInput) {
        this.variablesInput = variablesInput;
    }

    public long getMaxCallDepth() {
        return maxCallDepth;
    }

    public void setMaxCallDepth(long maxCallDepth) {
        this.maxCallDepth = maxCallDepth;
    }

    public long getMaxSteps() {
        return maxSteps;
    }

    public void setMaxSteps(long maxSteps) {
        this.maxSteps = maxSteps;
    }

    public long getMaxStringBytes() {
        return maxStringBytes;
    }

    public void setMaxStringBytes(long maxStringBytes) {
        this.maxStringBytes = maxStringBytes;
    }

    public long getMaxCollectionLen() {
        return maxCollectionLen;
    }

    public void setMaxCollectionLen(long maxCollectionLen) {
        this.maxCollectionLen = maxCollectionLen;
    }

    public long getMaxOutputBytes() {
        return maxOutputBytes;
    }

    public void setMaxOutputBytes(long maxOutputBytes) {
        this.maxOutputBytes = maxOutputBytes;
    }

    public long getMaxJsonDepth() {
        return maxJsonDepth;
    }

    public void setMaxJsonDepth(long maxJsonDepth) {
        this.maxJsonDepth = maxJsonDepth;
    }

    public long getMaxMemoryBytes() {
        return maxMemoryBytes;
    }

    public void setMaxMemoryBytes(long maxMemoryBytes) {
        this.maxMemoryBytes = maxMemoryBytes;
    }

    public long getTimeout() {
        return timeout;
    }

    public void setTimeout(long timeout) {
        this.timeout = timeout;
    }

    public String getTimeZone() {
        return timeZone;
    }

    public void setTimeZone(String timeZone) {
        this.timeZone = timeZone;
    }
}
