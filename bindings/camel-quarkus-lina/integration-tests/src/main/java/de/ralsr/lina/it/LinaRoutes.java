package de.ralsr.lina.it;

import org.apache.camel.builder.RouteBuilder;

/** Sample routes: an endpoint transform, a language predicate, and a runaway script. */
public class LinaRoutes extends RouteBuilder {
    @Override
    public void configure() {
        from("direct:order")
                .to("lina:classpath:transforms/order.lina");

        from("direct:classify")
                .choice()
                    .when().language("lina", "resource:classpath:transforms/is-vip.lina")
                        .setBody(constant("vip"))
                    .otherwise()
                        .setBody(constant("regular"));

        from("direct:runaway")
                .to("lina:classpath:transforms/runaway.lina");
    }
}
