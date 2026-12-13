package de.ralsr.lina.camel;

import de.ralsr.lina.Backend;
import de.ralsr.lina.Lina;
import org.apache.camel.spi.PropertiesComponent;
import de.ralsr.lina.LinaEngine;
import de.ralsr.lina.LinaModuleResolver;
import de.ralsr.lina.LinaRunOptions;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import org.apache.camel.Endpoint;
import org.apache.camel.spi.Metadata;
import org.apache.camel.spi.annotations.Component;
import org.apache.camel.support.DefaultComponent;
import org.apache.camel.support.ResourceHelper;

/**
 * The {@code lina:} component: transforms the message with a Lina script,
 * such as {@code lina:classpath:transforms/order.lina}.
 */
@Component("lina")
public class LinaComponent extends DefaultComponent {

    @Metadata(defaultValue = "true", description = "Sets whether to use resource content cache or not")
    private boolean contentCache = true;
    @Metadata(description = "Whether a script or resource URI may come from the CamelLinaScript or"
            + " CamelLinaResourceUri header. Enabling this lets message senders run code; use with care.")
    private boolean allowTemplateFromHeader;
    @Metadata(label = "advanced", description = "Comma-separated directories scripts may import modules from."
            + " Nothing outside them can be read. An entry classpath:prefix imports modules from the class path"
            + " under prefix, also inside jars.")
    private String moduleRoots;

    private static final String CLASSPATH = "classpath:";
    @Metadata(label = "advanced", description = "The engine compiling scripts; created by the component if not set.")
    private LinaEngine engine;
    @Metadata(label = "advanced", description = "Base run options (clock, logger, limits); the limit options"
            + " below override its limits.")
    private LinaRunOptions runOptions;
    @Metadata(label = "limits", description = "Nested function calls a run may make (0: Lina's default, 10000).")
    private long maxCallDepth;
    @Metadata(label = "limits", description = "Evaluation steps a run may take (0: unlimited).")
    private long maxSteps;
    @Metadata(label = "limits", description = "The longest string a run may build, in bytes (0: 256 MiB).")
    private long maxStringBytes;
    @Metadata(label = "limits", description = "The most items an array or object may hold (0: 10^8).")
    private long maxCollectionLen;
    @Metadata(label = "limits", description = "The most bytes a run's output may have (0: unlimited).")
    private long maxOutputBytes;
    @Metadata(label = "limits",
            description = "The deepest nesting of arrays and objects the JSON reader accepts (0: 1000).")
    private long maxJsonDepth;
    @Metadata(label = "limits", description = "The most heap memory a run may hold, in bytes (0: unlimited).")
    private long maxMemoryBytes;
    @Metadata(label = "limits", javaType = "java.time.Duration",
            description = "Wall-clock time a run may take (0: no limit).")
    private long timeout;
    @Metadata(description = "The time zone of now(): an IANA name, an offset, UTC or system (default UTC).")
    private String timeZone;
    @Metadata(label = "advanced", enums = "ffm,wasm", description = "Where Lina runs: ffm, the native library"
            + " (fastest), or wasm, WebAssembly in Chicory (needs de.ralsr.lina:lina-java-wasm, no native library)."
            + " Default: the lina.backend system property, else ffm.")
    private String backend;
    @Metadata(defaultValue = "false", description = "Allow prop(name) to read Camel's properties component."
            + " Enable only for trusted scripts. Prefer explicit runOptions properties.")
    private boolean resolveProperties;

    private boolean ownsEngine;

    public LinaComponent() {}

    @Override
    protected Endpoint createEndpoint(String uri, String remaining, Map<String, Object> parameters) throws Exception {
        boolean cache = getAndRemoveParameter(parameters, "contentCache", Boolean.class, contentCache);
        LinaEndpoint endpoint = new LinaEndpoint(uri, this, remaining);
        endpoint.setContentCache(cache);
        endpoint.setAllowTemplateFromHeader(allowTemplateFromHeader);
        setProperties(endpoint, parameters);
        if (ResourceHelper.isHttpUri(remaining)) {
            endpoint.setResourceUri(ResourceHelper.appendParameters(remaining, parameters));
        }
        return endpoint;
    }

