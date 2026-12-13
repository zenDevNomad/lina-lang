---
title: YAML
description: Read and write YAML documents with Lina, and the properties of the YAML reader and writer.
sidebar:
  order: 4
---

| | |
| --- | --- |
| Media type | `application/yaml` (also `text/yaml`, `application/x-yaml`, `text/x-yaml`) |
| Short name | `yaml` |
| File extensions | `.yaml`, `.yml` |

## Reading YAML

Mappings become objects, sequences become arrays, and plain scalars are typed by their text:

| Scalar | Value |
| --- | --- |
| empty, `~`, `null`, `Null`, `NULL` | Null |
| `true`, `false` (any capitalization of the whole word) | Boolean; `yes`, `no`, `on` and `off` stay strings |
| integers and decimals such as `42`, `+7`, `-3.5`, `.5`, `1e3` | Number, exact, keeping its scale |
| `0x` followed by hexadecimal digits (`0x1F`), `0o` followed by octal digits (`0o17`) | Number, of any size |
| `.inf`, `-.inf`, `+.inf`, `.nan` (also `.Inf`, `.INF`, `.NaN`, `.NAN`) | an error: Lina numbers are exact decimals and have no infinity or NaN. Quote the scalar to read it as text. |
| everything else, including dates like `2024-05-02`, `0X1F` and `1_000` | String |

Quoted scalars and block scalars (`|`, `>`) are always strings; `'it''s'` reads as `it's`. Mapping keys are their text, so `1: one` has the key `"1"`. A repeated key in one mapping is an error. A plain `<<` key merges a mapping into its own: `<<: *base` adds the entries of the anchored mapping, and `<<: [*a, *b]` those of several, the earlier ones winning; the mapping's own keys always win. A quoted `"<<"` is an ordinary key. Anchors and aliases are expanded, and an anchor may be reused as often as needed. Each expansion adds the nodes of the anchored value to a count that `maxEntityCount` limits (a million by default), which stops documents that blow up through nested aliases. An alias refers to an anchor of its own document.

A file with several documents separated by `---` reads as an array of documents.

```yaml title="service.yaml" test="read" input
service: billing
replicas: 3
enabled: yes
release: 2024-05-02
ports:
  - 8080
  - 8443
limits: &defaults
  cpu: 500m
  memory: 256Mi
canary: *defaults
```

```lina title="service.lina" test="read"
output application/json
---
{
  name: payload.service,
  replicas: payload.replicas + 1,
  enabled: payload.enabled,
  release: payload.release,
  ports: payload.ports,
  canaryCpu: payload.canary.cpu
}
```

```json title="Output" test="read" output
{
  "name": "billing",
  "replicas": 4,
  "enabled": "yes",
  "release": "2024-05-02",
  "ports": [
    8080,
    8443
  ],
  "canaryCpu": "500m"
}
```

`enabled: yes` stays the string `"yes"`, and the date stays a string until you convert it with `as Date`.

Merge keys let one mapping extend another:

```yaml title="jobs.yaml" test="merge" input
defaults: &defaults
  retries: 3
  timeout: 30
nightly:
  <<: *defaults
  timeout: 120
```

```lina title="jobs.lina" test="merge"
output application/json
---
payload.nightly
```

```json title="Output" test="merge" output
{
  "retries": 3,
  "timeout": 120
}
```

### Reader properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `maxEntityCount` | Number | `1000000` | The most nodes alias expansions may add to the document, counting every node of each expanded value; `-1` removes the limit. |

## Writing YAML

The writer starts with a `%YAML 1.2` line and `---`, then writes the value in block style with two-space indentation. Strings are written plain when that reads back as the same string, and in double quotes otherwise, so `"1.10"` or `"true"` keep their type. Multi-line strings become literal block scalars. Characters are written as they are, accents and emoji included; only control characters and characters the output `encoding` cannot represent are escaped (`\xE9`, `\u20AC`, `\U0001F600`) inside double quotes. Every scalar sits on its key's line, dates included; a Binary is written as base64 text, as in JSON. An object inside an array starts on the dash's line (`- name: a`).

```lina title="config.lina" test="write"
output application/yaml
---
{
  service: "billing",
  replicas: 3,
  enabled: true,
  version: "1.10",
  owners: ["ana", "li"],
  limits: { cpu: "500m", memory: null }
}
```

```yaml title="Output" test="write" output
%YAML 1.2
---
service: billing
replicas: 3
enabled: true
version: "1.10"
owners:
  - ana
  - li
limits:
  cpu: 500m
  memory: null
```

### Writer properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `writeDeclaration` | Boolean | `true` | Start with `%YAML 1.2` and `---`. |
| `skipNullOn` | `"arrays"`, `"objects"`, `"everywhere"` | none | Leave out null array items, null-valued entries, or both. |
| `encoding` | charset name | `UTF-8` | The output encoding. |

```lina title="compact.lina" test="nodecl"
output application/yaml writeDeclaration=false, skipNullOn="everywhere"
---
{ name: "worker", schedule: null, tags: ["batch", null, "nightly"] }
```

```yaml title="Output" test="nodecl" output
name: worker
tags:
  - batch
  - nightly
```

## Next steps

- [JSON](/lina/formats/json/): the same data model in JSON.
- [Values and types](/lina/guide/values-and-types/): converting strings to dates and numbers.
- [Data formats overview](/lina/formats/)
