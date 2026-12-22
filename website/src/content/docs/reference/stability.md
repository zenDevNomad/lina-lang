---
title: Versioning and stability
description: "How Lina is versioned, what the stability promise covers, how language levels work and how constructs are deprecated."
---

The version on the [download page](/lina/download/) identifies the tools you install. The `%lina 0.1` line in a script selects the language rules it uses.

## Versions

Lina follows [Semantic Versioning](https://semver.org/). A suffix like `-rc4` means the fourth release candidate, a preview for testing before the regular release.

Before 1.0, a minor release such as 0.2.0 may change how an existing script behaves. The [changelog](/lina/reference/changelog/) lists each breaking change.

From 1.0:

- **Patch** releases fix bugs. A fix that changes output is allowed only when the previous output contradicted the documentation or the [specification](/lina/reference/spec/).
- **Minor** releases add functions, formats, properties and syntax. Existing scripts keep producing the same output.
- **Major** releases may remove or change behaviour, after at least one minor release that warns about it.

## What is covered

- The output of scripts, byte for byte, for a given input and options.
- Error codes (`LP…`, `LC…`, `LR…`, `LI…`, see [Error codes](/lina/reference/error-codes/)) and the exit codes of the command line. Error messages may improve in any release, so match on codes.
- The fields of `--diagnostics json` output; new fields may be added.
- The public APIs of the `lina` library crate, the C ABI (`lina.h`) and the Java binding.

Internal crates (`lina-runtime`, `lina-formats` and the others the library is built from) are not published and have no stability promise.

## Language levels

A script may state the language level it was written for. Lina checks the level when it compiles the script, so a script never runs with rules it was not written for.

```lina test="level"
%lina 0.1
output application/json
---
"written for level 0.1"
```

```json title="Output" test="level" output
"written for level 0.1"
```

- Levels are `major.minor` numbers written without quotes: `%lina 0.1`. This release knows one level, `0.1`, which is also the current level. A script without the directive gets the current level.
- A level this release does not know is an error, `LC021`, whether it is newer than the current level (`%lina 0.2`: upgrade Lina) or simply unknown (`%lina 0.0`, `%lina latest`).
- A new level is introduced only for a change that would alter the output of, or reject, an existing script: a changed default, a removed construct, a stricter check. Additions that cannot affect existing scripts, such as new functions, new formats or new syntax that used to be an error, need no new level.
- A release keeps every level it ever accepted for the same major version. Code written for an older level keeps the behaviour of that level, and a module at one level may import modules at another.

```lina test="unknown-level"
%lina latest
---
1
```

```text test="unknown-level" error
error[LC021]: invalid language level `latest`: write it as `%lina 0.1`
```

### Editions

Before 1.0 the levels are `0.x`, and minor releases may still change behaviour, each break listed in the changelog. Lina 1.0 starts edition `1.0`: from then on, behaviour changes reach existing scripts only through a new level, and a major release may drop a level only after a minor release that warned about it.

## Deprecation

A deprecated construct keeps working for at least one minor release, at every level that accepted it, and produces an `LC022` warning that names the replacement in `lina check`, `lina analyze` and the language server. It becomes an error only at a newer level, or in the next major release.

| Construct | Warns since | Write instead |
| --- | --- | --- |
| A quoted level, `%lina "0.1"` | 0.1 | `%lina 0.1` |

Deprecated functions, writer properties and options follow the same rule.

## Minimum supported Rust version

The minimum Rust version for building Lina is declared as `rust-version` in the workspace `Cargo.toml` and checked in CI. Raising it is a minor change before 1.0 and needs a minor release after 1.0.

## Next steps

- [Specification](/lina/reference/spec/): the normative rules that the stability promise refers to.
- [Changelog](/lina/reference/changelog/): what changed in each release.
