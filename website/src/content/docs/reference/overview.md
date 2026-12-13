---
title: Reference
description: "Look up the standard library, the language specification, error codes, configuration, the stability policy and the changelog."
---

[Look up a function](/lina/reference/) by name, module, signature or description. To learn the language, start with the [Quickstart](/lina/getting-started/quickstart/) or the [Language guide](/lina/guide/).

| Page | What you find there |
| --- | --- |
| [Standard library](/lina/reference/stdlib/) | Every function, module by module: its signature, what it does, and a tested example. Generated from the implementation. |
| [Specification](/lina/reference/spec/) | The normative rules of the language: lexical structure, syntax, static and dynamic semantics, errors. |
| [Error codes](/lina/reference/error-codes/) | Every `LP`, `LC`, `LR` and `LI` code with its meaning. |
| [Configuration](/lina/reference/configuration/) | Every way to configure a run: command line options, environment variables, header directives and the engine options of each embedding host. |
| [Versioning and stability](/lina/reference/stability/) | What a release may change, language levels and deprecations. |
| [Changelog](/lina/reference/changelog/) | What changed in each release. |

Data formats, their reader and writer properties and how they map to values are documented in [Data formats](/lina/formats/). The command line is described in [Command line](/lina/tools/cli/).

## How the reference stays correct

- The standard library pages are generated from the same registry the runtime uses, and every example on them is run against the `lina` binary before the site is published.
- Every complete script in the specification is run the same way, and its output or error is compared with the page.
- The error code catalogue is checked against the codes the implementation defines.
