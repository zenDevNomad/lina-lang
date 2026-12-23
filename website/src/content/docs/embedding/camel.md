---
title: Apache Camel
description: Transform messages in Apache Camel routes with the lina component and language, on plain Camel or Camel Quarkus.
sidebar:
  order: 5
---

`camel-lina` adds a `lina:` component and a `lina` expression language to Apache Camel 4. For Camel Quarkus, use `camel-quarkus-lina`, which adds build-time compilation and the configuration of [Quarkus](/lina/embedding/quarkus/).

[Build the JVM bindings locally](/lina/embedding/java/#install-the-jvm-bindings) before adding this dependency to your application.

```xml title="pom.xml"
<dependency>
  <groupId>de.ralsr.lina</groupId>
  <artifactId>camel-lina</artifactId>          <!-- or camel-quarkus-lina -->
  <version>0.1.0</version>
</dependency>
```

## The component

Send a message through a script, named by a resource URI (`classpath:`, `file:`, `http:`, `ref:` or `bean:`):

```java
from("direct:order")
    .to("lina:classpath:transforms/order.lina");

from("file:in")
    .to("lina:file:/etc/transforms/map.lina?inputMediaType=application/csv")
    .to("file:out");
```

The script's output becomes the message body as `byte[]`, and the `Content-Type` header is set to the script's output media type.

### Inputs

Only the inputs a script refers to are built.

| Input | Source |
| --- | --- |
| `payload` | The body. Maps, collections, numbers, booleans, records and `java.time` values are passed as values, anything else as bytes. |
| `headers` | The message headers, as an object. Numbers stay numbers and dates stay dates. |
| `properties` | The exchange properties. |
| `variables` | The exchange variables. |

The format of a body passed as bytes is the first of these that is set: the `inputMediaType` option, the `Content-Type` header, the script's `input` directive. Otherwise it is JSON. An `InputStream` body is streamed when the script [streams](/lina/guide/streaming/).

With a body and a header such as these:

```json title="payload.json" test="camel" input
{ "orderId": "B-7", "items": [{ "sku": "P1" }, { "sku": "P2" }] }
```

```json title="headers.json" test="camel" input="headers"
{ "channel": "partner" }
```

this script

```lina title="order.lina" test="camel"
%lina 0.1
output application/json
---
{
  id: payload.orderId,
  channel: headers.channel ?? "web",
  lines: sizeOf(payload.items)
}
```

sets the body to:

```json title="Output" test="camel" output
{
  "id": "B-7",
  "channel": "partner",
  "lines": 2
}
```

### Compilation and errors

Each endpoint compiles its script when it starts, so a broken script stops the route from starting. Failures at run time arrive as `de.ralsr.lina.LinaException` on the exchange, so `onException(LinaException.class)` handles them, and `e.code()` gives the stable [error code](/lina/reference/error-codes/).

### Options

| Option | Level | Meaning |
| --- | --- | --- |
| `contentCache` | component, endpoint | Cache the compiled script. Default `true`. |
| `allowTemplateFromHeader` | component, endpoint | Take the script from the `CamelLinaScript` or `CamelLinaResourceUri` header. Default `false`: turning it on lets message senders run code. |
| `inputMediaType` | endpoint | The media type of the body. |
| `headersInput`, `propertiesInput`, `variablesInput` | endpoint | Rename an input; an empty value binds nothing. |
| `maxCallDepth`, `maxSteps`, `maxStringBytes`, `maxCollectionLen`, `maxOutputBytes`, `maxJsonDepth`, `maxMemoryBytes`, `timeout` | component, endpoint | [Limits](/lina/reference/configuration/#limits) of each run. On an endpoint, 0 takes the component's value. |
| `timeZone` | component, endpoint | The zone of `now()`. |
| `moduleRoots` | component | Comma-separated directories for imports; `classpath:prefix` imports modules from jars. |
| `resolveProperties` | component | Let `prop(name)` read Camel's properties. Default `false`; turn it on only for scripts you trust. To share single values, set them in `runOptions`. |
| `engine`, `runOptions` | component | A shared `LinaEngine` and base `LinaRunOptions`. |
| `backend` | component | `ffm` or `wasm` (see [Java](/lina/embedding/java/#the-webassembly-backend)). |

A script's `log` output goes to the SLF4J logger `de.ralsr.lina.script`.

## The language

Use a script as an expression or a predicate anywhere Camel takes a language:

```java
from("direct:a")
    .transform().language("lina", "%lina 0.1\n---\n{ id: payload.id }");

from("direct:b")
    .filter().language("lina", "resource:classpath:is-priority.lina")
    .to("direct:priority");
```

The language binds inputs and applies limits like the component. An expression returns a `String` for text formats and `byte[]` otherwise; a predicate matches when the output is `true`.

## Next steps

- [Quarkus](/lina/embedding/quarkus/): build-time compilation and configuration.
- [Streaming large inputs](/lina/guide/streaming/): scripts that read file bodies record by record.
