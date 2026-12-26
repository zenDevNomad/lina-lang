# Lina Release Checklist

Use this checklist for stable releases such as `v0.2.0`.

## Preconditions

- The release commit is selected.
- The release commit carries the release version (steps 1 and 2 of [cutting a release](releasing.md#cutting-a-release)), so that the gate below checks the versions, the POMs and the website's changelog.
- `docs/spec/` matches the implementation.
- `CHANGELOG.md` has an entry for the version, headed `## <version>`. The release workflow uses that entry as the body of the GitHub release.

## Verification

Run the full repo gate:

```sh
cargo run -q -p xtask -- ci
```

The full check includes the performance gate, the workspace and the editor extension. To repeat individual checks, run the relevant command below.

```sh
cargo run -q -p xtask -- perf-check
cargo run -q -p lina-cli -- test --tag streaming
cargo test -q -p lina-lsp
cargo test -q -p ralsr-lina
cd editors/vscode && npm test
```

Record anything that turns up as a `release-blocker` issue, or mark it as explicitly non-blocking.

## Blocker review

- Every `release-blocker` issue is closed.
- Intentionally deferred work has moved to follow-up issues or milestones.

## Tagging

Push the release commit to `main`. Once its CI run and the local checks pass, follow these steps.

1. Make sure the tagged commit is the one that passed the gate, with the release version and the `## <version>` entry in `CHANGELOG.md`.
2. Create and push the annotated tag, for example `git tag -a v0.2.0 -m "Lina 0.2.0" && git push origin v0.2.0`.

## The release workflow

Pushing a `v*` tag runs `.github/workflows/release.yml`:

| Job | What it does |
| --- | --- |
| `plan` | Requires a stable tag matching the workspace version, release notes and green push CI for the exact commit on `main`. Manual builds run the full suite without publishing. Existing releases skip publication. |
| `java-wasm` | Builds the Java WebAssembly module alongside the native targets. |
| `dist-prep` | Runs `cargo run -p xtask -- dist-prep`: compares the default licenses in `about.toml` and `deny.toml`, checks the build matrix, `about.toml` and the VS Code targets (`editors/vscode/scripts/targets.mjs`) against `[workspace.metadata.dist]` in `Cargo.toml` and the versions of the bindings and the extension against the workspace version, renders the `THIRD-PARTY-LICENSES*.html` bundles of the archives, the jars, the Node packages and the wheels with `cargo about` and writes the CycloneDX SBOMs `lina-<version>.cdx.json` and `lina-lsp-<version>.cdx.json` with `cargo cyclonedx`. |
| `build` | Builds `lina` and `lina-lsp` with `cargo auditable build --profile dist` (dependency list embedded in the binary, build paths remapped) for x86_64 and aarch64 Linux (glibc and static musl), macOS (Apple silicon and Intel) and Windows (x86_64 and aarch64); smoke-tests them; signs them when the signing secrets exist; packages `lina-<version>-<target>.tar.gz` (`.zip` on Windows) with a `.sha256` file. Outside musl it also builds `lina-capi` for the `lina-java` jar. |
| `java` | Builds and tests `lina-java` (with the `lina-capi` of six platforms) and `lina-java-wasm`. Requires sources and generated API documentation for each library before staging the Maven Central bundle. |
| `python-wheels`, `python-sdist` | Builds abi3 wheels with maturin for manylinux and musllinux (x86_64, aarch64), macOS (both) and Windows x64, tests those the runner can load, and the sdist. |
| `node-native`, `node-package` | Builds the Node module for Linux glibc, macOS and Windows (x64, arm64), tests it, and packs `@ralsr/lina-<platform>` packages and `@ralsr/lina`. |
| `vscode` | Packages one VSIX per platform from the archives with `npm run package -- --all --bin-dir`. |
| `publish` | Writes `SHA256SUMS`, creates build provenance attestations for every file (attestations of both SBOMs for the archives), and creates the GitHub release with all files. |
| `container` | Builds `ghcr.io/zendevnomad/lina-lang:<version>` and `:latest` for linux/amd64 and linux/arm64 from the musl binaries on distroless (`packaging/container/Dockerfile`), smoke-tests both images before pushing and attests the published image (and signs it with keyless cosign when the repository variable `COSIGN_KEYLESS` is `true`). |
| `homebrew` | Renders `packaging/homebrew/lina.rb.tmpl` from the release's `SHA256SUMS` with `cargo run -p xtask -- homebrew-formula`, attaches `lina.rb` to the release and, with `HOMEBREW_TAP_TOKEN`, pushes it to the `zenDevNomad/homebrew-tap` repository. |
| `maven-central`, `pypi`, `npm`, `vscode-marketplaces` | After `publish`, on tag pushes only, in the `release` environment: publish to Maven Central, PyPI, npm, and the Visual Studio Marketplace and Open VSX, each only when its secrets (for PyPI, the variable) exist. |

Secrets, all optional; the steps that need them are skipped without them. How to obtain each one, and the other setup, is in [releasing.md](releasing.md).

| Secret | Used for |
| --- | --- |
| `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY` | `codesign` with the hardened runtime (a base64 Developer ID Application `.p12`) |
| `APPLE_ID`, `APPLE_TEAM_ID`, `APPLE_APP_PASSWORD` | Notarization with `notarytool` |
| `WINDOWS_CERTIFICATE`, `WINDOWS_CERTIFICATE_PASSWORD` | Authenticode signing with `signtool` (a base64 `.pfx`) |
| `HOMEBREW_TAP_TOKEN` | Pushing the formula to the tap |
| `MAVEN_CENTRAL_USERNAME`, `MAVEN_CENTRAL_PASSWORD`, `MAVEN_GPG_PRIVATE_KEY`, `MAVEN_GPG_PASSPHRASE` | `maven-central`: every `de.ralsr.lina` artifact (`xtask/src/maven.rs`) |
| `NPM_TOKEN` | `npm`: `@ralsr/lina` and its platform packages |
| `VSCE_PAT`, `OVSX_PAT` | `vscode-marketplaces`: the Visual Studio Marketplace and Open VSX |
| (variable) `PYPI_TRUSTED_PUBLISHING` | `pypi`: trusted publishing of `ralsr-lina`, no secret |

To rebuild the artifacts of an existing tag without publishing, run the workflow manually from the tag (`gh workflow run release.yml --ref v0.2.0`).

After the workflow finishes, check the release page, then verify one archive:

```sh
gh release download v0.2.0 -p 'lina-0.2.0-x86_64-unknown-linux-musl.tar.gz' -p SHA256SUMS
sha256sum --check --ignore-missing SHA256SUMS
gh attestation verify lina-0.2.0-x86_64-unknown-linux-musl.tar.gz --repo zenDevNomad/lina-lang
```

Once the signed download manifest is on main, pin its full commit in the README Nix command.
Run the **Test release packages** workflow on main. The Nix job compares the CLI and language server from that public reference with the workspace version.

## After the release

- Open the next milestone if needed.
- Move deferred items into follow-up issues.
