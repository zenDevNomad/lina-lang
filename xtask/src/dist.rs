//! Release preparation that needs no secrets: the release target and package
//! version checks, the third-party licence bundle, the SBOM and the Homebrew
//! formula.
//!
//! `dist-prep` is what the `dist-prep` job of .github/workflows/release.yml
//! runs; `homebrew-formula` renders packaging/homebrew/lina.rb.tmpl from a
//! `SHA256SUMS` file for the `homebrew` job. See docs/releasing.md.

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{Context, Result, bail};

use crate::{repo_root, run, target_dir, toml_field};

/// A third-party licence bundle: the notices of every crate compiled into
/// one release artifact.
struct LicenseBundle {
    manifest: &'static str,
    /// The target to resolve dependencies for, when it is not one of the
    /// native release targets of about.toml.
    target: Option<&'static str>,
    file: &'static str,
}

/// Every artifact that ships compiled code carries its bundle: the archives
/// (`lina`, `lina-lsp`; also the VSIX, Homebrew and the container), the jar
/// natives (`lina-capi`), the WebAssembly module of `lina-java-wasm`, the
/// Node packages and the Python wheels. release.yml copies each into its
/// artifact; the names all start with `THIRD-PARTY-LICENSES`.
const LICENSE_BUNDLES: &[LicenseBundle] = &[
    LicenseBundle {
        manifest: "crates/lina-cli/Cargo.toml",
        target: None,
        file: "THIRD-PARTY-LICENSES.html",
    },
    LicenseBundle {
        manifest: "crates/lina-lsp/Cargo.toml",
        target: None,
        file: "THIRD-PARTY-LICENSES-lina-lsp.html",
    },
    LicenseBundle {
        manifest: "crates/lina-capi/Cargo.toml",
        target: None,
        file: "THIRD-PARTY-LICENSES-lina-capi.html",
    },
    LicenseBundle {
        manifest: "crates/lina-capi/Cargo.toml",
        target: Some("wasm32-wasip1"),
        file: "THIRD-PARTY-LICENSES-lina-capi-wasm.html",
    },
    LicenseBundle {
        manifest: "bindings/node/Cargo.toml",
        target: None,
        file: "THIRD-PARTY-LICENSES-node.html",
    },
    LicenseBundle {
        manifest: "bindings/python/Cargo.toml",
        target: None,
        file: "THIRD-PARTY-LICENSES-python.html",
    },
];
const FORMULA_TEMPLATE: &str = "packaging/homebrew/lina.rb.tmpl";
const RELEASE_WORKFLOW: &str = ".github/workflows/release.yml";
const VSCODE_TARGETS: &str = "editors/vscode/scripts/targets.mjs";

