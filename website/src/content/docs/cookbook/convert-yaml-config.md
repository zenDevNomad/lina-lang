---
title: Convert YAML configuration
description: Edit YAML settings, flatten nested configuration into environment variables, and translate between YAML and JSON.
sidebar:
  order: 16
---

## Problem

An application is configured with a nested YAML file. The container platform wants the same settings as flat environment variables, and the staging environment needs a copy of the file with two values changed.

## Solution: YAML to environment variables

```yaml title="app.yaml" test="env" input
server:
  port: 8080
  host: 0.0.0.0
database:
  url: jdbc:postgresql://db:5432/shop
  pool:
    min: 2
    max: 20
features:
  - search
  - wishlist
```

```lina title="env.lina" test="env"
output text/plain
var flatten = (value, prefix) -> match (value) {
  fields: Object ->
    fields
      pluck ((v, k) -> flatten(v, if (prefix == "") k as String else `${prefix}_${k}`))
      reduce ((part, all = {}) -> all ++ part),
  items: Array<Any> -> { (prefix): items joinBy "," },
  _ -> { (prefix): value }
}
---
flatten(payload, "") pluck ((value, key) -> `${upper(key as String)}=${value}`) joinBy "\n"
```

```text title="Output" test="env" output
SERVER_PORT=8080
SERVER_HOST=0.0.0.0
DATABASE_URL=jdbc:postgresql://db:5432/shop
DATABASE_POOL_MIN=2
DATABASE_POOL_MAX=20
FEATURES=search,wishlist
```

## Solution: change values and write YAML again

```yaml title="app.yaml" test="edit" input
server:
  port: 8080
  host: 0.0.0.0
database:
  pool:
    min: 2
    max: 20
```

```lina title="staging.lina" test="edit"
output application/yaml
---
payload with { server.port: 9090, database.pool.max: 50 }
```

```yaml title="Output" test="edit" output
%YAML 1.2
---
server:
  port: 9090
  host: 0.0.0.0
database:
  pool:
    min: 2
    max: 50
```

## How it works

- A YAML file reads into the same objects, arrays, strings and numbers as JSON, so the same selectors and functions apply.
- `flatten` calls itself for nested objects, building names like `database_pool_max`; arrays become comma-separated values.
- `reduce` folds the list of small objects that `pluck` returns into one object with `++`.
- `with { … }` changes fields by their dotted path and leaves everything else as it was.
- `output text/plain` writes a string as it is, which suits line-based formats like `.env` files.

## Variations

### YAML without the document header

The YAML writer starts with a version line and a document marker. Turn them off with `writeDeclaration=false`:

```json title="settings.json" test="nodecl" input
{ "replicas": 3, "image": "shop:1.4.2" }
```

```lina title="plain.lina" test="nodecl"
output application/yaml writeDeclaration=false
---
payload
```

```yaml title="Output" test="nodecl" output
replicas: 3
image: shop:1.4.2
```

### YAML to JSON

Changing the output directive is all it takes:

```yaml title="app.yaml" test="tojson" input
server:
  port: 8080
features: [search, wishlist]
```

```lina title="tojson.lina" test="tojson"
output application/json
---
payload
```

```json title="Output" test="tojson" output
{
  "server": {
    "port": 8080
  },
  "features": [
    "search",
    "wishlist"
  ]
}
```

## Related

- [YAML format](/lina/formats/yaml/)
- [Plain text format](/lina/formats/text/)
- [Merge objects deeply](/lina/cookbook/merge-objects-deeply/)
- [Variables and functions](/lina/guide/variables-and-functions/)
