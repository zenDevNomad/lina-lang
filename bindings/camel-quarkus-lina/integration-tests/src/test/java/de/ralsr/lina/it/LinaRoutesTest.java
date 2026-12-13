package de.ralsr.lina.it;

import static io.restassured.RestAssured.given;
import static org.hamcrest.Matchers.equalTo;
import static org.hamcrest.Matchers.startsWith;

import io.quarkus.test.junit.QuarkusTest;
import org.junit.jupiter.api.Test;

@QuarkusTest
class LinaRoutesTest {

    @Test
    void transformsAnOrder() {
        given()
                .contentType("application/json")
                .header("X-Channel", "web")
                .body("{\"id\": \"A-1\", \"items\": [{\"price\": 2.5, \"quantity\": 2}, {\"price\": 10, \"quantity\": 1}]}")
                .post("/lina/order")
                .then()
                .statusCode(200)
                .contentType(startsWith("application/json"))
                .body("orderId", equalTo("A-1"))
                .body("total", equalTo(15))
                .body("channel", equalTo("web"))
                .body("tenant", equalTo("t-1"));
    }

    @Test
    void classifiesWithALanguagePredicate() {
        given().contentType("application/json").body("{\"tier\": \"gold\"}").post("/lina/classify")
                .then().statusCode(200).body(equalTo("vip"));
        given().contentType("application/json").body("{\"tier\": \"basic\"}").post("/lina/classify")
                .then().statusCode(200).body(equalTo("regular"));
    }

    @Test
    void configuredLimitsStopRunawayScripts() {
        given().contentType("application/json").body("{}").post("/lina/runaway")
                .then().statusCode(422).body(equalTo("LR010"));
        // The application keeps serving.
        given().contentType("application/json").body("{\"tier\": \"gold\"}").post("/lina/classify")
                .then().statusCode(200).body(equalTo("vip"));
    }

    @Test
    void rejectsBadInputWithAFormatError() {
        given().contentType("application/json").body("{not json").post("/lina/order")
                .then().statusCode(422).body(equalTo("LR007"));
    }
}
