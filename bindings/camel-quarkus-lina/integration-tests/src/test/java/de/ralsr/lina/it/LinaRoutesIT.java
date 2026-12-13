package de.ralsr.lina.it;

import io.quarkus.test.junit.QuarkusIntegrationTest;

/** The same tests against the packaged application; with -Dnative, against the native image. */
@QuarkusIntegrationTest
class LinaRoutesIT extends LinaRoutesTest {}
