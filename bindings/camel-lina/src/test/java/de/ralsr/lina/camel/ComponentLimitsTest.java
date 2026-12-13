package de.ralsr.lina.camel;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;
import static org.junit.jupiter.api.Assertions.assertThrows;

import de.ralsr.lina.LinaException;
import java.util.Properties;
import org.apache.camel.CamelContext;
import org.apache.camel.CamelExecutionException;
import org.apache.camel.builder.RouteBuilder;
import org.apache.camel.test.junit6.CamelTestSupport;
import org.junit.jupiter.api.Test;

/** Limits set on the component apply to its endpoints and to the language. */
class ComponentLimitsTest extends CamelTestSupport {
    static final String RUNAWAY = "%lina 0.1\nvar f = (n) -> f(n + 1) + 1\n---\nf(1)";

    @Override
    protected CamelContext createCamelContext() throws Exception {
        CamelContext context = super.createCamelContext();
        LinaComponent lina = new LinaComponent();
        lina.setMaxCallDepth(25);
        Properties properties = new Properties();
        properties.setProperty("private.setting", "not-for-scripts");
        context.getPropertiesComponent().setInitialProperties(properties);
        context.addComponent("lina", lina);
        return context;
    }

    @Override
    protected RouteBuilder createRouteBuilder() {
        return new RouteBuilder() {
            @Override
            public void configure() {
                from("direct:endpoint").to("lina:classpath:transforms/runaway.lina");
                from("direct:language").transform().language("lina", RUNAWAY);
                from("direct:private").transform().language("lina",
                        "import prop from lina::Runtime\n---\nprop('private.setting') default 'hidden'");
            }
        };
    }

    @Test
    void propertiesArePrivateByDefault() {
        assertEquals("not-for-scripts", context.getPropertiesComponent().resolveProperty("private.setting").orElseThrow());
        assertEquals("\"hidden\"", template.requestBody("direct:private", "{}", String.class).strip());
    }

    @Test
    void endpointAndLanguageUseTheComponentLimits() {
        for (String uri : new String[] {"direct:endpoint", "direct:language"}) {
            CamelExecutionException failure = assertThrows(CamelExecutionException.class,
                    () -> template.sendBody(uri, "{\"start\": 1}"));
            LinaException error = assertInstanceOf(LinaException.class, failure.getCause());
            assertEquals("LR010", error.code());
            assertEquals(true, error.detail().contains("25"), error.detail());
        }
    }
}
