# Lina oracles

Differential tests of Lina against reference implementations. The corpus records what Lina gives; an oracle computes what Lina should give with an independent implementation of the same rules, such as Python's `decimal` for exact decimal arithmetic or `zoneinfo` for time zones. Each oracle generates its cases from a seed, so a run with a new seed tests cases nobody has seen.

```
cargo run -p xtask -- oracles                      # every area, the default seed
cargo run -p xtask -- oracles --area numbers -v    # one area, with a tally per kind
cargo run -p xtask -- oracles --seed random        # unseen cases
cargo run -p xtask -- oracles --lina target/release/lina --count 200
```

## Layout

```
tests/oracles/
  common.py                  shared helpers: running Lina, batching, reporting
  <area>/oracle.py           the oracle of one area
  <area>/known-failures.txt  the cases Lina fails today, with a reason
```

## Writing an oracle

`oracle.py` uses Python 3.11 or newer and its standard library only. The one exception is PyYAML in the `formats` oracle: its kinds `yaml-to-pyyaml` and `writer-yaml-skipnull-pyyaml` read what the YAML writer writes with an outside parser, and are skipped with a notice on stderr when `import yaml` fails. As xtask runs the oracles with `python3 -I`, which ignores the user's site directory, PyYAML must be installed into the interpreter itself (`pip install pyyaml` in a virtual environment or CI's Python, or the `python3-yaml` package), not with `pip install --user`. xtask runs it as `python3 -I -B oracle.py --lina PATH --seed N --scratch DIR [--count N]` from the repository root. It:

1. generates cases with `oracle.random`, seeded with `--seed`, so that the same seed gives the same cases with the same ids;
2. runs them with Lina, usually through `oracle.batch`, which evaluates hundreds of expressions in one `lina run`, each inside `try` so that one failure does not hide the others; `oracle.invoke` runs other commands and options (`lina check`, `--path`) in a directory of generated files;
3. computes each expected result with the reference implementation, following Lina's specification (`docs/spec/`, `docs/reference/stdlib.md`). Where Lina deliberately differs from the reference, the oracle encodes Lina's rule, with a comment naming the section that states it;
4. prints one JSON line per case with `oracle.report(id, kind, passed, detail)`. `kind` groups cases of one rule or function (`add`, `round-half-up`, `zone-shift`); `detail` says what was run, what Lina gave and what was expected, so that a failure can be reproduced from it.

It exits non-zero only when the harness itself breaks. A case where Lina crashes, hangs or gives an error it should not is a failed case.

Inputs must be safe for every reference version an oracle may meet: Unicode characters assigned by Unicode 14, dates and zones whose rules have not changed in recent tz database releases, and so on.

## Known failures

`known-failures.txt` lists, one per line, `<case id> <reason>` or `kind:<kind> <reason>` (any case of that kind may fail). With the default seed the list is a ratchet: a failure that is not listed fails the run, and so does a listed id or kind whose cases all pass, so the list only shrinks. With another seed only `kind:` entries excuse failures, and none is checked for passing.

A failure is either a bug in Lina (fix it, add a corpus case for it, and remove the entry) or a difference the specification chooses (encode Lina's rule in the oracle instead of listing it).
