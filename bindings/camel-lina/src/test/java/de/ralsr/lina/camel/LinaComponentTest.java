package de.ralsr.lina.camel;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import de.ralsr.lina.LinaException;
import de.ralsr.lina.LinaLimits;
import de.ralsr.lina.LinaPrograms;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import org.apache.camel.CamelExecutionException;
import org.apache.camel.Exchange;
import org.apache.camel.builder.RouteBuilder;
import org.apache.camel.component.mock.MockEndpoint;
import org.apache.camel.impl.DefaultCamelContext;
import org.apache.camel.test.junit6.CamelTestSupport;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class LinaComponentTest extends CamelTestSupport {
    static final String ORDER = "{\"id\": \"A-1\", \"items\": [{\"price\": 2.5, \"quantity\": 2}, {\"price\": 10, \"quantity\": 1}]}";

    @TempDir
    static Path dir;

    static String compact(Object body) {
        String text = body instanceof byte[] bytes ? new String(bytes, StandardCharsets.UTF_8) : String.valueOf(body);
        return text.replaceAll("\\s+", "");
    }

    @Override
    protected RouteBuilder createRouteBuilder() throws Exception {
        Path script = dir.resolve("double.lina");
        Files.writeString(script, "%lina 0.1\n---\npayload map ((i) -> i * 2)");
        return new RouteBuilder() {
            @Override
            public void configure() {
                from("direct:order").to("lina:classpath:transforms/order.lina").to("mock:out");
                from("direct:file").to("lina:file:" + script).to("mock:out");
                from("direct:inline").to("lina:inline?allowTemplateFromHeader=true").to("mock:out");
                from("direct:limited").to("lina:classpath:transforms/runaway.lina?maxCallDepth=50");
                from("direct:declared").to("lina:classpath:transforms/order.lina?inputMediaType=application/json");
                from("direct:transform")
                        .transform().language("lina", "%lina 0.1\n---\n{ id: payload.id, n: sizeOf(payload.items) }")
                        .to("mock:out");
                from("direct:filter")
                        .filter().language("lina", "%lina 0.1\n---\npayload.vip == true")
                        .to("mock:vip");
            }
        };
    }

    @Test
    void transformsTheBodyWithAClasspathScript() throws Exception {
        MockEndpoint out = getMockEndpoint("mock:out");
        out.expectedMessageCount(1);
        out.expectedHeaderReceived(Exchange.CONTENT_TYPE, "application/json");
        template.sendBodyAndHeader("direct:order", ORDER, "channel", "web");
        out.assertIsSatisfied();
        Object body = out.getExchanges().get(0).getMessage().getBody();
        assertInstanceOf(byte[].class, body);
        assertEquals("{\"orderId\":\"A-1\",\"total\":15,\"channel\":\"web\",\"customer\":null}", compact(body));
    }

    @Test
    void bindsExchangeProperties() throws Exception {
        MockEndpoint out = getMockEndpoint("mock:out");
        out.expectedMessageCount(1);
        template.send("direct:order", exchange -> {
            exchange.getMessage().setBody(ORDER.getBytes(StandardCharsets.UTF_8));
            exchange.getMessage().setHeader(Exchange.CONTENT_TYPE, "application/json; charset=UTF-8");
            exchange.setProperty("customer", Map.of("name", "Ada", "tags", List.of("vip")));
        });
        out.assertIsSatisfied();
        String body = compact(out.getExchanges().get(0).getMessage().getBody());
        assertTrue(body.contains("\"customer\":{"), body);
        assertTrue(body.contains("\"name\":\"Ada\""), body);
        assertTrue(body.contains("\"channel\":\"unknown\""), body);
    }

    @Test
    void runsFileScripts() throws Exception {
        MockEndpoint out = getMockEndpoint("mock:out");
        out.expectedMessageCount(1);
        template.sendBody("direct:file", "[1, 2, 3]");
        out.assertIsSatisfied();
        assertEquals("[2,4,6]", compact(out.getExchanges().get(0).getMessage().getBody()));
    }

    /**
     * The native value type is how lina-java hands values to the engine, not
     * a data format a sender names: like application/java, it is not taken
     * from the Content-Type header.
     */
    @Test
    void aContentTypeOfNativeValuesIsNotTakenFromTheHeader() throws Exception {
        MockEndpoint out = getMockEndpoint("mock:out");
        out.expectedMessageCount(1);
        template.sendBodyAndHeader("direct:file", "[1, 2, 3]", Exchange.CONTENT_TYPE,
                "application/vnd.lina.value");
        out.assertIsSatisfied();
        assertEquals("[2,4,6]", compact(out.getExchanges().get(0).getMessage().getBody()));
    }

    @Test
    void runsScriptsFromAHeaderWhenAllowed() throws Exception {
        MockEndpoint out = getMockEndpoint("mock:out");
        out.expectedMessageCount(2);
        for (int i = 0; i < 2; i++) {
            template.sendBodyAndHeader("direct:inline", "{\"a\": 41}", LinaConstants.LINA_SCRIPT,
                    "%lina 0.1\n---\n{ b: payload.a + 1 }");
        }
        out.assertIsSatisfied();
        assertEquals("{\"b\":42}", compact(out.getExchanges().get(1).getMessage().getBody()));
        assertEquals(null, out.getExchanges().get(1).getMessage().getHeader(LinaConstants.LINA_SCRIPT));
    }

    @Test
    void limitsStopRunawayScriptsWithTypedErrors() {
        CamelExecutionException failure = assertThrows(CamelExecutionException.class,
                () -> template.sendBody("direct:limited", "{\"start\": 1}"));
        LinaException error = assertInstanceOf(LinaException.class, failure.getCause());
        assertEquals("LR010", error.code());
        // The context keeps working.
        assertEquals("[2]", compact(template.requestBody("direct:file", "[1]")));
    }

    @Test
    void scriptErrorsCarryCodes() {
        CamelExecutionException failure = assertThrows(CamelExecutionException.class,
                () -> template.sendBody("direct:declared", "{not json"));
        assertEquals("LR007", assertInstanceOf(LinaException.class, failure.getCause()).code());
    }

    @Test
    void concurrentExchangesShareTheCompiledScript() throws Exception {
        ExecutorService pool = Executors.newFixedThreadPool(16);
        try {
            List<Future<String>> results = new java.util.ArrayList<>();
            for (int i = 0; i < 200; i++) {
                results.add(pool.submit(() -> compact(template.requestBody("direct:file", "[1, 2]"))));
            }
            for (Future<String> result : results) {
                assertEquals("[2,4]", result.get());
            }
        } finally {
            pool.shutdownNow();
        }
    }

    @Test
    void languageTransforms() throws Exception {
        MockEndpoint out = getMockEndpoint("mock:out");
        out.expectedMessageCount(1);
        template.sendBody("direct:transform", ORDER);
        out.assertIsSatisfied();
        Object body = out.getExchanges().get(0).getMessage().getBody();
        assertInstanceOf(String.class, body);
        assertEquals("{\"id\":\"A-1\",\"n\":2}", compact(body));
    }

    @Test
    void languagePredicatesFilter() throws Exception {
        MockEndpoint vip = getMockEndpoint("mock:vip");
        vip.expectedMessageCount(1);
        template.sendBody("direct:filter", "{\"vip\": true}");
        template.sendBody("direct:filter", "{\"vip\": false}");
        template.sendBody("direct:filter", "{}");
        vip.assertIsSatisfied();
    }

    @Test
    void routesWithBrokenScriptsFailToStart() throws Exception {
        try (DefaultCamelContext broken = new DefaultCamelContext()) {
            broken.addRoutes(new RouteBuilder() {
                @Override
                public void configure() {
                    from("direct:broken").to("lina:classpath:transforms/broken.lina");
                }
            });
            Exception failure = assertThrows(Exception.class, broken::start);
            Throwable cause = failure;
            while (cause != null && !(cause instanceof LinaException)) {
                cause = cause.getCause();
            }
            LinaException error = assertInstanceOf(LinaException.class, cause, String.valueOf(failure));
            assertEquals("LP001", error.code());
            assertEquals(3, error.line());
            assertEquals("classpath:transforms/broken.lina", error.module());
        }
    }

    @Test
    void streamBodiesAreReadRecordByRecord() {
        Object doubled = template.requestBody("direct:file",
                new java.io.ByteArrayInputStream("[1, 2, 3]".getBytes(StandardCharsets.UTF_8)));
        assertEquals("[2,4,6]", compact(doubled));
    }

    @Test
    void precompiledProgramsAreLoaded() throws Exception {
        String source = "%lina 0.1\n---\n{ loaded: true }";
        byte[] program;
        try (de.ralsr.lina.LinaEngine engine = de.ralsr.lina.Lina.engine();
             de.ralsr.lina.LinaScript script = engine.compile(source, "precompiled.lina")) {
            program = script.toBytes();
        }
        Path classes = dir.resolve("classes");
        Path resource = classes.resolve(LinaPrograms.resourceName(source));
        Files.createDirectories(resource.getParent());
        Files.write(resource, program);
        ClassLoader previous = Thread.currentThread().getContextClassLoader();
        try (java.net.URLClassLoader loader = new java.net.URLClassLoader(
                new java.net.URL[] {classes.toUri().toURL()}, previous)) {
            Thread.currentThread().setContextClassLoader(loader);
            try (de.ralsr.lina.LinaEngine engine = de.ralsr.lina.Lina.engine();
                 de.ralsr.lina.LinaScript script = LinaPrograms.loadOrCompile(engine, source, "other-name.lina", LinaLimits.defaults())) {
                assertEquals("{\"loaded\":true}", compact(script.run(java.util.Map.of()).text()));
            }
            // A damaged program falls back to compiling.
            Files.write(resource, java.util.Arrays.copyOf(program, 10));
            try (de.ralsr.lina.LinaEngine engine = de.ralsr.lina.Lina.engine()) {
                LinaLimits tiny = LinaLimits.builder().maxMemoryBytes(1).build();
                LinaException error = assertThrows(LinaException.class,
                        () -> LinaPrograms.loadOrCompile(engine, source, "limited.lina", tiny));
                assertEquals("LR010", error.code());
            }
            try (de.ralsr.lina.LinaEngine engine = de.ralsr.lina.Lina.engine();
                 de.ralsr.lina.LinaScript script = LinaPrograms.loadOrCompile(engine, source, "other-name.lina", LinaLimits.defaults())) {
                assertEquals("{\"loaded\":true}", compact(script.run(java.util.Map.of()).text()));
            }
        } finally {
            Thread.currentThread().setContextClassLoader(previous);
        }
    }

    @Test
    void theLanguageRunsInlineScripts() {
        Object out = context.resolveLanguage("lina")
                .createExpression("%lina 0.1\noutput application/json\n---\n{ n: sizeOf(payload.items) }")
                .evaluate(new org.apache.camel.support.DefaultExchange(context), String.class);
        // Without a body, payload is null, and so are payload.items and its size.
        assertEquals("{\"n\":null}", compact(out));
    }
}