/// `dist-prep [--out DIR]` checks the release targets and package versions.
/// It writes the [licence bundles](LICENSE_BUNDLES) and both binary SBOMs
/// (`lina-<version>.cdx.json` and `lina-lsp-<version>.cdx.json`) to `DIR`,
/// which defaults to `target/dist-prep`.
pub fn dist_prep(mut args: impl Iterator<Item = String>) -> Result<()> {
    let mut out = target_dir().join("dist-prep");
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => out = PathBuf::from(args.next().context("--out needs a directory")?),
            other => bail!("unknown dist-prep argument `{other}`"),
        }
    }
    let root = repo_root();
    let version = workspace_version(root)?;
    check_license_policy(root)?;
    let targets = check_release_targets(root)?;
    eprintln!(
        "xtask> release targets agree across Cargo.toml, about.toml, {RELEASE_WORKFLOW} \
         and {VSCODE_TARGETS}: {}",
        targets.join(", ")
    );
    check_package_versions(root, &version)?;
    crate::maven::check_poms(root, &version)?;
    eprintln!(
        "xtask> the bindings, the {} Maven artifacts and the VS Code extension carry version {version}",
        crate::maven::ARTIFACTS.len()
    );

    fs::create_dir_all(&out).with_context(|| format!("creating {}", out.display()))?;
    let out = out
        .canonicalize()
        .with_context(|| format!("resolving {}", out.display()))?;

    let mut missing = Vec::new();
    if cargo_subcommand_available("about") {
        for bundle in LICENSE_BUNDLES {
            render_licenses(root, bundle.manifest, bundle.target, &out.join(bundle.file))?;
        }
    } else {
        missing.push(
            "the licence bundles need cargo-about: cargo install --locked cargo-about --features cli".to_owned(),
        );
    }

    let sbom_name = format!("lina-{version}.cdx.json");
    let lsp_sbom_name = format!("lina-lsp-{version}.cdx.json");
    if cargo_subcommand_available("cyclonedx") {
        let stem = format!("lina-{version}.cdx");
        run(
            root,
            "cargo",
            &[
                "cyclonedx",
                "--manifest-path",
                "crates/lina-cli/Cargo.toml",
                "--format",
                "json",
                "--spec-version",
                "1.5",
                "--target",
                "all",
                "--override-filename",
                &stem,
            ],
        )?;
        // cargo-cyclonedx writes one file next to the manifest of every
        // workspace member; keep those of lina-cli and lina-lsp, the two
        // binaries in the archives, and remove the others.
        for (member, name) in [("lina-cli", &sbom_name), ("lina-lsp", &lsp_sbom_name)] {
            let written = root.join("crates").join(member).join(&sbom_name);
            fs::copy(&written, out.join(name))
                .with_context(|| format!("copying {}", written.display()))?;
        }
        remove_member_sboms(root, &sbom_name)?;
    } else {
        missing.push(
            "the SBOM needs cargo-cyclonedx: cargo install --locked cargo-cyclonedx".to_owned(),
        );
    }

    let names = LICENSE_BUNDLES.iter().map(|bundle| bundle.file);
    for name in names.chain([sbom_name.as_str(), lsp_sbom_name.as_str()]) {
        let path = out.join(name);
        if let Ok(meta) = fs::metadata(&path) {
            eprintln!("xtask> wrote {} ({} bytes)", path.display(), meta.len());
        }
    }
    if !missing.is_empty() {
        bail!(
            "dist-prep is incomplete; install the missing tools and rerun:\n  {}",
            missing.join("\n  ")
        );
    }
    Ok(())
}

/// Renders the third-party licence bundle of the crate at `manifest` (with
/// about.toml and packaging/about.hbs) into `out`. `target` overrides the
/// release targets of about.toml, for WebAssembly builds.
pub fn render_licenses(
    root: &Path,
    manifest: &str,
    target: Option<&str>,
    out: &Path,
) -> Result<()> {
    let mut args = vec![
        "about",
        "generate",
        "--locked",
        "-c",
        "about.toml",
        "-m",
        manifest,
        "-o",
        path_str(out)?,
    ];
    if let Some(target) = target {
        args.extend(["--target", target]);
    }
    args.push("packaging/about.hbs");
    run(root, "cargo", &args)
}

/// `homebrew-formula --sums FILE [--version V] [--out FILE]`: renders the
/// formula template with the archive checksums of a `SHA256SUMS` file.
pub fn homebrew_formula(mut args: impl Iterator<Item = String>) -> Result<()> {
    let root = repo_root();
    let mut sums = None;
    let mut version = None;
    let mut out = target_dir().join("dist-prep").join("lina.rb");
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().with_context(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--sums" => sums = Some(PathBuf::from(value("--sums")?)),
            "--version" => version = Some(value("--version")?),
            "--out" => out = PathBuf::from(value("--out")?),
            other => bail!("unknown homebrew-formula argument `{other}`"),
        }
    }
    let sums = sums.context("homebrew-formula needs --sums <SHA256SUMS>")?;
    let version = match version {
        Some(version) => version,
        None => workspace_version(root)?,
    };
    let checksums = parse_sha256sums(
        &fs::read_to_string(&sums).with_context(|| format!("reading {}", sums.display()))?,
    )?;
    let template = fs::read_to_string(root.join(FORMULA_TEMPLATE))?;
    let formula = render_formula(&template, &version, &checksums)?;
    if let Some(parent) = out.parent().filter(|parent| !parent.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    fs::write(&out, formula).with_context(|| format!("writing {}", out.display()))?;
    eprintln!("xtask> wrote {}", out.display());
    Ok(())
}

