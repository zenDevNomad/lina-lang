# Versioning and stability

## Versions

Lina follows [Semantic Versioning](https://semver.org/). A version such as `0.1.0` is a regular release. Before 1.0, patches such as `0.1.1` are for compatible fixes. A new minor version such as `0.2.0` can add features or break compatibility. The changelog lists each breaking change.

A release candidate is a preview for testing a specific release. For example, `0.1.0-rc4` was the fourth preview of `0.1.0`. Use the regular release when it is available. The `%lina 0.1` line in a script selects a language level and stays the same across patch releases.

From 1.0:

- **Patch** releases fix bugs. A fix that changes output is allowed only when the previous output contradicted the specification or the documentation.
- **Minor** releases add functions, formats, properties and syntax. Existing scripts keep producing the same output.
- **Major** releases may remove or change behaviour, after at least one minor release that warns about it.

## What is covered

- The output of scripts, byte for byte, for a given input and options.
- Error codes (`LP…`, `LC…`, `LR…`, `LI…`). Error messages may improve in any release.
- The public APIs of the `lina` crate, the C ABI (`lina.h`) and the Java binding.

Internal crates (`lina-runtime`, `lina-formats`, `lina-tree`, …) are not published and have no stability promise.

## Language levels

A script may state the language level it was written for. Lina checks the level when it compiles the script, so a script never runs with rules it was not written for.

### The `%lina <level>` directive

- Levels are `major.minor` numbers, written without quotes: `%lina 0.1`. This release knows one level, `0.1`, which is also the current level. A Lina module without the directive gets the current level.
- A level this release does not know is an error (`LC021`), whether it is newer than the current level (`%lina 0.2`: upgrade Lina) or simply unknown (`%lina 0.0`, `%lina latest`).
- A new level is introduced only for a change that would alter the output of, or reject, an existing script: a changed default, a removed construct, a stricter check. Additions that cannot affect existing scripts (new functions, new formats, new syntax that was an error before) need no new level.
- A release keeps every level it ever accepted for the same major version. Code written for an older level keeps the behaviour of that level; a module at one level may import modules at another.
- The level list is `LINA_LEVELS` in `crates/lina-runtime/src/levels.rs`.

### Editions

Before 1.0 the levels are `0.x`, and Lina's own minor releases may still change behaviour (see [Versions](#versions)), each break listed in `CHANGELOG.md`. Lina 1.0 starts edition `1.0`: from then on, behaviour changes reach existing scripts only through a new level, and a new major Lina release may drop a level only after a minor release that warned about it.

### Deprecation

A deprecated construct keeps working for at least one minor release, and at every level that accepted it, and produces an `LC022` warning that names the replacement (`lina check`, `lina analyze`, the language server). It becomes an error only at a newer level, or in the next major release. The deprecations are listed in `DEPRECATIONS` in `crates/lina-runtime/src/levels.rs`:

| Construct | Warns since | Write instead |
| --- | --- | --- |
| A quoted level, `%lina "0.1"` | 0.1 | `%lina 0.1` |

Deprecated functions, writer properties and options follow the same rule.

## Minimum supported Rust version

The MSRV is declared as `rust-version` in the workspace `Cargo.toml` and checked in CI. Raising it is a minor change before 1.0 and needs a minor release after 1.0.
