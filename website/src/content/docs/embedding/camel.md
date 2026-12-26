---
title: Apache Camel
description: Transform messages in Apache Camel routes with the lina component and language, on plain Camel or Camel Quarkus.
---

`camel-lina` adds a `lina:` component and a `lina` expression language to Apache Camel 4. For Camel Quarkus, use `camel-quarkus-lina`, which adds build-time compilation and the configuration of [Quarkus](/lina/embedding/quarkus/).

## Install the component

Use JDK 25 or later and Maven 3.9. Add the Lina release repository to your application’s `pom.xml`. If the file already has a `<repositories>` section, add just the `<repository>` entry.

```xml title="pom.xml"
<repositories>
  <repository>
    <id>lina</id>
    <url>https://lina.ralsr.de/maven/</url>
    <snapshots><enabled>false</enabled></snapshots>
  </repository>
</repositories>
```

For Camel Quarkus, add this dependency. For plain Apache Camel, change the artifact ID to `camel-lina`.

```xml title="pom.xml"
<dependency>
  <groupId>de.ralsr.lina</groupId>
  <artifactId>camel-quarkus-lina</artifactId>
  <version>0.2.0</version>
</dependency>
```

On plain Camel, start the JVM with `--enable-native-access=ALL-UNNAMED`. With `camel-quarkus-lina` on Camel Quarkus, the extension enables native access automatically, compiles and validates scripts at build time, reloads them in dev mode, includes them in native images and reads `quarkus.lina.*` settings — see [Quarkus](/lina/embedding/quarkus/) for the Quarkus configuration keys.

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

The format of a body passed as bytes is the first of these that is set: the `inputMediaType` option, the `Content-Type` header, the script's `input` directive. Otherwise it is JSON. An `InputStream` body is read record by record when the script can [stream](/lina/tools/cli/#streaming).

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

Each endpoint compiles its script when it starts, so a broken script stops the route from starting. Failures at run time arrive as `de.ralsr.lina.LinaException` on the exchange, so `onException(LinaException.class)` handles them, and `e.code()` returns the [error code](https://github.com/zenDevNomad/lina-lang/blob/v0.2.0/docs/error-codes.md).

### Options

| Option | Level | Meaning |
| --- | --- | --- |
| `contentCache` | component, endpoint | Cache the compiled script. Default `true`. |
| `allowTemplateFromHeader` | component, endpoint | Take the script from the `CamelLinaScript` or `CamelLinaResourceUri` header. Default `false`: turning it on lets message senders run code. |
| `inputMediaType` | endpoint | The media type of the body. |
| `headersInput`, `propertiesInput`, `variablesInput` | endpoint | Rename an input; an empty value binds nothing. |
| `maxCallDepth`, `maxSteps`, `maxStringBytes`, `maxCollectionLen`, `maxOutputBytes`, `maxJsonDepth`, `maxMemoryBytes`, `timeout` | component, endpoint | Limits for each run, with the [defaults of the command line](/lina/tools/cli/#limits-and-time). On an endpoint, 0 takes the component's value. |
| `timeZone` | component, endpoint | The zone of `now()`. |
| `moduleRoots` | component | Comma-separated directories for imports; `classpath:prefix` imports modules from jars. |
| `resolveProperties` | component | Let `prop(name)` read Camel's properties. Default `false`; turn it on only for scripts you trust. To share single values, set them in `runOptions`. |
| `engine`, `runOptions` | component | A shared `LinaEngine` and base `LinaRunOptions`. |
| `backend` | component | `ffm` runs the native engine. `wasm` runs the engine as Java bytecode, 10 to 30 times slower, where native code is not allowed. It needs the `lina-java-wasm` package. Default: `ffm`. |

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