    /** The engine, created on first use. */
    public synchronized LinaEngine engine() {
        if (engine == null) {
            List<String> locations = moduleRoots == null || moduleRoots.isBlank()
                    ? List.of()
                    : Arrays.stream(moduleRoots.split(",")).map(String::trim).filter(s -> !s.isEmpty()).toList();
            List<Path> roots = locations.stream().filter(s -> !s.startsWith(CLASSPATH)).map(Path::of).toList();
            String[] prefixes = locations.stream().filter(s -> s.startsWith(CLASSPATH))
                    .map(s -> s.substring(CLASSPATH.length())).toArray(String[]::new);
            LinaEngine.Builder builder = Lina.builder().moduleRoots(roots);
            if (prefixes.length > 0) {
                ClassLoader loader = getCamelContext() == null ? null : getCamelContext().getApplicationContextClassLoader();
                builder.moduleResolver(LinaModuleResolver.classpath(
                        loader == null ? LinaComponent.class.getClassLoader() : loader, prefixes));
            }
            if (backend != null && !backend.isBlank()) {
                builder.backend(backend(backend));
            }
            engine = builder.build();
            ownsEngine = true;
        }
        return engine;
    }

    LinaSettings.Limits limits() {
        return new LinaSettings.Limits(maxCallDepth, maxSteps, maxStringBytes, maxCollectionLen, maxOutputBytes,
                maxJsonDepth, maxMemoryBytes, timeout, timeZone);
    }

    LinaRunOptions baseRunOptions() {
        return runOptions != null ? runOptions : LinaSettings.defaults();
    }

    /** The run options of this component: {@code runOptions} with the limit options applied. */
    public LinaRunOptions effectiveRunOptions() {
        return withProperties(limits().apply(baseRunOptions()));
    }

    /**
     * {@code options} with {@code lina::Runtime::prop(name)} answered from Camel's properties
     * component, unless {@code resolveProperties} is off or the options
     * already have a property resolver.
     */
    public LinaRunOptions withProperties(LinaRunOptions options) {
        if (!resolveProperties || options.propertyResolver() != null || getCamelContext() == null) {
            return options;
        }
        PropertiesComponent properties = getCamelContext().getPropertiesComponent();
        return options.toBuilder()
                .propertyResolver(name -> properties.resolveProperty(name).orElse(null))
                .build();
    }

    @Override
    protected synchronized void doStop() throws Exception {
        super.doStop();
        if (ownsEngine && engine != null) {
            engine.close();
            engine = null;
            ownsEngine = false;
        }
    }

    public boolean isContentCache() {
        return contentCache;
    }

    public void setContentCache(boolean contentCache) {
        this.contentCache = contentCache;
    }

    public boolean isAllowTemplateFromHeader() {
        return allowTemplateFromHeader;
    }

    public void setAllowTemplateFromHeader(boolean allowTemplateFromHeader) {
        this.allowTemplateFromHeader = allowTemplateFromHeader;
    }

    public String getModuleRoots() {
        return moduleRoots;
    }

    public void setModuleRoots(String moduleRoots) {
        this.moduleRoots = moduleRoots;
    }

    public LinaEngine getEngine() {
        return engine;
    }

    public synchronized void setEngine(LinaEngine engine) {
        this.engine = engine;
        this.ownsEngine = false;
    }

    public LinaRunOptions getRunOptions() {
        return runOptions;
    }

    public void setRunOptions(LinaRunOptions runOptions) {
        this.runOptions = runOptions;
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

    private static Backend backend(String name) {
        for (Backend candidate : Backend.values()) {
            if (candidate.id().equalsIgnoreCase(name.trim())) {
                return candidate;
            }
        }
        throw new IllegalArgumentException("unknown Lina backend `" + name + "`; use ffm or wasm");
    }

    public String getBackend() {
        return backend;
    }

    public void setBackend(String backend) {
        this.backend = backend;
    }

    public boolean isResolveProperties() {
        return resolveProperties;
    }

    public void setResolveProperties(boolean resolveProperties) {
        this.resolveProperties = resolveProperties;
    }

    public String getTimeZone() {
        return timeZone;
    }

    public void setTimeZone(String timeZone) {
        this.timeZone = timeZone;
    }
}
