---
title: Testing
description: Write unit tests for Lina functions with lina::Test and run them, with coverage, using lina unit.
sidebar:
  order: 2
---

Tests for Lina code are Lina scripts themselves. A test script imports the `lina::Test` module and the module it tests, and its body is a list of test results. `lina unit` finds and runs such scripts and reports every test.

## A first test

Say a module computes order fees:

```lina title="pricing.lina" test="unit" file="pricing.lina"
import Runtime from "lina::Runtime"
export var fee = (amount) ->
  if (amount < 0) Runtime.fail(`negative amount: ${amount}`)
  else if (amount > 100) amount * 2 / 100
  else 0
---
{}
```

A module needs a body, but importing it does not run the body, so `{}` is enough here. Its tests go in a file whose name ends in `.test.lina`:

```lina title="pricing.test.lina" test="unit" cmd="unit"
import t from "lina::Test"
import pricing from "./pricing.lina"
---
[
  t.test("small orders pay no fee", () -> t.assertEquals(pricing.fee(80), 0)),
  t.test("big orders pay two percent", () -> t.assertEquals(pricing.fee(500), 10)),
  t.test("negative amounts fail", () -> t.assertFails(() -> pricing.fee(-1), "negative"))
]
```

Run it with `lina unit`; `-v` lists the passing tests too:

```text
$ lina unit -v pricing.test.lina
ok   pricing.test.lina > small orders pay no fee
ok   pricing.test.lina > big orders pay two percent
ok   pricing.test.lina > negative amounts fail
3 tests in 1 file: 3 passed, 0 failed (0.00s)
```

When an assertion fails, the report names the test and shows what differed, and the exit code is 1:

```text
FAIL pricing.test.lina > big orders pay two percent: assertion failed: expected 12 but got 10
3 tests in 1 file: 2 passed, 1 failed (0.00s)
```

## The `lina::Test` module

Import the module under a name of your choice, here `t`. Every assertion returns `true` or fails with an error whose message starts with `assertion failed`.

| Function | Passes when |
| --- | --- |
| `assert(condition, message?)` | the condition is `true`. The optional message replaces the default one. |
| `assertEquals(actual, expected, message?)` | the values are equal, as `==` compares them. The failure shows both values. |
| `assertNotEquals(actual, unexpected, message?)` | the values differ. |
| `assertFails(() -> …, contains?)` | calling the function fails, with a message that contains the text when one is given. It returns the message, so you can check it further. |
| `test(name, () -> …)` | always returns a record `{ name, passed, message }`. When the body fails, `passed` is `false` and `message` says why. Limits and timeouts still end the whole run. |

The full reference is on the [`lina::Test` page](/lina/reference/stdlib/lina-test/).

## Grouping tests

The body of a test script is one test record, an array of records, or an object whose values are records, arrays or further objects. Objects are a convenient way to group tests by topic:

```lina title="grouped.test.lina" test="group" cmd="unit"
import t from "lina::Test"
---
{
  strings: [
    t.test("upper-cases", () -> t.assertEquals(upper("lina"), "LINA")),
    t.test("trims", () -> t.assertEquals(trim("  x "), "x"))
  ],
  numbers: t.test("rounds half up", () -> t.assertEquals(round(2.5), 3))
}
```

## Running tests

```text
lina unit [--path DIR[:DIR...]] [--coverage] [--lcov FILE] [--junit FILE] [-v] PATH...
```

Each `PATH` is a test script or a directory; directories are searched recursively for `*.test.lina` files. Test scripts run without inputs. A script that does not compile, fails outside a `test` call, or produces no test records counts as one failed test named after the file.

| Option | Meaning |
| --- | --- |
| `--path DIR[:DIR...]` | Directories that modules are imported from, as for `lina run`. |
| `--coverage` | Print the line coverage of the modules the tests import. The test scripts themselves are left out, and so is the standard library. |
| `--lcov FILE` | Write the coverage as an LCOV tracefile for editors and coverage services. Implies `--coverage`. |
| `--junit FILE` | Write a JUnit XML report with one test suite per test script. |
| `-v`, `--verbose` | Print passing tests too. |

The exit code is 0 when every test passed, 1 when a test failed or a test file did not compile, 2 for a usage error, and 3 when a path does not exist or no `*.test.lina` file was found.

## Coverage

```text
$ lina unit --coverage pricing.test.lina
3 tests in 1 file: 3 passed, 0 failed (0.00s)
coverage: 100.0% of 2 lines
  ./pricing.lina  2/2
```

Coverage counts the lines on which an expression starts that the engine can stop at: calls, operators, conditions, selectors, `match` and the like. A line holding only a literal, such as the final `else 0` above, is not counted. Lines that never ran are listed by number after the module, as in `./rates.lina  4/5  not run: 12`. Coverage counts lines, not branches: a line whose condition ran counts as covered even if one of its branches never did.

## In CI

```yaml title=".github/workflows/test.yml"
- run: lina unit --junit lina-junit.xml --lcov lina.lcov tests/
- uses: actions/upload-artifact@v4
  if: always()
  with:
    name: lina-test-reports
    path: |
      lina-junit.xml
      lina.lcov
```

Most CI systems display the JUnit report as a test summary, and coverage services read the LCOV file.

## Next steps

- [Cookbook](/lina/cookbook/): recipes that come with tests.
- [Errors and debugging](/lina/guide/errors-and-debugging/): `try`, `fail` and reading error messages.
- [Debugger](/lina/tools/debugger/): step through a failing script.