/// Maps file names to checksums, from `sha256sum` or `shasum -a 256` output.
fn parse_sha256sums(text: &str) -> Result<BTreeMap<String, String>> {
    let mut sums = BTreeMap::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let (hash, name) = line
            .split_once(char::is_whitespace)
            .with_context(|| format!("malformed SHA256SUMS line `{line}`"))?;
        if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            bail!("malformed checksum in SHA256SUMS line `{line}`");
        }
        let name = name.trim_start().trim_start_matches('*');
        let name = name.rsplit('/').next().unwrap_or(name);
        sums.insert(name.to_owned(), hash.to_ascii_lowercase());
    }
    Ok(sums)
}

/// Replaces `@VERSION@` and each `@SHA256_<TARGET>@` with the checksum of
/// `lina-<version>-<target>.tar.gz`, and drops the template's header comment.
fn render_formula(
    template: &str,
    version: &str,
    checksums: &BTreeMap<String, String>,
) -> Result<String> {
    // The header comment documents the placeholders; it is not rendered.
    let body = template
        .find("\nclass ")
        .map(|start| &template[start + 1..])
        .unwrap_or(template);
    let mut rendered = body.replace("@VERSION@", version);
    let mut missing = Vec::new();
    while let Some(start) = rendered.find("@SHA256_") {
        let Some(len) = rendered[start + 1..].find('@') else {
            bail!("unterminated placeholder in {FORMULA_TEMPLATE}");
        };
        let placeholder = rendered[start..start + len + 2].to_owned();
        let key = &placeholder["@SHA256_".len()..placeholder.len() - 1];
        let archive = format!("lina-{version}-{}.tar.gz", placeholder_target(key));
        let sum = match checksums.get(&archive) {
            Some(sum) => sum.clone(),
            None => {
                missing.push(archive);
                "MISSING".to_owned()
            }
        };
        rendered = rendered.replace(&placeholder, &sum);
    }
    if !missing.is_empty() {
        bail!("SHA256SUMS has no checksum for {}", missing.join(", "));
    }
    if let Some(left) = rendered
        .lines()
        .find(|line| line.contains('@') && line.split('@').nth(1).is_some_and(is_placeholder))
    {
        bail!("unrendered placeholder in the formula: `{}`", left.trim());
    }
    Ok(format!(
        "# Generated from {FORMULA_TEMPLATE} for Lina {version}; do not edit.\n{rendered}"
    ))
}

fn is_placeholder(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
}

/// `AARCH64_APPLE_DARWIN` -> `aarch64-apple-darwin`; `X86_64_...` keeps its
/// underscore.
fn placeholder_target(key: &str) -> String {
    let lower = key.to_ascii_lowercase();
    match lower.strip_prefix("x86_64_") {
        Some(rest) => format!("x86_64-{}", rest.replace('_', "-")),
        None => lower.replace('_', "-"),
    }
}

/// The release bundle and CI share a default license policy. Exceptions
/// apply to individual crates and depend on what the bundle ships.
fn check_license_policy(root: &Path) -> Result<()> {
    let about = fs::read_to_string(root.join("about.toml"))?;
    let deny = fs::read_to_string(root.join("deny.toml"))?;
    let accepted: BTreeSet<String> =
        toml_field(&about, "accepted").context("reading about.toml")?;
    let allowed: BTreeSet<String> =
        toml_field(&deny, "licenses.allow").context("reading deny.toml")?;
    if accepted != allowed {
        bail!(
            "default licenses differ between about.toml and deny.toml: {:?}",
            accepted.symmetric_difference(&allowed).collect::<Vec<_>>()
        );
    }
    Ok(())
}

