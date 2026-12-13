package de.ralsr.lina.it;

import de.ralsr.lina.LinaException;
import jakarta.inject.Inject;
import jakarta.ws.rs.Consumes;
import jakarta.ws.rs.HeaderParam;
import jakarta.ws.rs.POST;
import jakarta.ws.rs.Path;
import jakarta.ws.rs.Produces;
import jakarta.ws.rs.core.MediaType;
import jakarta.ws.rs.core.Response;
import java.util.Map;
import org.apache.camel.CamelExecutionException;
import org.apache.camel.Exchange;
import org.apache.camel.ProducerTemplate;

/** HTTP entry points, so the same tests run in JVM mode and against a native image. */
@Path("/lina")
public class LinaResource {

    @Inject
    ProducerTemplate template;

    @POST
    @Path("/order")
    @Consumes(MediaType.APPLICATION_JSON)
    public Response order(byte[] body, @HeaderParam("X-Channel") String channel) {
        Exchange exchange = template.request("direct:order", ex -> {
            ex.getMessage().setBody(body);
            ex.getMessage().setHeader(Exchange.CONTENT_TYPE, "application/json");
            if (channel != null) {
                ex.getMessage().setHeader("channel", channel);
            }
            ex.setProperty("tenant", Map.of("id", "t-1"));
        });
        if (exchange.getException() != null) {
            return failure(exchange.getException());
        }
        return Response.ok(exchange.getMessage().getBody(byte[].class))
                .type(exchange.getMessage().getHeader(Exchange.CONTENT_TYPE, String.class))
                .build();
    }

    @POST
    @Path("/classify")
    @Consumes(MediaType.APPLICATION_JSON)
    @Produces(MediaType.TEXT_PLAIN)
    public String classify(String body) {
        return template.requestBodyAndHeader("direct:classify", body, Exchange.CONTENT_TYPE, "application/json",
                String.class);
    }

    @POST
    @Path("/runaway")
    @Consumes(MediaType.APPLICATION_JSON)
    @Produces(MediaType.TEXT_PLAIN)
    public Response runaway(String body) {
        try {
            template.requestBody("direct:runaway", body);
            return Response.ok("finished").build();
        } catch (CamelExecutionException e) {
            return failure(e.getCause());
        }
    }

    private static Response failure(Throwable error) {
        if (error instanceof LinaException lina) {
            return Response.status(422).type(MediaType.TEXT_PLAIN).entity(lina.code()).build();
        }
        return Response.serverError().type(MediaType.TEXT_PLAIN).entity(String.valueOf(error)).build();
    }
}
