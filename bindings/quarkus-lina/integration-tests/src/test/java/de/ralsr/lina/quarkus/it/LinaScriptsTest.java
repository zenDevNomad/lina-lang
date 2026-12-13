package de.ralsr.lina.quarkus.it;

import static io.restassured.RestAssured.given;
import static org.hamcrest.Matchers.equalTo;

import io.quarkus.test.junit.QuarkusTest;
import org.junit.jupiter.api.Test;

@QuarkusTest
class LinaScriptsTest {

    @Test
    void runsAnInvoiceWithAModuleAndAProperty() {
        given()
                .contentType("application/json")
                .body("{\"id\": \"I-1\", \"lines\": [{\"sku\": \"a\", \"price\": 10, \"quantity\": 2},"
                        + " {\"sku\": \"b\", \"price\": 5, \"quantity\": 1}]}")
                .post("/scripts/invoice.lina")
                .then()
                .statusCode(200)
                .body("invoice", equalTo("I-1"))
                .body("lines[0].net", equalTo(16))
                .body("lines[1].net", equalTo(4))
                .body("total", equalTo(20.0f))
                .body("currency", equalTo("EUR"));
    }

    @Test
    void runsALinaScript() {
        given().contentType("application/json").body("{\"items\": [{\"name\": \"ada\"}, {\"name\": \"alan\"}]}")
                .post("/scripts/summary.lina")
                .then()
                .statusCode(200)
                .body("count", equalTo(2))
                .body("names[1]", equalTo("ALAN"));
    }

    @Test
    void configuredLimitsStopRunawayScripts() {
        given().contentType("application/json").body("{}").post("/scripts/runaway.lina")
                .then().statusCode(422).body(equalTo("LR010"));
        given().contentType("application/json").body("{nope").post("/scripts/summary.lina")
                .then().statusCode(422).body(equalTo("LR007"));
    }

    @Test
    void passesJavaValues() {
        given().get("/scripts/values").then().statusCode(200).body(equalTo("{names=[ADA, ALAN], count=2}"));
    }

    @Test
    void shipsTheProgramsCompiledAtBuildTime() {
        given().get("/scripts/programs")
                .then()
                .statusCode(200)
                .body(equalTo("transforms/invoice.lina=loaded\n"
                        + "transforms/runaway.lina=loaded\n"
                        + "transforms/summary.lina=loaded\n"));
    }

    @Test
    void reportsReadiness() {
        given().get("/q/health/ready")
                .then()
                .statusCode(200)
                .body("status", equalTo("UP"))
                .body("checks.find { it.name == 'Lina' }.status", equalTo("UP"));
    }
}
