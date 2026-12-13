package de.ralsr.lina.quarkus.it;

import de.ralsr.lina.LinaEngine;
import de.ralsr.lina.LinaException;
import de.ralsr.lina.LinaInput;
import de.ralsr.lina.LinaPrograms;
import de.ralsr.lina.LinaScript;
import de.ralsr.lina.quarkus.LinaScripts;
import jakarta.inject.Inject;
import jakarta.ws.rs.Consumes;
import jakarta.ws.rs.GET;
import jakarta.ws.rs.POST;
import jakarta.ws.rs.Path;
import jakarta.ws.rs.PathParam;
import jakarta.ws.rs.Produces;
import jakarta.ws.rs.core.MediaType;
import jakarta.ws.rs.core.Response;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Map;

/** HTTP entry points, so the same tests run in JVM mode and against a native image. */
@Path("/scripts")
public class ScriptResource {

    @Inject
    LinaScripts scripts;

    @Inject
    LinaEngine engine;

    /** Runs {@code transforms/<name>} on the JSON body; a Lina error is a 422 with its code. */
    @POST
    @Path("/{name}")
    @Consumes(MediaType.APPLICATION_JSON)
    public Response run(@PathParam("name") String name, String body) {
        try {
            return Response.ok(scripts.run("transforms/" + name, LinaInput.json(body)).text())
                    .type(MediaType.APPLICATION_JSON)
                    .build();
        } catch (LinaException e) {
            return Response.status(422).type(MediaType.TEXT_PLAIN).entity(e.code()).build();
        }
    }

    /** Java objects in and out ({@code application/java}). */
    @GET
    @Path("/values")
    @Produces(MediaType.TEXT_PLAIN)
    public String values() {
        try (LinaScript script = engine.compile("%lina 0.1\noutput application/java\n---\n"
                + "{names: payload.items map upper($.name), count: sizeOf(payload.items)}")) {
            Object value = script.evaluate(Map.of("payload",
                    Map.of("items", List.of(Map.of("name", "ada"), Map.of("name", "alan")))));
            return String.valueOf(value);
        }
    }

    /**
     * The scripts the build compiled ({@code META-INF/lina/scripts.list}),
     * each with {@code loaded} when its compiled program is in the
     * application and loads, else why not.
     */
    @GET
    @Path("/programs")
    @Produces(MediaType.TEXT_PLAIN)
    public String programs() throws IOException {
        ClassLoader loader = Thread.currentThread().getContextClassLoader();
        StringBuilder out = new StringBuilder();
        try (InputStream list = loader.getResourceAsStream("META-INF/lina/scripts.list")) {
            if (list == null) {
                return "no script list";
            }
            for (String name : new String(list.readAllBytes(), StandardCharsets.UTF_8).split("\n")) {
                if (!name.isBlank()) {
                    out.append(name).append('=').append(program(loader, name)).append('\n');
                }
            }
        }
        return out.toString();
    }

    private String program(ClassLoader loader, String name) throws IOException {
        try (InputStream script = loader.getResourceAsStream(name)) {
            if (script == null) {
                return "no source";
            }
            String source = new String(script.readAllBytes(), StandardCharsets.UTF_8);
            try (InputStream program = loader.getResourceAsStream(LinaPrograms.resourceName(source))) {
                if (program == null) {
                    return "not compiled";
                }
                try (LinaScript loaded = engine.load(program.readAllBytes())) {
                    return "loaded";
                } catch (LinaException e) {
                    return e.code();
                }
            }
        }
    }
}
