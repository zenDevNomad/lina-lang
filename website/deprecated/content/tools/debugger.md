---
title: Debugger
description: Set breakpoints in Lina scripts, step through them and inspect values with lina dap.
sidebar:
  order: 6
---

`lina dap` is a debugger that speaks the [Debug Adapter Protocol](https://microsoft.github.io/debug-adapter-protocol/) on standard input and output. Editors start it for you: the VS Code extension contributes a `lina` debug type, and nvim-dap and other DAP clients can launch it the same way. One debug session runs one script once.

## In VS Code

Open a script and press F5; the extension debugs the open file. To give it inputs, add an entry to `.vscode/launch.json`:

```json title=".vscode/launch.json"
{
  "version": "0.2.0",
  "configurations": [
    {
      "type": "lina",
      "request": "launch",
      "name": "Debug the order mapping",
      "program": "${workspaceFolder}/src/orders.lina",
      "inputs": { "payload": "${workspaceFolder}/samples/orders.json" },
      "path": ["${workspaceFolder}/modules"],
      "stopOnEntry": false
    }
  ]
}
```

| Attribute | Meaning |
| --- | --- |
| `program` | The script to debug. Required. |
| `inputs` | An object from input name to file. The format comes from the file's extension. |
| `path` | Module directories, as `--path` on the command line. |
| `stopOnEntry` | Stop at the first expression instead of running to the first breakpoint. |

A script that does not compile fails the launch with its diagnostic.

## What you can do

- **Breakpoints** on lines of the script and of the modules it imports. A breakpoint is verified when an expression the debugger can stop at starts on its line: a call, an operator, a condition, a selector, a `match` and the like. A line that holds only a literal or a name has nothing to stop at.
- **Stepping**: continue, step over, step in, step out and pause. Stepping moves from line to line; step out stops at the caller's next expression.
- **Call stack**: one frame per function call in progress, named after the function, with `main` for the script's body.
- **Variables**: the parameters and the `var`s bound so far in the innermost frame. Objects and arrays expand.
- **Output**: the script's output, or its error, arrives in the debug console when the run ends.

## Limits

Not supported yet: conditional breakpoints and hit counts, evaluating expressions while stopped, the values of outer frames, and debugging streamed runs. Stopping the session cancels a run that is still going.

## Other editors

Any DAP client can run `lina dap` as an executable adapter. Its `launch` request takes the same attributes as the VS Code configuration above.

## Next steps

- [Errors and debugging](/lina/guide/errors-and-debugging/): reading errors and logging values.
- [Testing](/lina/tools/testing/): turn the bug you found into a test.
