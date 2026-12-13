//! The Maven artifacts of a release, in one list: their POMs are checked by
//! `dist-prep`, versioned by `maven-set-version` and staged into a Maven
//! Central bundle by `maven-bundle`. Nothing here publishes.

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use roxmltree::{Document, Node};

use crate::{repo_root, target_dir};

/// A published artifact: its module directory under `bindings/`, its
/// artifact ID, and whether it is a jar (with sources and javadoc) or a
/// parent POM.
pub struct Artifact {
    pub dir: &'static str,
    pub id: &'static str,
    pub jar: bool,
}

/// Every artifact the release stages, parents before their modules. The
/// aggregator `bindings/pom.xml` and the Quarkus integration tests are not
/// published: no published POM names them as a parent.
pub const ARTIFACTS: &[Artifact] = &[
    Artifact {
        dir: "java",
        id: "lina-java",
        jar: true,
    },
    Artifact {
        dir: "java-wasm",
        id: "lina-java-wasm",
        jar: true,
    },
    Artifact {
        dir: "camel-lina",
        id: "camel-lina",
        jar: true,
    },
    Artifact {
        dir: "lina-spring-boot-starter",
        id: "lina-spring-boot-starter",
        jar: true,
    },
    Artifact {
        dir: "quarkus-lina",
        id: "quarkus-lina-parent",
        jar: false,
    },
    Artifact {
        dir: "quarkus-lina/runtime",
        id: "quarkus-lina",
        jar: true,
    },
    Artifact {
        dir: "quarkus-lina/deployment",
        id: "quarkus-lina-deployment",
        jar: true,
    },
    Artifact {
        dir: "camel-quarkus-lina",
        id: "camel-quarkus-lina-parent",
        jar: false,
    },
    Artifact {
        dir: "camel-quarkus-lina/runtime",
        id: "camel-quarkus-lina",
        jar: true,
    },
    Artifact {
        dir: "camel-quarkus-lina/deployment",
        id: "camel-quarkus-lina-deployment",
        jar: true,
    },
];

/// What Maven Central requires of every POM, besides coordinates.
const REQUIRED: &[&str] = &[
    "name",
    "description",
    "url",
    "licenses",
    "developers",
    "scm",
];

fn pom_path(root: &Path, artifact: &Artifact) -> PathBuf {
    root.join("bindings").join(artifact.dir).join("pom.xml")
}

/// Project fields are direct children, regardless of indentation or Maven's
/// default XML namespace. Plugin and dependency versions are unrelated.
fn child<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
    node.children().find(|child| {
        child.is_element()
            && child.tag_name().namespace() == node.tag_name().namespace()
            && child.tag_name().name() == name
    })
}

fn value<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(node, name)?.text().map(str::trim)
}

fn project_version<'a>(project: Node<'a, '_>) -> Option<&'a str> {
    value(project, "version").or_else(|| value(child(project, "parent")?, "version"))
}

pub(crate) fn own_version(pom: &str) -> Option<String> {
    let doc = Document::parse(pom).ok()?;
    project_version(doc.root_element()).map(str::to_owned)
}

/// Edit the text ranges in place so the rest of the POM, including comments
/// and formatting, survives byte for byte.
fn update_version(pom: &str, current: &str, version: &str) -> Result<String> {
    let doc = Document::parse(pom)?;
    let project = doc.root_element();
    let own = child(project, "version");
    let parent = child(project, "parent")
        .filter(|node| value(*node, "groupId") == Some("de.ralsr.lina"))
        .and_then(|node| child(node, "version"));
    ensure!(
        own.is_some() || parent.is_some(),
        "no Lina version to update"
    );
    let property = child(project, "properties").and_then(|node| child(node, "lina.version"));
    let mut ranges = Vec::new();
    for field in [own, parent, property].into_iter().flatten() {
        let text = field
            .first_child()
            .filter(|n| n.is_text() && n.next_sibling().is_none())
            .context("expected a plain version number")?;
        let raw = &pom[text.range()];
        let found = raw.trim();
        ensure!(
            found == current || found == version,
            "unexpected <{}> value `{found}`",
            field.tag_name().name()
        );
        let start = text.range().start + raw.len() - raw.trim_start().len();
        ranges.push(start..start + found.len());
    }
    ranges.sort_by_key(|range| range.start);
    let mut updated = pom.to_owned();
    for range in ranges.into_iter().rev() {
        updated.replace_range(range, version);
    }
    Ok(updated)
}

