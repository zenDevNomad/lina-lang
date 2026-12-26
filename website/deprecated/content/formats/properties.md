---
title: Java properties
description: Read and write .properties configuration files with Lina.
sidebar:
  order: 11
---

| | |
| --- | --- |
| Media type | `text/x-java-properties` (also `application/x-java-properties`, `text/properties` and any `*/x-java-properties`) |
| Short name | `properties` |
| File extension | `.properties` |

## Reading properties files

A properties file becomes an object whose values are all strings. The usual rules of the format apply:

- Lines starting with `#` or `!` are comments.
- A key ends at the first unescaped `=`, `:` or whitespace.
- A backslash at the end of a line continues the value on the next line.
- `\uXXXX`, `\t`, `\n`, `\r` and `\f` are escapes.
- When a key appears twice, the last value wins.

The keys keep the order of the file. Dotted keys are ordinary keys, so quote them in selectors. When the `input` directive declares the keys' types (`input payload: { "db.port": Number, "feature.beta": Boolean } format text/x-java-properties`), the values are read as those types and need no `as`; see [Typed text inputs](/lina/guide/script-structure/#typed-text-inputs).

```properties title="app.properties" test="read" input
# connection settings
db.host = db.internal
db.port = 5432
greeting = Hello,\
           world
feature.beta: true
```

```lina title="config.lina" test="read"
output application/json
---
{
  url: `postgres://${payload."db.host"}:${payload."db.port"}`,
  greeting: payload.greeting,
  beta: payload."feature.beta" as Boolean
}
```

```json title="Output" test="read" output
{
  "url": "postgres://db.internal:5432",
  "greeting": "Hello,world",
  "beta": true
}
```

The reader has no properties.

## Writing properties files

The value must be an object of simple values; nested objects are an error. The writer writes one `key=value` line per key, in the object's order, and nothing else, so the same value always gives the same output. Special characters in keys (`=`, `:`, `#`, `!`, spaces) and a leading space in a value are escaped with a backslash. A Binary value is written as Base64 text.

```lina title="export.lina" test="write"
output text/x-java-properties
---
{ "server.port": 8080, "server.name": "billing api", "log.level": "info" }
```

```text title="Output" test="write" output
server.port=8080
server.name=billing api
log.level=info
```

### Writer properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `encoding` | charset name | `UTF-8` | The output encoding. A character it cannot represent is written as a `\uXXXX` escape, which reads back as the same character. |

## Next steps

- [YAML](/lina/formats/yaml/): structured configuration files.
- [Command line](/lina/tools/cli/): `--properties` files on the command line.
- [Data formats overview](/lina/formats/): how input and output formats are chosen.
