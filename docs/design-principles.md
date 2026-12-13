# Lina Design Principles

## Mission

Lina is an open-source data transformation language for serious integration work.

Its center of gravity is:

- Transformation-first ergonomics
- Enterprise-grade predictability
- Modern, familiar syntax where that improves readability

Lina is not trying to become a general-purpose scripting language.

## Enterprise constraints

Every language feature should be evaluated against these constraints first:

- Predictable semantics over cleverness
- Readability in codebases maintained for years
- Stable behavior across versions
- Strong diagnostics and debuggability
- Safe handling of nulls and missing data
- Explicit coercion rules
- Reliable processing of JSON, XML, CSV, YAML, and text
- Good performance on large payloads
- Testability and deterministic outputs

If a feature is popular but weakens these properties, it should be rejected or deferred.

## Syntax policy

### The transformation core

- Transformation-first expression model
- `payload map`, `filter`, `groupBy`, and similar higher-order forms
- Object and array construction as core syntax
- Selectors and data-shaping ergonomics
- Format-oriented workflow

### Borrow from TypeScript when it improves clarity

- `&&`, `||`, `!`
- `??`
- `?.`
- Familiar string literal escaping
- Template-string interpolation

### Explicitly do not borrow from JavaScript

- Loose truthiness as a general semantic rule
- Implicit numeric and string coercion everywhere
- Mutation-heavy defaults
- Multiple confusing ways to express the same transform

## Design rule

Prefer familiarity when it does not reduce predictability.

This means Lina should often look friendlier to TypeScript users at the token level, while still behaving like a serious transformation language rather than a browser scripting language.

## What Lina adopts and avoids

Lina adopts:

- Data transformation as the primary use case
- Expression-oriented execution
- Immutable data
- `map`, `filter`, `groupBy`
- `&&`, `||`, `!`, `??`, `?.`
- Backtick template strings
- Clear object and array literals
- Lambdas, pattern matching and static types
- Streaming for large inputs
- Strong parser diagnostics

Lina avoids:

- Implicit coercion
- Mutation as the normal model
- Syntax that hides evaluation order
- Ecosystem-trendy syntax with weak integration value

## Semantic posture

- **One core.** Every `.lina` module lowers to the same tree and runs on the same runtime, whichever host runs it.
- **Conversions are explicit.** Operators, comparisons, conditions and typed parameters take values of their own type: text is not read as a number, a Boolean or a date, and nothing but a String is text. `as` (and `toString` or interpolation for text) converts. The checker reports a mismatch it can see before the run; the runtime rejects the rest with `TypeMismatch`.
- **One meaning per name.** A standard library name has one documented behaviour, written down in the [specification](spec/README.md).
- **Original work.** No source code, documentation text or examples are copied from other projects.

Behaviour that differs from the specification is a bug.