/// Checks that every artifact's POM carries `version` (or
/// `version-SNAPSHOT`), the metadata Central requires, and the same
/// `lina.version` property.
pub fn check_poms(root: &Path, version: &str) -> Result<()> {
    let snapshot = format!("{version}-SNAPSHOT");
    let mut problems = Vec::new();
    for artifact in ARTIFACTS {
        let path = pom_path(root, artifact);
        let file = format!("bindings/{}/pom.xml", artifact.dir);
        let pom = fs::read_to_string(&path).with_context(|| format!("reading {file}"))?;
        let doc = Document::parse(&pom).with_context(|| format!("parsing {file}"))?;
        let project = doc.root_element();
        if value(project, "artifactId") != Some(artifact.id) {
            problems.push(format!("{file} is not the POM of {}", artifact.id));
        }
        match project_version(project) {
            Some(found) if found == version || found == snapshot => {}
            Some(found) => problems.push(format!("{file} has version {found}, not {snapshot}")),
            None => problems.push(format!("{file} has no version")),
        }
        for element in REQUIRED {
            if child(project, element).is_none() {
                problems.push(format!(
                    "{file} lacks <{element}>, which Maven Central requires"
                ));
            }
        }
        if let Some(found) =
            child(project, "properties").and_then(|node| value(node, "lina.version"))
            && found != version
            && found != snapshot
        {
            problems.push(format!("{file} has lina.version {found}, not {snapshot}"));
        }
    }
    if !problems.is_empty() {
        bail!(
            "the Maven POMs are not ready for release:\n  {}",
            problems.join("\n  ")
        );
    }
    Ok(())
}

/// `maven-set-version VERSION`: replaces the snapshot version in every POM
/// under `bindings/`, as the release does before it builds the jars.
pub fn set_version(mut args: impl Iterator<Item = String>) -> Result<()> {
    let version = args.next().context("usage: maven-set-version VERSION")?;
    ensure!(args.next().is_none(), "usage: maven-set-version VERSION");
    semver::Version::parse(&version).context("invalid Lina version")?;
    set_project_version(repo_root(), &version)
}

fn set_project_version(root: &Path, version: &str) -> Result<()> {
    let parent =
        fs::read_to_string(root.join("bindings/pom.xml")).context("reading bindings/pom.xml")?;
    let current = own_version(&parent).context("bindings/pom.xml has no version")?;
    let mut poms = vec![root.join("bindings/pom.xml")];
    poms.extend(ARTIFACTS.iter().map(|artifact| pom_path(root, artifact)));
    poms.push(root.join("bindings/quarkus-lina/integration-tests/pom.xml"));
    poms.push(root.join("bindings/camel-quarkus-lina/integration-tests/pom.xml"));
    // Validate every file before changing any of them.
    let mut changes = Vec::new();
    for pom in poms {
        let text =
            fs::read_to_string(&pom).with_context(|| format!("reading {}", pom.display()))?;
        let updated = update_version(&text, &current, version)
            .with_context(|| format!("updating {}", pom.display()))?;
        if updated != text {
            changes.push((pom, updated));
        }
    }
    for (pom, updated) in changes {
        fs::write(&pom, updated).with_context(|| format!("writing {}", pom.display()))?;
        eprintln!("xtask> {}: {current} -> {version}", pom.display());
    }
    check_poms(root, version.trim_end_matches("-SNAPSHOT"))
}

/// `maven-bundle --version VERSION [--out DIR]`:
/// lays the built artifacts out as a Maven repository for the Central
/// Portal's bundle upload (`de/ralsr/lina/<id>/<version>/…`): each jar with its
/// sources and javadoc jars and its POM, and each parent POM. Run it after
/// `mvn install` and the source and javadoc goals. Signing and checksums
/// are left to the release workflow, which holds the key.
pub fn bundle(mut args: impl Iterator<Item = String>) -> Result<()> {
    let mut version = None;
    let mut out = target_dir().join("maven-bundle");
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--version" => version = Some(args.next().context("--version needs a value")?),
            "--out" => out = PathBuf::from(args.next().context("--out needs a directory")?),
            other => bail!("unknown maven-bundle argument `{other}`"),
        }
    }
    let version = version.context("maven-bundle needs --version")?;
    semver::Version::parse(&version).context("invalid Lina version")?;
    let root = repo_root();
    check_poms(root, version.trim_end_matches("-SNAPSHOT"))?;
    let mut staged = 0;
    for artifact in ARTIFACTS {
        let module = root.join("bindings").join(artifact.dir);
        let dir = out.join("de/ralsr/lina").join(artifact.id).join(&version);
        fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        let base = format!("{}-{version}", artifact.id);
        let pom = fs::read_to_string(module.join("pom.xml"))?;
        if own_version(&pom).as_deref() != Some(version.as_str()) {
            bail!(
                "bindings/{}/pom.xml is not at version {version}; run `cargo run -p xtask -- maven-set-version {version}` and build first",
                artifact.dir
            );
        }
        fs::write(dir.join(format!("{base}.pom")), pom)?;
        staged += 1;
        if !artifact.jar {
            continue;
        }
        let target = module.join("target");
        for suffix in ["", "-sources", "-javadoc"] {
            let name = format!("{base}{suffix}.jar");
            let file = target.join(&name);
            if !file.is_file() {
                bail!("{} was not built", file.display());
            }
            if suffix == "-javadoc" {
                check_javadoc(&file)?;
            }
            fs::copy(&file, dir.join(&name))?;
            staged += 1;
        }
    }
    eprintln!("xtask> staged {staged} files under {}", out.display());
    Ok(())
}