/// Checks that `[workspace.metadata.dist] targets` in Cargo.toml, the
/// `targets` of about.toml and the build matrix of the release workflow list
/// the same targets, and returns them.
fn check_release_targets(root: &Path) -> Result<Vec<String>> {
    let cargo = fs::read_to_string(root.join("Cargo.toml"))?;
    let source: Vec<String> =
        toml_field(&cargo, "workspace.metadata.dist.targets").context("reading Cargo.toml")?;
    let about: Vec<String> = toml_field(&fs::read_to_string(root.join("about.toml"))?, "targets")
        .context("reading about.toml")?;
    let workflow_text = fs::read_to_string(root.join(RELEASE_WORKFLOW))?;
    let workflow: Vec<String> = workflow_job(&workflow_text, "build")
        .with_context(|| format!("{RELEASE_WORKFLOW} has no `build` job"))?
        .lines()
        .filter_map(|line| line.trim().strip_prefix("- target:"))
        .map(|target| target.trim().to_owned())
        .collect();
    // `npm run package -- --all` in the `vscode` job needs an archive for
    // every VS Code target, so they must be release targets too.
    let vscode = vscode_targets(&fs::read_to_string(root.join(VSCODE_TARGETS))?);

    let expected: BTreeSet<&String> = source.iter().collect();
    let mut problems = Vec::new();
    for (name, list) in [
        ("about.toml", &about),
        (RELEASE_WORKFLOW, &workflow),
        (VSCODE_TARGETS, &vscode),
    ] {
        let actual: BTreeSet<&String> = list.iter().collect();
        for target in expected.difference(&actual) {
            problems.push(format!("{name} is missing {target}"));
        }
        for target in actual.difference(&expected) {
            problems.push(format!(
                "{name} lists {target}, which [workspace.metadata.dist] does not"
            ));
        }
    }
    if !problems.is_empty() {
        bail!(
            "the release targets disagree with [workspace.metadata.dist] in Cargo.toml:\n  {}",
            problems.join("\n  ")
        );
    }
    Ok(source)
}

/// The lines of job `name` in a workflow: from `  name:` to the next job.
fn workflow_job<'a>(workflow: &'a str, name: &str) -> Option<&'a str> {
    let header = format!("\n  {name}:\n");
    let body = &workflow[workflow.find(&header)? + header.len()..];
    let mut end = 0;
    for line in body.split_inclusive('\n') {
        let indent = line.len() - line.trim_start_matches(' ').len();
        if indent == 2 && !line.trim_start().starts_with('#') {
            break;
        }
        end += line.len();
    }
    Some(&body[..end])
}

/// The Rust targets of `--all` in editors/vscode/scripts/targets.mjs: the
/// `"<vscode-target>": "<triple>",` entries of `TARGETS` except linux-armhf,
/// which `DEFAULT_TARGETS` leaves out.
fn vscode_targets(source: &str) -> Vec<String> {
    let Some(start) = source.find("export const TARGETS = {") else {
        return Vec::new();
    };
    source[start..]
        .lines()
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with('}'))
        .filter_map(|line| {
            let (key, value) = line.trim().split_once(':')?;
            let key = key.trim().trim_matches('"');
            let value = value.trim().trim_end_matches(',').trim().trim_matches('"');
            (key != "linux-armhf" && !value.is_empty()).then(|| value.to_owned())
        })
        .collect()
}

