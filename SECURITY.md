# Security policy

Lina runs scripts and parses data that may come from untrusted sources, so reports about crashes, resource exhaustion, sandbox escapes (file, network or environment access a host did not grant) and parser bugs are welcome.

## Reporting a vulnerability

Report privately through GitHub's **"Report a vulnerability"** button on the repository's Security tab. Please do not open a public issue for a security problem.

Include the Lina version (`lina --version`), the script, the input and what happened. Please let us know if you prefer to remain anonymous in an advisory.

## Supported versions

Before 1.0, only the latest release receives security fixes.

## Running untrusted scripts

Restrict host access and set resource limits before running code from other people. Embedded hosts configure compilation and execution separately. The CLI counts compilation against the run timeout.

- **Restrict access.** Choose module roots at compile time. At run time, use the host's [untrusted mode](docs/hosts.md#privileges) to deny access to the environment, resources, nested execution and host properties. Grant only the privileges the script needs.
- **Set resource limits.** By default, the engine has no step limit, output byte limit, memory budget or timeout. Set a memory budget and deadline for compilation, then set all four [run limits](docs/hosts.md#limits-in-every-host) where the host supports them. The playground's JavaScript wrapper sets a 50,000,000-step limit. Its WebAssembly engine has no clock.
- **Leave memory headroom.** Lina checks usage periodically. A run can exceed its budget between checks, and host-owned buffers fall outside it. Rust hosts must [configure allocation tracking](docs/hosts.md#the-memory-limit) to enforce a memory budget.

The CLI's `--untrusted` flag denies runtime privileges, skips project dependencies and ignores `LINA_PATH`. It does not set resource limits. Keep the script directory and any explicit `--path` directories free of unrelated files. The [CLI guide](docs/cli.md#running-untrusted-scripts) includes a complete example.

Lina reports a resource limit as `LR010` and a timeout or cancellation as `LR011`. Scripts cannot catch these errors. Invalid input, including a document beyond its nesting limit, can produce a format error (`LR007`).