fn check_javadoc(path: &Path) -> Result<()> {
    let mut jar = zip::ZipArchive::new(fs::File::open(path)?)
        .with_context(|| format!("reading {}", path.display()))?;
    // In named Java modules the package hierarchy starts below the module name.
    let mut has_package = false;
    for name in jar.file_names() {
        let name = name?;
        has_package |= name.contains("de/ralsr/lina/") && name.ends_with("/package-summary.html");
    }
    ensure!(
        has_package && jar.by_name("index.html")?.size() > 0,
        "{} is missing the Javadoc index or Lina package documentation",
        path.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn javadoc_requires_an_index_and_a_documented_lina_package() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let jar = dir.path().join("lina-javadoc.jar");
        let index = "index.html";
        let package = "de/ralsr/lina/package-summary.html";
        let module = "de.ralsr.lina.wasm/de/ralsr/lina/wasm/package-summary.html";
        for (files, valid) in [
            (vec!["README.md"], false),
            (vec![index], false),
            (vec![package], false),
            (vec![index, package], true),
            (vec![index, module], true),
        ] {
            let mut out = zip::ZipWriter::new(fs::File::create(&jar).unwrap());
            for file in files {
                out.start_file(file, zip::write::SimpleFileOptions::default())
                    .unwrap();
                out.write_all(b"documentation").unwrap();
            }
            out.finish().unwrap();
            assert_eq!(check_javadoc(&jar).is_ok(), valid);
        }
    }

    #[test]
    fn reads_own_and_inherited_versions() {
        let own = "<project>\n  <parent>\n    <version>1</version>\n  </parent>\n  <version>2</version>\n</project>";
        assert_eq!(own_version(own).as_deref(), Some("2"));
        let inherited =
            "<project>\n  <parent>\n    <version>1-SNAPSHOT</version>\n  </parent>\n</project>";
        assert_eq!(own_version(inherited).as_deref(), Some("1-SNAPSHOT"));
        let dependency = "<project><dependencies><dependency><version>9</version></dependency></dependencies><version>3</version></project>";
        assert_eq!(own_version(dependency).as_deref(), Some("3"));
    }

    #[test]
    fn versions_only_the_project_its_lina_parent_and_lina_property() {
        let pom = r#"<project xmlns="http://maven.apache.org/POM/4.0.0">
  <!-- Release 1.2.3 -->
  <parent><groupId>de.ralsr.lina</groupId><version>1.2.3</version></parent>
  <version> 1.2.3 </version>
  <properties><lina.version>1.2.3</lina.version><other.version>1.2.3</other.version></properties>
  <dependencies><dependency><version>1.2.3</version></dependency></dependencies>
</project>"#;
        let next = update_version(pom, "1.2.3", "2.0.0-rc1").unwrap();
        assert_eq!(next.matches("2.0.0-rc1").count(), 3);
        assert!(next.contains("<!-- Release 1.2.3 -->"));
        assert!(next.contains("<version> 2.0.0-rc1 </version>"));
        assert!(next.contains("<other.version>1.2.3</other.version>"));
        assert!(next.contains("<dependency><version>1.2.3</version>"));
        assert_eq!(
            update_version(&next, "2.0.0-rc1", "2.0.0-rc1").unwrap(),
            next
        );
        let external = pom.replace("de.ralsr.lina", "org.example");
        assert!(
            update_version(&external, "1.2.3", "2.0.0")
                .unwrap()
                .contains("<version>1.2.3</version></parent>")
        );
        assert!(update_version(pom, "1.0.0", "2.0.0").is_err());
    }

    #[test]
    fn release_versions_round_trip_every_module_on_disk() {
        let scratch = tempfile::tempdir().unwrap();
        let mut files = vec![
            PathBuf::from("bindings/pom.xml"),
            PathBuf::from("bindings/quarkus-lina/integration-tests/pom.xml"),
            PathBuf::from("bindings/camel-quarkus-lina/integration-tests/pom.xml"),
        ];
        files.extend(
            ARTIFACTS
                .iter()
                .map(|artifact| pom_path(Path::new(""), artifact)),
        );
        for file in &files {
            let path = scratch.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::copy(repo_root().join(file), path).unwrap();
        }
        let current = crate::java::bindings_version(&scratch.path().join(&files[0])).unwrap();
        for next in ["3.4.5-rc1", "3.4.5-rc1", &current] {
            set_project_version(scratch.path(), next).unwrap();
            for file in &files {
                assert_eq!(
                    crate::java::bindings_version(&scratch.path().join(file)).unwrap(),
                    next
                );
            }
        }
        for file in &files {
            assert_eq!(
                fs::read(repo_root().join(file)).unwrap(),
                fs::read(scratch.path().join(file)).unwrap()
            );
        }
    }

    #[test]
    fn every_pom_is_ready_for_central() {
        let root = repo_root();
        let version = crate::dist::workspace_version(root).unwrap();
        check_poms(root, &version).unwrap();
    }
}