/// Checks that the bindings and the VS Code extension carry the workspace
/// version: their packages are versioned by their own manifests, which the
/// release would otherwise publish under a different number.
fn check_package_versions(root: &Path, version: &str) -> Result<()> {
    type Reader = fn(&str) -> Option<String>;
    let mut problems = Vec::new();
    for (file, read) in [
        ("bindings/python/Cargo.toml", package_version as Reader),
        ("bindings/node/Cargo.toml", package_version),
        ("bindings/node/package.json", json_version),
        ("editors/vscode/package.json", json_version),
        ("bindings/java/pom.xml", crate::maven::own_version),
        ("bindings/java-wasm/pom.xml", crate::maven::own_version),
    ] {
        let text =
            fs::read_to_string(root.join(file)).with_context(|| format!("reading {file}"))?;
        let accepted = accepted_versions(file, version);
        match read(&text) {
            Some(found) if accepted.contains(&found) => {}
            Some(found) => problems.push(format!(
                "{file} has version {found}, not {}",
                accepted.join(" or ")
            )),
            None => problems.push(format!("{file} has no version")),
        }
    }
    if !problems.is_empty() {
        bail!(
            "package versions differ from the workspace version {version}:\n  {}",
            problems.join("\n  ")
        );
    }
    Ok(())
}

/// The versions `file` may carry for a release of `version`. The Maven POMs
/// may add `-SNAPSHOT`, which the release workflow drops. The Marketplace
/// takes no prerelease suffix, so the extension carries the plain version
/// (0.1.0 for 0.1.0-rc1) and is published with `--pre-release`.
fn accepted_versions(file: &str, version: &str) -> Vec<String> {
    if file.ends_with("pom.xml") {
        vec![format!("{version}-SNAPSHOT"), version.to_owned()]
    } else if file.starts_with("editors/vscode/") {
        vec![version.split('-').next().unwrap_or(version).to_owned()]
    } else {
        vec![version.to_owned()]
    }
}

/// `version = "..."` of a Cargo manifest's `[package]` table.
fn package_version(manifest: &str) -> Option<String> {
    toml_field(manifest, "package.version").ok()
}

fn json_version(package: &str) -> Option<String> {
    let package: serde_json::Value = serde_json::from_str(package).ok()?;
    Some(package.get("version")?.as_str()?.to_owned())
}

pub(crate) fn workspace_version(root: &Path) -> Result<String> {
    let cargo = fs::read_to_string(root.join("Cargo.toml"))?;
    toml_field(&cargo, "workspace.package.version").context("reading Cargo.toml")
}

/// Removes `<member>/<name>` from every directory under crates/ and xtask/.
fn remove_member_sboms(root: &Path, name: &str) -> Result<()> {
    let mut dirs = vec![root.join("xtask")];
    for entry in fs::read_dir(root.join("crates"))? {
        dirs.push(entry?.path());
    }
    for dir in dirs {
        let path = dir.join(name);
        if path.is_file() {
            fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
        }
    }
    Ok(())
}

