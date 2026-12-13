package de.ralsr.lina.quarkus.deployment;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertThrows;

import de.ralsr.lina.Backend;
import de.ralsr.lina.LinaException;
import de.ralsr.lina.camel.LinaComponent;
import io.quarkus.test.QuarkusExtensionTest;
import jakarta.inject.Inject;
import java.nio.charset.StandardCharsets;
import org.apache.camel.CamelContext;
import org.apache.camel.CamelExecutionException;
import org.apache.camel.ProducerTemplate;
import org.apache.camel.builder.RouteBuilder;
import org.jboss.shrinkwrap.api.asset.StringAsset;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.extension.RegisterExtension;

/** quarkus.lina.backend=wasm: routes run on Chicory and load the programs the build compiled. */
class LinaWasmBackendTest {

    @RegisterExtension
    static final QuarkusExtensionTest TEST = new QuarkusExtensionTest()
            .withApplicationRoot(jar -> jar
                    .addClass(Routes.class)
                    .addAsResource(new StringAsset(
                            "%lina 0.1\nimport prop from lina::Runtime\n---\n{ doubled: payload.n * 2, host: prop('app.host') }\n"),
                            "transforms/double.lina")
                    .addAsResource(new StringAsset("%lina 0.1\nvar f = (n) -> f(n + 1) + 1\n---\nf(1)\n"),
                            "transforms/runaway.lina")
                    .addAsResource(new StringAsset("""
                            quarkus.lina.backend=wasm
                            quarkus.lina.max-call-depth=42
                            quarkus.lina.timeout=0s
                            app.host=wasm.example
                            quarkus.lina.properties."app.host"=${app.host}
                            """), "application.properties"));

    public static class Routes extends RouteBuilder {
        @Override
        public void configure() {
            from("direct:double").to("lina:classpath:transforms/double.lina");
            from("direct:runaway").to("lina:classpath:transforms/runaway.lina");
        }
    }

    @Inject
    CamelContext context;

    @Inject
    ProducerTemplate template;

    @Test
    void theEngineRunsOnWebAssembly() {
        LinaComponent component = context.getComponent("lina", LinaComponent.class);
        assertEquals(0, component.getTimeout());
        assertEquals("wasm", component.getBackend());
        assertEquals(Backend.WASM, component.engine().backend());
    }

    @Test
    void runsRoutesWithLimitsAndProperties() {
        String out = new String(template.requestBody("direct:double", "{\"n\": 21}", byte[].class),
                StandardCharsets.UTF_8);
        assertEquals("{\"doubled\":42,\"host\":\"wasm.example\"}", out.replaceAll("\\s+", ""));
        CamelExecutionException failure = assertThrows(CamelExecutionException.class,
                () -> template.requestBody("direct:runaway", "{}"));
        LinaException error = assertInstanceOf(LinaException.class, failure.getCause());
        assertEquals("LR010", error.code());
    }
}
