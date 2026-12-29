---
title: Send warehouse picks through Kafka
description: Use Apache Camel on Quarkus to consume a shop order from Kafka, map its value with Lina and publish a pick list with the same key.
---

A shop publishes orders to the `orders` topic. The warehouse reads `warehouse.picks` and needs just a reference and the quantities to pick. **Apache Camel on Quarkus** connects to Kafka, reads each record and publishes the result. **Lina** transforms the record value. The key stays with Camel.

## Read the order

The record key is `SO-1042`. The value is the same JSON order as in the [n8n and SAP example](/lina/examples/n8n-sap/).

```json title="order.json" test="picks" input
{
  "id": "SO-1042",
  "customerId": "10100001",
  "items": [
    { "sku": "VLV-10", "qty": 2 },
    { "sku": "PMP-88", "qty": 1 }
  ]
}
```

## Build the pick list

Save this script as `src/main/resources/transforms/picks.lina`. The warehouse gets one event per order, even when an order contains multiple products. Only lines with a positive quantity become picks.

```lina title="picks.lina" test="picks"
type Line = { sku: String, qty: Number }
input payload: { id: String, items: Array<Line> }
output application/json
---
{
  reference: payload.id,
  picks: (payload.items filter $.qty > 0) map (line) -> {
    product: line.sku,
    units: line.qty
  }
}
```

```json title="warehouse.picks value" test="picks" output loose
{
  "reference": "SO-1042",
  "picks": [
    { "product": "VLV-10", "units": 2 },
    { "product": "PMP-88", "units": 1 }
  ]
}
```

Open the mapping in Studio and set the first quantity to `0`. Only the pump, `PMP-88`, remains. Studio runs the mapping locally without connecting to Kafka.

## Wire up the route

Install [camel-quarkus-lina](/lina/embedding/camel/#install-the-component) and add the Kafka extension to the same Camel Quarkus application. The Camel Quarkus BOM supplies its version.

```xml title="pom.xml"
<dependency>
  <groupId>org.apache.camel.quarkus</groupId>
  <artifactId>camel-quarkus-kafka</artifactId>
</dependency>
```

Point Camel at your development broker and create both topics before starting the application.

```properties title="src/main/resources/application.properties"
camel.component.kafka.brokers=localhost:9092
```

```java title="WarehouseRoute.java"
import jakarta.enterprise.context.ApplicationScoped;
import org.apache.camel.builder.RouteBuilder;
import org.apache.camel.component.kafka.KafkaConstants;

@ApplicationScoped
public class WarehouseRoute extends RouteBuilder {
    @Override
    public void configure() {
        from("kafka:orders?groupId=warehouse-mapper&autoOffsetReset=earliest")
            .setProperty("orderKey", header(KafkaConstants.KEY))
            .to("lina:classpath:transforms/picks.lina?inputMediaType=application/json")
            .convertBodyTo(String.class, "UTF-8")
            .setHeader(KafkaConstants.KEY, exchangeProperty("orderKey"))
            .to("kafka:warehouse.picks");
    }
}
```

The [Camel Kafka component](https://camel.apache.org/components/latest/kafka-component.html) reads the key into a header. The route saves it, converts Lina’s output bytes back to a JSON string and publishes under the original key. A consumer of `warehouse.picks` should see key `SO-1042` alongside the pick list above.

Kafka retains records for replay. A new consumer group can read the retained orders again. Before connecting a warehouse, decide how to handle invalid records and duplicate deliveries. The order key alone does not prevent a second pick.