pub(crate) fn cargo_subcommand_available(name: &str) -> bool {
    Command::new(env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned()))
        .args([name, "--version"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn path_str(path: &Path) -> Result<&str> {
    path.to_str()
        .with_context(|| format!("{} is not valid UTF-8", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_the_formula_from_sha256sums() {
        let template = fs::read_to_string(repo_root().join(FORMULA_TEMPLATE)).unwrap();
        let mut text = String::new();
        for (index, target) in [
            "aarch64-apple-darwin",
            "x86_64-apple-darwin",
            "aarch64-unknown-linux-musl",
            "x86_64-unknown-linux-musl",
        ]
        .iter()
        .enumerate()
        {
            let hash = format!("{index}").repeat(64);
            text.push_str(&format!("{hash}  lina-1.2.3-{target}.tar.gz\n"));
        }
        text.push_str(&format!("{}  lina-1.2.3.cdx.json\n", "f".repeat(64)));
        let formula =
            render_formula(&template, "1.2.3", &parse_sha256sums(&text).unwrap()).unwrap();
        assert!(formula.contains("version \"1.2.3\""));
        assert!(formula.contains(&format!("sha256 \"{}\"", "3".repeat(64))));
        assert!(formula.contains("download/v1.2.3/lina-1.2.3-x86_64-apple-darwin.tar.gz"));
        assert!(!formula.contains("Placeholders"));
        assert!(!formula.contains("@SHA256_"));
    }

    #[test]
    fn reports_missing_checksums() {
        let template = fs::read_to_string(repo_root().join(FORMULA_TEMPLATE)).unwrap();
        let error = render_formula(&template, "1.2.3", &BTreeMap::new()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("lina-1.2.3-aarch64-apple-darwin.tar.gz")
        );
    }

    #[test]
    fn release_licenses_match_ci() {
        check_license_policy(repo_root()).unwrap();
    }

    #[test]
    fn release_policy_only_reads_the_requested_table() {
        let deny = r#"
            [bans]
            allow = [{name = "other"}]
            [licenses]
            allow = [
                "MIT", # allowed by default
            ]
        "#;
        let allowed: Vec<String> = toml_field(deny, "licenses.allow").unwrap();
        assert_eq!(allowed, ["MIT"]);
        assert!(toml_field::<Vec<String>>("[libloading]\naccepted = ['ISC']", "accepted").is_err());
    }

    #[test]
    fn release_targets_agree() {
        check_release_targets(repo_root()).unwrap();
    }

    #[test]
    fn package_versions_agree() {
        let root = repo_root();
        check_package_versions(root, &workspace_version(root).unwrap()).unwrap();
    }

    #[test]
    fn reads_one_workflow_job() {
        let workflow = "jobs:\n  build:\n    steps:\n      - target: a\n  # note\n      - target: b\n  other:\n      - target: c\n";
        let job = workflow_job(workflow, "build").unwrap();
        assert!(job.contains("target: a") && job.contains("target: b"));
        assert!(!job.contains("target: c"));
        assert!(workflow_job(workflow, "missing").is_none());
    }

    #[test]
    fn reads_vscode_targets() {
        let source = "export const TARGETS = {\n  \"linux-x64\": \"x86_64-unknown-linux-gnu\",\n  \"linux-armhf\": \"armv7-unknown-linux-gnueabihf\",\n};\n";
        assert_eq!(vscode_targets(source), ["x86_64-unknown-linux-gnu"]);
    }

    #[test]
    fn the_extension_carries_no_prerelease_suffix() {
        let vscode = "editors/vscode/package.json";
        assert_eq!(accepted_versions(vscode, "0.1.0-rc1"), ["0.1.0"]);
        assert_eq!(accepted_versions(vscode, "0.1.0"), ["0.1.0"]);
        assert_eq!(
            accepted_versions("bindings/java/pom.xml", "0.1.0-rc1"),
            ["0.1.0-rc1-SNAPSHOT", "0.1.0-rc1"]
        );
        assert_eq!(
            accepted_versions("bindings/node/package.json", "0.1.0-rc1"),
            ["0.1.0-rc1"]
        );
    }

    #[test]
    fn reads_package_versions() {
        assert_eq!(
            package_version("[package]\nname = \"x\"\nversion = \"1.2.3\"\n[workspace]\n")
                .as_deref(),
            Some("1.2.3")
        );
        assert_eq!(
            json_version(r#"{"meta":{"version":"9"},"version":"1.2.3"}"#).as_deref(),
            Some("1.2.3")
        );
        assert_eq!(
            crate::maven::own_version("<project><version>1.2.3-SNAPSHOT</version><plugin><version>9</version></plugin></project>")
                .as_deref(),
            Some("1.2.3-SNAPSHOT")
        );
    }

    #[test]
    fn maps_placeholders_to_targets() {
        assert_eq!(
            placeholder_target("X86_64_UNKNOWN_LINUX_MUSL"),
            "x86_64-unknown-linux-musl"
        );
        assert_eq!(
            placeholder_target("AARCH64_APPLE_DARWIN"),
            "aarch64-apple-darwin"
        );
    }
}
