package de.ralsr.lina.camel;

import static org.junit.jupiter.api.Assertions.assertEquals;

import org.apache.camel.CamelContext;
import org.apache.camel.builder.RouteBuilder;
import org.apache.camel.test.junit6.CamelTestSupport;
import org.junit.jupiter.api.Test;

/** A {@code classpath:} module root imports modules from the class path. */
class ClasspathModulesTest extends CamelTestSupport {
    @Override
    protected CamelContext createCamelContext() throws Exception {
        CamelContext context = super.createCamelContext();
        LinaComponent lina = new LinaComponent();
        lina.setModuleRoots("classpath:modules");
        context.addComponent("lina", lina);
        return context;
    }

    @Override
    protected RouteBuilder createRouteBuilder() {
        return new RouteBuilder() {
            @Override
            public void configure() {
                from("direct:fees").to("lina:classpath:transforms/fees.lina");
            }
        };
    }

    @Test
    void scriptsImportClasspathModules() {
        String out = template.requestBody("direct:fees", "{\"amount\": 100}", String.class);
        assertEquals("{\n  \"fee\": 2\n}", out);
    }
}
