# Releasing Lina

This page covers what the maintainer has to set up once (accounts, secrets, repository settings), how a release is cut, and what can be checked locally before tagging. The gates a release must pass (the repo gate, the blocker review, the changelog entry) are in the [release checklist](release-checklist.md), which also describes each job of the release workflow.

## Website downloads and package managers

The `v<version>` release includes the command-line tools, libraries, container and editor packages. The [website downloads](../website/README.md#package-the-website-downloads) bundle the tools with runnable examples. Build them at the same tag. Their names include the source revision and end in `-signed.tar.gz` or `-signed.zip`.

1. Follow the [website procedure](../website/README.md#sign-the-downloads) to attest the website files on `main`. Verify the signed archives, executables and browser engine. Attach the five bundles and Rust source archive to the existing GitHub release. Leave the original release files unchanged.
2. Update the [Homebrew formula](https://github.com/zenDevNomad/homebrew-tap) and [Scoop manifest](https://github.com/zenDevNomad/scoop-bucket) with the versioned download URLs and SHA-256 digests. The Nix flake reads the download manifest directly.
3. Run [package checks](../.github/workflows/package-checks.yml) with **Sign packages for a GitHub release** enabled. Verify the tested Linux and Chocolatey packages with `gh attestation verify FILE --repo zenDevNomad/lina-lang --cert-identity https://github.com/zenDevNomad/lina-lang/.github/workflows/package-checks.yml@refs/heads/main --source-digest COMMIT`. Upload those files with `gh release upload`. The WinGet manifests are for a separate submission.
4. After the site deploys, run [the installation checks](../.github/workflows/check-downloads.yml) against the published downloads.

## What a release produces

Pushing a `v*` tag runs `.github/workflows/release.yml`. A manual run or a tag that already has a GitHub release rebuilds the artifacts without publishing. For a new tag the workflow publishes the following artifacts.

- `lina-<version>-<target>.tar.gz` (`.zip` on Windows) for each release target, each with a `.sha256` file. Every archive holds `lina`, `lina-lsp` (the language server), `LICENSE`, `NOTICE`, `README.md`, `THIRD-PARTY-LICENSES.html` (for `lina`) and `THIRD-PARTY-LICENSES-lina-lsp.html`.
- `lina-java-<version>.jar` (the FFM binding with `lina-capi` for Linux glibc, macOS and Windows, x86_64 and aarch64 each) and `lina-java-wasm-<version>.jar` (the Chicory backend with `lina-capi` for `wasm32-wasip1`), each with the third-party notices of its compiled code in `META-INF/THIRD-PARTY-LICENSES.html`.
- `ralsr_lina-<version>-cp39-abi3-<platform>.whl`, the Python wheels of the `ralsr-lina` package (abi3: one per platform for CPython 3.9 and newer) for manylinux and musllinux on x86_64 and aarch64, macOS on both, and Windows x64, plus the sdist `ralsr_lina-<version>.tar.gz`. Each wheel carries `LICENSE`, `NOTICE` and `THIRD-PARTY-LICENSES.html` in `.dist-info/licenses/`.
- `ralsr-lina-<version>.tgz` (`@ralsr/lina`) and `ralsr-lina-<platform>-<version>.tgz` (`@ralsr/lina-<platform>`, the prebuilt Node module) for `linux-x64-gnu`, `linux-arm64-gnu`, `darwin-x64`, `darwin-arm64`, `win32-x64` and `win32-arm64`. `@ralsr/lina` lists the platform packages as optional dependencies, so npm installs only the matching one. Each platform package carries `THIRD-PARTY-LICENSES.html` beside `lina.node`.
- `lina-vscode-<vscode-target>.vsix`, the VS Code extension for each of the eight platforms of `editors/vscode/scripts/targets.mjs`, with `lina` and `lina-lsp` from the archives in `server/`, together with their `THIRD-PARTY-LICENSES*.html` and `NOTICE`.
- `SHA256SUMS` over every file attached to the release, each under its own name: the archives, jars, wheels, sdist, npm tarballs, VSIX files and the SBOMs. The workflow fails when a kind of file is missing from it.
- `lina-<version>.cdx.json` and `lina-lsp-<version>.cdx.json`, CycloneDX 1.5 SBOMs of the `lina` and `lina-lsp` binaries.
- Build provenance attestations for every file and attestations of both SBOMs for every archive (`actions/attest-build-provenance`, `actions/attest-sbom`), verifiable with `gh attestation verify`.
- `ghcr.io/zendevnomad/lina-lang:<version>` (and `:latest` for a final release) for linux/amd64 and linux/arm64, with a provenance attestation, a BuildKit SBOM and, when enabled, a keyless cosign signature.
- `lina.rb`, the Homebrew formula, attached to the release and, with a tap token, pushed to the tap (final releases only: a release candidate leaves the tap at the last final release).
- With their credentials, on Maven Central: `de.ralsr.lina:lina-java`, `lina-java-wasm`, `camel-lina`, `lina-spring-boot-starter`, `quarkus-lina` and `quarkus-lina-deployment`, `camel-quarkus-lina` and `camel-quarkus-lina-deployment`, and the parent POMs `quarkus-lina-parent` and `camel-quarkus-lina-parent` (the list is `ARTIFACTS` in `xtask/src/maven.rs`); and `ralsr-lina` on PyPI, `@ralsr/lina` and its platform packages on npm, and, for a final release, the extension on the Visual Studio Marketplace and Open VSX.

The `publish` job requires the full CI workflow on the tag and successful builds of every artifact. The registry and container jobs depend on `publish`. Before pushing an image, the container job runs a transformation on both Linux architectures. CI also runs the [binding test suites](testing.md#binding-test-suites). The release jobs test the packaged bindings on the platforms that can load them.

The CLI, language server, C library, Node addons and Python extensions carry a `.dep-v0` dependency section from `cargo-auditable`. The workflow checks for it and scans the binaries for build paths on all three operating systems. Maturin calls Cargo directly, so the wheel job supplies the wrapper and metadata options of the pinned `cargo-auditable` version. Update them together.

[Native-image tests](hosts.md#running-native-integration-tests) require GraalVM and run separately. There are no Python wheels for Windows on Arm and no prebuilt Node module for musl (Alpine). The Linux glibc builds run on Ubuntu 22.04, so the Node module and `lina-java`'s Linux library need glibc 2.35 or newer.

### Release targets

| Target | Runner | Smoke-tested | Notes |
| --- | --- | --- | --- |
| `x86_64-unknown-linux-gnu` | `ubuntu-22.04` | yes | glibc 2.35 or newer |
| `x86_64-unknown-linux-musl` | `ubuntu-22.04` | yes | static; used by the container and the Linux Homebrew formula |
| `aarch64-unknown-linux-gnu` | `ubuntu-22.04-arm` | yes | |
| `aarch64-unknown-linux-musl` | `ubuntu-22.04-arm` | yes | static |
| `x86_64-apple-darwin` | `macos-26-intel` | yes | |
| `aarch64-apple-darwin` | `macos-26` | yes | |
| `x86_64-pc-windows-msvc` | `windows-2022` | yes | |
| `aarch64-pc-windows-msvc` | `windows-2022` | no | cross-compiled with the image's MSVC ARM64 tools |

The list lives in `[workspace.metadata.dist] targets` in the root `Cargo.toml`. The matrix of the `build` job in `release.yml`, `targets` in `about.toml` and the Rust targets of `--all` in `editors/vscode/scripts/targets.mjs` must match it; `cargo run -p xtask -- dist-prep` fails when they differ, and the release workflow runs that check first. The same command checks that the bindings and the extension carry the workspace version (next section).

### Checking the targets locally

CI on pushes builds neither Windows nor arm64 Linux. `cargo run -p xtask -- cross-check [FILTER…]` builds `lina`, `lina-lsp` and `lina-capi` for all eight release targets on one machine: Linux with `cargo zigbuild` (glibc 2.35 for the `-gnu` targets, as on the runner), macOS with Apple's linker, and Windows through its GNU ABI (`x86_64-pc-windows-gnu`, `aarch64-pc-windows-gnullvm`) with zig. It needs `cargo-zigbuild`, `zig` and the Rust targets (`rustup target add …`; the command names the missing ones).

On 2026-10-21 all eight built and linked on an Apple silicon Mac, and the `x86_64-apple-darwin` `lina` ran a module import under Rosetta. What this cannot check locally:

- **The MSVC targets themselves.** Linking `*-pc-windows-msvc` needs Microsoft's linker and Windows SDK; `cargo check --target x86_64-pc-windows-msvc` already stops at `psm` (the stack switcher of `stacker`), whose build script assembles with `lib.exe`. The GNU-ABI builds compile and link the same Rust code, every `cfg(windows)` path included, but not the MSVC CRT or `link.exe` flags. `cargo xwin` could link MSVC on a Mac after downloading the SDK under Microsoft's licence; the release's `windows-2022` runner is the check.
- **Running the Linux and Windows builds.** That needs the target system, an emulator or a container runtime (`docker run --platform linux/arm64` runs the arm64 build natively on Apple silicon; see the container steps below). The test suites run only on the host target.

### Why the workflow is hand-written instead of generated by cargo-dist

The metadata uses cargo-dist's keys, so `dist plan` reads the same targets, but the workflow itself is maintained by hand (`allow-dirty = ["ci"]` stops `dist init` from overwriting it). The generated workflow does not cover what this release needs: macOS signing and notarization with our own keychain steps, Authenticode signing, `cargo auditable` builds, the build-path check, smoke tests per target, the distroless image with its attestations, a formula for the existing tap layout, and gating on the reusable CI workflow. Moving to cargo-dist later means running `dist init`, removing `allow-dirty`, and porting those steps into its custom-job hooks.

## One-time setup

Every secret is optional. A step that needs a missing secret is skipped, and the release is still built, checksummed and attested. GitHub does not allow `secrets.*` in `if:`, so each guarded step maps the secret into `env` and tests `env.X != ''`.

### Repository settings

- **Actions permissions**: the jobs request what they need (`contents: write`, `packages: write`, `id-token: write`, `attestations: write`), so the default read-only `GITHUB_TOKEN` setting is fine, but an organization policy must not cap the token below those.
- **Tag protection**: add a ruleset for `refs/tags/v*` so that only maintainers can create or delete release tags.
- **Private vulnerability reporting**: enable it under **Settings, Code security**. [SECURITY.md](../SECURITY.md) asks reporters to use the **Report a vulnerability** button it adds to the Security tab; GitHub offers it on public repositories only.
- **Attestations**: on a private repository, artifact attestations need GitHub Enterprise Cloud; on a public repository they work on every plan. Without them, the two attest steps fail; make the repository public before the first public release.
- **ghcr.io**: the `container` job pushes with the workflow's `GITHUB_TOKEN`. After the first push, open the `lina-lang` package under the owner's Packages, link it to this repository, and set its visibility to public.
- **Keyless cosign** (optional): set the repository variable `COSIGN_KEYLESS` to `true`. The signature is recorded in the public Sigstore transparency log under the repository's identity, which is why it is opt-in. Verify it with:

  ```sh
  cosign verify ghcr.io/zendevnomad/lina-lang:<version> \
    --certificate-identity-regexp '^https://github.com/zenDevNomad/lina-lang/' \
    --certificate-oidc-issuer https://token.actions.githubusercontent.com
  ```

### Secrets used by the release workflow

| Secret | Account needed | How to produce it |
| --- | --- | --- |
| `APPLE_CERTIFICATE` | Apple Developer Program membership (organization or individual) | Create a **Developer ID Application** certificate, export it with its private key from Keychain Access as a `.p12`, then `base64 -i cert.p12 \| pbcopy`. |
| `APPLE_CERTIFICATE_PASSWORD` | | The password chosen when exporting the `.p12`. |
| `APPLE_SIGNING_IDENTITY` | | The certificate's common name, such as `Developer ID Application: Example GmbH (ABCDE12345)` (`security find-identity -v -p codesigning`). |
| `APPLE_ID` | The Apple ID of a team member | Used by `notarytool`. |
| `APPLE_TEAM_ID` | | The ten-character team ID from the developer account's Membership page. |
| `APPLE_APP_PASSWORD` | | An app-specific password for that Apple ID, created at appleid.apple.com (Sign-In and Security, App-Specific Passwords). |
| `WINDOWS_CERTIFICATE` | An OV code-signing certificate from a CA | The certificate with its private key as a `.pfx`, base64-encoded. |
| `WINDOWS_CERTIFICATE_PASSWORD` | | The `.pfx` password. |
| `HOMEBREW_TAP_TOKEN` | The `zenDevNomad/homebrew-tap` repository | A fine-grained personal access token with **Contents: read and write** on that repository only. |

Signing is skipped without `APPLE_CERTIFICATE` or `WINDOWS_CERTIFICATE`; notarization is skipped without `APPLE_ID` and `APPLE_APP_PASSWORD`. The binary is notarized inside a zip, because a bare executable cannot be stapled; Gatekeeper looks the ticket up online.

Windows: since June 2023, CAs issue code-signing keys only on hardware tokens or cloud HSMs, so a new certificate usually cannot be exported as a `.pfx`. The `.pfx` step works for certificates that can be. Otherwise replace the "Sign (Windows)" step with the signing service's action, such as `azure/trusted-signing-action` for Azure Trusted Signing (secrets: `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET`, plus the account and certificate profile names), keeping the same `env.X != ''` guard.

The Homebrew tap: create the public repository `zenDevNomad/homebrew-tap` with an empty `Formula/` directory. Users then install with `brew install zendevnomad/tap/lina`.

### Registries

The jobs `maven-central`, `pypi`, `npm` and `vscode-marketplaces` run after `publish`, on tag pushes only (a manual run builds the files but publishes nothing), in the GitHub environment `release`. Create that environment under **Settings, Environments**, limit its deployment branches and tags to the tag pattern `v*`, and store the secrets below as its secrets so that only release builds can read them. A required reviewer on the environment makes every registry upload wait for an approval. Each job skips its steps, with a notice, when its secrets are missing.

| Secret or variable | Job | Account needed | How to produce it |
| --- | --- | --- | --- |
| `MAVEN_CENTRAL_USERNAME`, `MAVEN_CENTRAL_PASSWORD` | `maven-central` | An account on [central.sonatype.com](https://central.sonatype.com) with the namespace `de.ralsr` verified | **View Account, Generate User Token**; the token's username and password (not the login). |
| `MAVEN_GPG_PRIVATE_KEY` | `maven-central` | | An ASCII-armored secret key: `gpg --quick-generate-key 'Lina releases <releases@example.org>' ed25519 sign 3y`, then `gpg --armor --export-secret-keys <id>`. Publish the public key: `gpg --keyserver keyserver.ubuntu.com --send-keys <id>`. |
| `MAVEN_GPG_PASSPHRASE` | `maven-central` | | The key's passphrase (empty if it has none). |
| `PYPI_TRUSTED_PUBLISHING` (repository variable, `true`) | `pypi` | A PyPI account that owns the project `ralsr-lina`, or a pending publisher for it | On PyPI, **Publishing, Add a new publisher** (pending publisher for a new project): owner `zenDevNomad`, repository `lina-lang`, workflow `release.yml`, environment `release`. No secret: the job exchanges its OIDC token. Then set the variable. |
| `NPM_TOKEN` | `npm` | An npm account in the organization that owns the `@ralsr` scope | A granular access token with **Read and write** on the `@ralsr` packages (or the scope), with 2FA bypass for automation. The packages are published with `--provenance`, which npm accepts only when `repository.url` in each package names the repository the workflow runs in. |
| `VSCE_PAT` | `vscode-marketplaces` | A member of the Marketplace publisher `ralsr` | An Azure DevOps personal access token, organization **All accessible organizations**, scope **Marketplace (Manage)**. See [editors/vscode/PUBLISHING.md](../editors/vscode/PUBLISHING.md). |
| `OVSX_PAT` | `vscode-marketplaces` | The owner of the Open VSX namespace `ralsr` | An access token from the account settings on open-vsx.org; create the namespace once with `npx ovsx create-namespace ralsr -p <token>`. |

Maven Central: the namespace `de.ralsr` is verified with a DNS TXT record on `ralsr.de`, which the portal shows when the namespace is added. Without control of that domain, the group ID has to change (for example to `io.github.ralsr`, verified through the GitHub account) in every POM under `bindings/` and in docs/hosts.md. The job signs every jar and POM with the key, adds MD5 and SHA-1 files, and uploads one bundle through the [Publisher API](https://central.sonatype.org/publish/publish-portal-api/) with `publishingType=AUTOMATIC`: the deployment is released as soon as it validates, and the job waits up to 30 minutes for that. Central requires `url`, `developers`, `scm`, a sources jar and a javadoc jar, which the POMs and the `java` job provide. To check a deployment by hand first, change `AUTOMATIC` to `USER_MANAGED` in `release.yml` and press **Publish** in the portal. A version on Central cannot be replaced or deleted.

npm: `@ralsr/lina-<platform>` packages are published before `@ralsr/lina`. A prerelease goes to the dist-tag `next` instead of `latest`. `bindings/node/package.json` stays `"private": true` in the repository; the `node-package` job removes the flag in the packed copy.

PyPI: a prerelease such as `0.1.0-rc1` becomes the PEP 440 version `0.1.0rc1`, which pip installs only with `--pre`.

VS Code: the Marketplace does not accept a prerelease suffix, so `editors/vscode/package.json` keeps the plain version (`0.1.0` for `0.1.0-rc1`); `dist-prep` requires that. A prerelease is packaged with `--pre-release` and attached to its GitHub release, but not published to the Marketplace or Open VSX: both take a version only once, so a candidate published as `0.1.0` would leave the final `0.1.0` unpublishable. `vscode-marketplaces` runs for final releases only.

### Other tokens (not used by `release.yml`)

| Secret | Channel | Notes |
| --- | --- | --- |
| `CARGO_REGISTRY_TOKEN` | crates.io | Only for the tree-sitter grammar crate. The Lina crates set `publish = false`. |
| `NPM_TOKEN` | npm | Also enough for the `tree-sitter-lina` package if the token covers it. |

## Cutting a release

1. Set `version` in `[workspace.package]` of the root `Cargo.toml` and commit it. The `plan` job fails if the tag differs from `v` plus this version; a version with a `-` (such as `0.1.0-rc1`) becomes a prerelease and does not move `:latest`. Set the same version in `bindings/python/Cargo.toml`, `bindings/node/Cargo.toml`, `bindings/node/package.json` and `editors/vscode/package.json` (without the prerelease suffix there), and run `cargo update -w` in `bindings/python` and `bindings/node` so their lock files follow; set the Maven POMs to `<version>-SNAPSHOT` with `cargo run -p xtask -- maven-set-version <version>-SNAPSHOT` (`0.1.0-rc1-SNAPSHOT` for `0.1.0-rc1`), which the `java` job replaces with the release version. `dist-prep` (step 4) fails when one of them differs, and when a published POM lacks the `name`, `description`, `url`, `licenses`, `developers` or `scm` that Central requires.
2. Add a `## <version>` entry to `CHANGELOG.md`; it becomes the release body. Regenerate the website's copy of it with `npm run generate` in `website/` (with `LINA_BIN` naming a `lina` binary); `xtask ci` and the `docs` job of CI, and so the release's `ci` job, fail while the copy is out of date.
3. Pass the gates in the [release checklist](release-checklist.md), including `cargo run -q -p xtask -- ci`, on the commit with the new version.
4. Run the local preparation below. Once the source is on `main`, run `gh workflow run release.yml --ref main` to exercise the full build matrix without publishing.
5. Tag and push: `git tag -a v0.1.0 -m "Lina 0.1.0" && git push origin v0.1.0`.
6. Watch the workflow. Rerun a failed job to retry a transient failure. Once the tag has a release, a full rerun rebuilds and tests the artifacts but skips publication. Retry a failed registry job on the original run. To rebuild without publishing, run `gh workflow run release.yml --ref v0.1.0` or pick the tag under **Use workflow from**. The manual run checks out the selected commit in every job.
7. Verify the release:

   ```sh
   gh release download v0.1.0 -p 'lina-0.1.0-x86_64-unknown-linux-musl.tar.gz' -p SHA256SUMS
   sha256sum --check --ignore-missing SHA256SUMS
   gh attestation verify lina-0.1.0-x86_64-unknown-linux-musl.tar.gz --repo zenDevNomad/lina-lang
   docker run --rm ghcr.io/zendevnomad/lina-lang:0.1.0 --version
   brew install zendevnomad/tap/lina && lina --version
   ```

   On a Mac, `spctl --assess --type execute -vv "$(which lina)"` reports `source=Notarized Developer ID` when signing and notarization ran.

   The registries, when they were configured:

   ```sh
   pip install ralsr-lina==0.1.0 && python -c 'import lina; print(lina.compile("output application/json --- 1").run().text)'
   npm view @ralsr/lina@0.1.0 optionalDependencies
   curl -sI https://repo1.maven.org/maven2/de/ralsr/lina/lina-java-wasm/0.1.0/lina-java-wasm-0.1.0.pom | head -n1
   npx @vscode/vsce show ralsr.lina-vscode
   ```

   Maven Central can take up to an hour to show a release on `repo1.maven.org` after the deployment reports `PUBLISHED`.

## Local preparation

These need no secrets and produce the same files as CI.

Check the target lists and write the licence bundles and the SBOMs to `target/dist-prep/`:

```sh
cargo run -p xtask -- dist-prep
```

There is one bundle per artifact that ships compiled code (`LICENSE_BUNDLES` in `xtask/src/dist.rs`). The website's playground gets its own, `playground/THIRD-PARTY-LICENSES.html`, from `cargo run -p xtask -- playground`. It needs `cargo-about` and `cargo-cyclonedx`, and names the missing tool with its install command: `cargo install --locked cargo-about --features cli` and `cargo install --locked cargo-cyclonedx` (cargo-about builds its command only with the `cli` feature).

Build the release binary for this machine, with build paths remapped as in CI:

```sh
RUSTFLAGS="--remap-path-prefix=$PWD=/lina --remap-path-prefix=$HOME/.cargo=/cargo" \
  cargo build --locked --profile dist -p lina-cli -p lina-lsp
target/dist/lina --version
```

Package the VS Code extension for this machine from those binaries (`darwin-arm64` on Apple silicon):

```sh
cd editors/vscode && npm ci
npm run package -- --target darwin-arm64 --server ../../target/dist/lina-lsp --cli ../../target/dist/lina
```

Build the jars, a wheel and the Node module locally. `xtask java` finds a JDK 25 or newer and runs every binding's tests with Maven 3.9. The local jar holds this machine's `lina-capi`. The next steps generate sources and Javadoc for each library, then stage the unsigned bundle in `target/maven-bundle`. Use the version in the POMs, including the `-SNAPSHOT` suffix for a development build. Staging fails if a Javadoc jar lacks its index or Lina package documentation.

```sh
cargo run -p xtask -- java
mvn -B -ntp -T 1 -f bindings/pom.xml -Dlina.cargo.skip=true -DskipTests -Ddoclint=none \
  package org.apache.maven.plugins:maven-source-plugin:3.3.1:jar-no-fork \
  org.apache.maven.plugins:maven-javadoc-plugin:3.11.2:jar
cargo run -p xtask -- maven-bundle --version "$(mvn -q -f bindings/java/pom.xml help:evaluate -Dexpression=project.version -DforceStdout)"
pip install maturin && maturin build --release --locked --out target/wheels -m bindings/python/Cargo.toml
(cd bindings/node && npm run build && npm test)
```

The `dist` profile is `release` with thin LTO, one codegen unit and stripped symbols. No build path remains in the binaries: `lina test` finds `tests/conformance/cli` from the current directory instead of a compiled-in path, and the workflow fails a binary that contains the checkout's path.

Render the Homebrew formula from a `SHA256SUMS` file (from a release, or one you made over local archives):

```sh
cargo run -p xtask -- homebrew-formula --sums SHA256SUMS --out target/dist-prep/lina.rb
```

It fails when a checksum for one of the formula's four archives is missing.

Build the container image from a static musl binary. On a Mac, `cargo zigbuild` cross-compiles:

```sh
RUSTFLAGS="-C target-feature=+crt-static" \
  cargo zigbuild --locked --profile dist --target aarch64-unknown-linux-musl -p lina-cli
mkdir -p target/container/linux-arm64
cp target/aarch64-unknown-linux-musl/dist/lina target/container/linux-arm64/
cp LICENSE NOTICE target/dist-prep/THIRD-PARTY-LICENSES.html target/container/
docker build --platform linux/arm64 -f packaging/container/Dockerfile -t lina:dev target/container
docker run --rm lina:dev --version
```

## Files

| Path | Purpose |
| --- | --- |
| `.github/workflows/release.yml` | The release workflow |
| `Cargo.toml` (`[profile.dist]`, `[workspace.metadata.dist]`) | The release profile and the target list |
| `about.toml`, `packaging/about.hbs` | cargo-about configuration and the licence bundle template |
| `packaging/container/Dockerfile` | The distroless image |
| `packaging/homebrew/lina.rb.tmpl` | The formula template |
| `xtask/src/dist.rs` | `dist-prep` and `homebrew-formula` |
| `xtask/src/maven.rs` | The published Maven artifacts, their POM checks, `maven-set-version` and `maven-bundle` |
| `bindings/*/pom.xml` | The jars and their Maven Central metadata |
| `bindings/python/pyproject.toml`, `bindings/python/Cargo.toml` | The wheels (maturin, abi3) |
| `bindings/node/package.json`, `bindings/node/index.js` | `@ralsr/lina`; `index.js` loads `lina.node` next to it, else `@ralsr/lina-<platform>` |
| `editors/vscode/scripts/package.mjs`, `editors/vscode/PUBLISHING.md` | The VSIX packaging |
