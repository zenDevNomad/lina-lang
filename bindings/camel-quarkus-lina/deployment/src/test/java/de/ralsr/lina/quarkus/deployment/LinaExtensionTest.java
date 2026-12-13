package de.ralsr.lina.quarkus.deployment;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import de.ralsr.lina.LinaException;
import de.ralsr.lina.camel.LinaComponent;
import io.quarkus.test.QuarkusExtensionTest;
import jakarta.inject.Inject;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import org.apache.camel.CamelContext;
import org.apache.camel.CamelExecutionException;
import org.apache.camel.ProducerTemplate;
import org.apache.camel.builder.RouteBuilder;
import org.jboss.shrinkwrap.api.asset.StringAsset;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.extension.RegisterExtension;

/** quarkus.lina.* reaches the component; validated scripts are listed and runnable. */
class LinaExtensionTest {

    @RegisterExtension
    static final QuarkusExtensionTest TEST = new QuarkusExtensionTest()
            .withApplicationRoot(jar -> jar
                    .addClass(Routes.class)
                    .addAsResource(new StringAsset("%lina 0.1\n---\n{ doubled: payload.n * 2 }\n"),
                            "transforms/double.lina")
                    .addAsResource(new StringAsset("%lina 0.1\nvar f = (n) -> f(n + 1) + 1\n---\nf(1)\n"),
                            "transforms/runaway.lina")
                    .addAsResource(new StringAsset("%lina 0.1\nimport prop from lina::Runtime\n---\n"
                            + "{ host: prop('app.host'), other: prop('app.private'), step: properties.step }\n"), "transforms/config.lina")
                    // A draft that does not compile, skipped by the exclude pattern.
                    .addAsResource(new StringAsset("%lina 0.1\n---\npayload.\n"), "transforms/draft.lina")
                    .addAsResource(new StringAsset("""
                            quarkus.lina.max-call-depth=42
                            quarkus.lina.timeout=5s
                            quarkus.lina.time-zone=Europe/Vienna
                            quarkus.lina.validation.exclude=**/draft.lina
                            app.host=quarkus.example
                            app.private=not-for-scripts
                            quarkus.lina.properties."app.host"=${app.host}
                            """), "application.properties"));

    public static class Routes extends RouteBuilder {
        @Override
        public void configure() {
            from("direct:double").to("lina:classpath:transforms/double.lina");
            from("direct:runaway").to("lina:classpath:transforms/runaway.lina");
            from("direct:config").setProperty("step", constant("one")).to("lina:classpath:transforms/config.lina");
            from("direct:expression").transform().language("lina", "%lina 0.1\n---\npayload.n + 1");
        }
    }

    @Inject
    CamelContext context;

    @Inject
    ProducerTemplate template;

    @Test
    void configuresTheComponent() {
        LinaComponent component = context.getComponent("lina", LinaComponent.class);
        assertEquals(42, component.getMaxCallDepth());
        assertEquals(5000, component.getTimeout());
        assertEquals("Europe/Vienna", component.getTimeZone());
    }

    @Test
    void runsRoutes() {
        String out = new String(template.requestBody("direct:double", "{\"n\": 21}", byte[].class),
                StandardCharsets.UTF_8);
        assertEquals("{\"doubled\":42}", out.replaceAll("\\s+", ""));
        assertEquals("3", template.requestBody("direct:expression", "{\"n\": 2}", String.class).strip());
    }

    @Test
    void sharesOnlyExplicitApplicationProperties() {
        String out = new String(template.requestBody("direct:config", "{}", byte[].class), StandardCharsets.UTF_8);
        assertEquals("{\"host\":\"quarkus.example\",\"other\":null,\"step\":\"one\"}", out.replaceAll("\\s+", ""));
    }

    @Test
    void appliesTheConfiguredLimits() {
        CamelExecutionException failure = assertThrows(CamelExecutionException.class,
                () -> template.requestBody("direct:runaway", "{}"));
        LinaException error = assertInstanceOf(LinaException.class, failure.getCause());
        assertEquals("LR010", error.code());
        assertTrue(error.detail().contains("42"), error.detail());
    }

    @Test
    void addsTheCompiledPrograms() throws Exception {
        String source = "%lina 0.1\n---\n{ doubled: payload.n * 2 }\n";
        try (InputStream in = Thread.currentThread().getContextClassLoader()
                .getResourceAsStream(de.ralsr.lina.LinaPrograms.resourceName(source))) {
            assertNotNull(in, "the compiled program of transforms/double.lina");
            try (de.ralsr.lina.LinaEngine engine = de.ralsr.lina.Lina.engine();
                 de.ralsr.lina.LinaScript script = engine.load(in.readAllBytes())) {
                assertEquals("{\"doubled\":4}",
                        script.run(de.ralsr.lina.LinaInput.json("{\"n\": 2}")).text().replaceAll("\\s+", ""));
            }
        }
    }

    @Test
    void listsTheValidatedScripts() throws Exception {
        try (InputStream in = Thread.currentThread().getContextClassLoader()
                .getResourceAsStream(LinaProcessor.SCRIPT_LIST)) {
            assertNotNull(in);
            String list = new String(in.readAllBytes(), StandardCharsets.UTF_8);
            assertEquals("transforms/config.lina\ntransforms/double.lina\ntransforms/runaway.lina\n", list);
        }
    }
}
