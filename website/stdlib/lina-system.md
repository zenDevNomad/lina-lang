---
module: lina::System
---

The module reads the environment variables of the process that runs the
script. Both functions need the `Environment` privilege. The `lina` command
does not grant it by default: pass `--privileges Environment`, together with
any other privileges the script needs.

# Functions

## `envVar`

Returns the value of the environment variable `variableName` as a string,
or `null` when it is not set. The host must grant the `Environment`
privilege; without it the call fails. Whether names are case-sensitive
depends on the operating system.

### Parameters

| Name | Description |
| --- | --- |
| `variableName` | The name of the variable, such as `"WAREHOUSE_ID"`. |

### Examples

With `WAREHOUSE_ID=FRA-2` set in the environment and
`--privileges Environment`, this gives `"FRA-2"`; with the variable unset,
`null`.

```lina norun
import System from "lina::System"
---
System.envVar("WAREHOUSE_ID")
```

A variable that is not set gives `null`, so `default` can supply a value.

```lina args="--privileges Environment"
import System from "lina::System"
---
System.envVar("LINA_DOCS_UNSET_VARIABLE") default "MAIN"
```

```json output
"MAIN"
```

Without the `Environment` privilege, the call fails.

```lina
import System from "lina::System"
---
System.envVar("WAREHOUSE_ID")
```

```text error
error[LR009]: this run does not have the privilege `Environment`
```

## `envVars`

Returns all environment variables as an object from name to string value.
Its contents depend on the environment the script runs in. The host must
grant the `Environment` privilege; without it the call fails.

### Examples

With `--privileges Environment`, this gives an object such as
`{ "HOME": "/home/ada", "LANG": "en_US.UTF-8", … }`, one field for each
variable.

```lina norun
import System from "lina::System"
---
System.envVars()
```

The result is always an object, whatever the environment holds.

```lina args="--privileges Environment"
import System from "lina::System"
---
typeOf(System.envVars())
```

```json output
"Object"
```

A script can keep only the variables it needs, here those whose names start
with `APP_`. With `APP_REGION=emea` and `APP_MODE=test` set, this gives
`{ "APP_MODE": "test", "APP_REGION": "emea" }`.

```lina norun
import System from "lina::System"
---
System.envVars() filterObject (value, name) -> name startsWith "APP_"
```
