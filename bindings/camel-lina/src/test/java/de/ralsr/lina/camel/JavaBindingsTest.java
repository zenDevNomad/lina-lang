package de.ralsr.lina.camel;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertInstanceOf;

import java.math.BigDecimal;
import java.nio.charset.StandardCharsets;
import java.time.LocalDate;
import java.util.List;
import java.util.Map;
import java.util.Properties;
import org.apache.camel.Exchange;
import org.apache.camel.builder.RouteBuilder;
import org.apache.camel.component.mock.MockEndpoint;
import org.apache.camel.test.junit6.CamelTestSupport;
import org.junit.jupiter.api.Test;

/** Headers, exchange properties and variables as inputs, Camel properties for prop(), and Java values in and out. */
class JavaBindingsTest extends CamelTestSupport {

    @Override
    protected Properties useOverridePropertiesWithPropertiesComponent() {
        Properties properties = new Properties();
        properties.setProperty("lina.host", "orders.example.org");
        return properties;
    }

    @Override
    protected RouteBuilder createRouteBuilder() {
        return new RouteBuilder() {
            @Override
            public void configure() {
                getContext().getComponent("lina", LinaComponent.class).setResolveProperties(true);
                from("direct:inputs")
                        .transform().language("lina", """
                                %lina 0.1
                                import prop from lina::Runtime
                                output application/json indent=false
                                ---
                                {
                                  trace: headers.trace,
                                  retries: headers.retries + 1,
                                  customer: properties.customer.name,
                                  step: variables.step,
                                  host: prop("lina.host"),
                                  missing: prop("lina.missing") ?? "none"
                                }""")
                        .to("mock:out");
                from("direct:java").to("lina:classpath:transforms/java-out.lina").to("mock:out");
                from("direct:language")
                        .transform().language("lina", "%lina 0.1\nimport prop from lina::Runtime\n"
                                + "output application/java\n---\n"
                                + "{ n: sizeOf(payload), first: payload[0], prop: prop('lina.host') }")
                        .to("mock:out");
                from("direct:predicate")
                        .filter().language("lina", "%lina 0.1\noutput application/java\n---\npayload.vip")
                        .to("mock:vip");
            }
        };
    }

    private Object body(MockEndpoint out) {
        return out.getExchanges().get(out.getExchanges().size() - 1).getMessage().getBody();
    }

    private static String text(Object body) {
        return body instanceof byte[] bytes ? new String(bytes, StandardCharsets.UTF_8) : String.valueOf(body);
    }

    @Test
    void headersPropertiesVariablesAndCamelProperties() throws Exception {
        MockEndpoint out = getMockEndpoint("mock:out");
        out.expectedMessageCount(1);
        template.send("direct:inputs", exchange -> {
            exchange.getMessage().setBody("{}");
            exchange.getMessage().setHeader("trace", "t-1");
            exchange.getMessage().setHeader("retries", 2);
            exchange.setProperty("customer", Map.of("name", "Ada"));
            exchange.setVariable("step", "variable");
        });
        out.assertIsSatisfied();
        assertEquals("{\"trace\":\"t-1\",\"retries\":3,\"customer\":\"Ada\",\"step\":\"variable\","
                + "\"host\":\"orders.example.org\",\"missing\":\"none\"}", text(body(out)));
    }

    @Test
    void javaBodiesAndJavaOutput() throws Exception {
        MockEndpoint out = getMockEndpoint("mock:out");
        out.expectedMessageCount(1);
        out.expectedHeaderReceived(Exchange.CONTENT_TYPE, "application/java");
        template.sendBody("direct:java", Map.of(
                "orders", List.of(Map.of("id", "A", "amount", new BigDecimal("2.50")),
                        Map.of("id", "B", "amount", 10)),
                "due", LocalDate.of(2026, 10, 20)));
        out.assertIsSatisfied();
        Map<?, ?> body = assertInstanceOf(Map.class, body(out));
        assertEquals(List.of("A", "B"), body.get("ids"));
        assertEquals(0, new BigDecimal("12.5").compareTo(new BigDecimal(body.get("total").toString())));
        assertEquals(LocalDate.of(2026, 10, 20), body.get("due"));
    }

    @Test
    void theLanguageReturnsJavaObjects() throws Exception {
        MockEndpoint out = getMockEndpoint("mock:out");
        out.expectedMessageCount(1);
        template.sendBody("direct:language", List.of("x", "y"));
        out.assertIsSatisfied();
        assertEquals(Map.of("n", 2, "first", "x", "prop", "orders.example.org"), body(out));
    }

    @Test
    void javaPredicatesMatchOnTrue() throws Exception {
        MockEndpoint vip = getMockEndpoint("mock:vip");
        vip.expectedMessageCount(1);
        template.sendBody("direct:predicate", Map.of("vip", true));
        template.sendBody("direct:predicate", Map.of("vip", false));
        template.sendBody("direct:predicate", Map.of());
        vip.assertIsSatisfied();
    }
}
