package de.ralsr.lina.quarkus.deployment;

import static org.junit.jupiter.api.Assertions.assertTrue;

import io.quarkus.test.QuarkusExtensionTest;
import org.jboss.shrinkwrap.api.asset.StringAsset;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.extension.RegisterExtension;

/** A script that does not compile fails the build with its diagnostic. */
class BrokenScriptFailsTheBuildTest {

    @RegisterExtension
    static final QuarkusExtensionTest TEST = new QuarkusExtensionTest()
            .withApplicationRoot(jar -> jar
                    .addAsResource(new StringAsset("%lina 0.1\n---\n{ ok: true }\n"), "transforms/good.lina")
                    .addAsResource(new StringAsset("%lina 0.1\n---\npayload.\n"), "transforms/broken.lina"))
            .assertException(failure -> {
                Throwable cause = failure;
                while (cause != null && !(cause instanceof LinaProcessor.LinaBuildException)) {
                    cause = cause.getCause();
                }
                assertTrue(cause != null, () -> "expected a LinaBuildException, got " + failure);
                String message = cause.getMessage();
                assertTrue(message.contains("1 Lina script(s) failed to compile"), message);
                assertTrue(message.contains("error[LP001]"), message);
                assertTrue(message.contains("transforms/broken.lina:3:9"), message);
            });

    @Test
    void buildFails() {
        // The assertion runs in assertException.
    }
}
