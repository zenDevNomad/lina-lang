---
title: REPL
description: Explore data and try expressions interactively with lina repl.
sidebar:
  order: 5
---

`lina repl` is an interactive session: type an expression and see its value at once. It is the quickest way to poke at an unfamiliar input file or to work out a tricky selector before it goes into a script.

```text
lina repl [--path DIR[:DIR...]] [FILE]
```

Passing a `.lina` file loads it first, as `:load` does: the session keeps its header and runs its body, if it has one.

## A session

Bind an input, keep a helper function, and query the data:

```text
$ lina repl
lina> :output json
lina> :input payload orders.json
lina> var total = (order) -> sum(order.items map (item) -> item.price * item.qty)
lina> payload.orders map (order) -> total(order)
[
  21,
  13
]
lina> :type payload.orders[0]
{id: String, customer: String, items: Array<{price: Number, qty: Number}>}
lina> :show
%lina 0.1
output application/json
var total = (order) -> sum(order.items map (item) -> item.price * item.qty)
---
…
```

Entries come in two kinds:

- An **expression** runs at once, and its value is printed in the current output format.
- A **directive** (`var`, `type`, `import`, `ns`, `input`, `output` or `schema`) is kept for later entries. Declaring a name again replaces the earlier declaration; a directive that does not compile is reported and dropped.

An entry continues on the next line while a bracket or string is still open, or when the line ends with `\`, `->`, `=` or `,`. An empty line ends it early.

## Commands

| Command | What it does |
| --- | --- |
| `:input NAME FILE [MIME]` | Bind an input. The format comes from the file's extension; a media type or a bare extension such as `csv` overrides it. |
| `:inputs` | List the bound inputs with their format and size. |
| `:type EXPR` | Run `EXPR` and print the type of its value. |
| `:output MIME` | Set the format results are printed in, such as `json`, `application/xml` or `application/csv`. Set it at the start of a session; `json` is a good default. |
| `:load FILE` | Load a script: keep its header and run its body, if it has one. The file's directory becomes a module directory, and in a project with a `lina.toml` its dependencies become importable too. |
| `:show` | Print the script that entries currently run in. |
| `:reset` | Clear the header and the inputs. |
| `:help` | List the commands. |
| `:quit` | Leave the session. Ctrl-D does too. |

## History and scripting

In a terminal, lines can be edited and recalled with the arrow keys. The history is kept in `~/.lina_history`; set `LINA_HISTORY` to another file, or to an empty value to keep no history.

Without a terminal, the REPL reads entries from standard input and prints no prompts. The session above was produced that way:

```sh
lina repl < session.txt
```

Such a session exits with code 1 when any entry failed, and 0 otherwise, so a script can check it.

## Next steps

- [Selectors](/lina/guide/selectors/): what to try in the REPL first.
- [Command line](/lina/tools/cli/): run the finished script with `lina run`.
