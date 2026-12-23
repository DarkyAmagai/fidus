//! `fidus.toml`: which contracts exist, where the output goes and which Verus proves it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

use crate::contract::{Contract, Piece, valid_name};
use crate::project::Project;

const DEFAULT_EDITION: &str = "2024";
const EDITIONS: &[&str] = &["2021", "2024"];

fn default_edition() -> String {
    DEFAULT_EDITION.to_string()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceFile {
    verus: String,
    #[serde(default = "default_edition")]
    edition: String,
    contract: Vec<Section>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Section {
    path: PathBuf,
    output: PathBuf,
    /// Which variant of each piece gets compiled. The others have to be proved too.
    #[serde(default)]
    variants: BTreeMap<String, String>,
}

pub struct Config {
    /// The only Verus version accepted: it is part of what you trust.
    pub verus: String,
    /// Rust edition passed to Verus (`"2021"` or `"2024"`).
    pub edition: String,
    /// The folder of `fidus.toml`; the paths inside it are relative to this.
    pub root: PathBuf,
    pub projects: Vec<Project>,
}

/// `[contract::]piece[.variant]`
pub struct Target<'a> {
    pub project: &'a Project,
    pub piece: &'a Piece,
    pub variant: String,
}

impl Config {
    pub fn read(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("could not read {}", path.display()))?;
        let file: SourceFile =
            toml::from_str(&text).with_context(|| format!("in {}", path.display()))?;
        ensure!(
            EDITIONS.contains(&file.edition.as_str()),
            "`{}` is not a supported Rust edition; use `2021` or `2024`",
            file.edition
        );
        let root = match path.parent() {
            Some(p) if p != Path::new("") => p.to_path_buf(),
            _ => PathBuf::from("."),
        };
        let mut projects: Vec<Project> = Vec::new();
        for section in file.contract {
            let contract = Contract::read(&root.join(&section.path))?;
            for (piece, variant) in &section.variants {
                contract.piece(piece)?;
                ensure!(
                    valid_name(variant),
                    "`{variant}` is not a valid variant name"
                );
            }
            ensure!(
                projects.iter().all(|p| p.name() != contract.name()),
                "two contracts are named `{}`",
                contract.name()
            );
            projects.push(Project {
                contract,
                output: root.join(section.output),
                variants: section.variants,
            });
        }
        ensure!(!projects.is_empty(), "fidus.toml has no contracts");
        Ok(Self {
            verus: file.verus,
            edition: file.edition,
            root,
            projects,
        })
    }

    pub fn target(&self, text: &str) -> Result<Target<'_>> {
        let (contract, rest) = match text.split_once("::") {
            Some((c, r)) => (Some(c), r),
            None => (None, text),
        };
        let (piece, variant) = rest.split_once('.').unwrap_or((rest, ""));
        ensure!(
            variant.is_empty() || valid_name(variant),
            "`{variant}` is not a valid variant name"
        );
        let found: Vec<Target> = self
            .projects
            .iter()
            .filter(|p| contract.is_none_or(|c| c == p.name()))
            .filter_map(|project| {
                let piece = project.contract.piece(piece).ok()?;
                Some(Target {
                    project,
                    piece,
                    variant: variant.to_string(),
                })
            })
            .collect();
        match <[Target; 1]>::try_from(found) {
            Ok([target]) => Ok(target),
            Err(v) if v.is_empty() => {
                let known: Vec<String> = self
                    .projects
                    .iter()
                    .flat_map(|p| {
                        p.contract
                            .pieces
                            .iter()
                            .map(|z| format!("{}::{}", p.name(), z.name))
                    })
                    .collect();
                bail!(
                    "there is no piece `{text}`; there are: {}",
                    known.join(", ")
                )
            }
            Err(_) => {
                bail!("`{piece}` is in more than one contract; write `contract::{piece}`")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONTRACT: &str = "use vstd::prelude::*;\nverus! {\n//@piece seven\npub fn seven() -> (r: u64)\n    ensures r == 7,\n{\n    //@body\n}\n//@end\n}\n";

    fn write_project(edition_line: &str) -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("seven.rs"), CONTRACT).unwrap();
        let config = folder.path().join("fidus.toml");
        std::fs::write(
            &config,
            format!(
                "verus = \"0.0.0\"\n{edition_line}[[contract]]\npath = \"seven.rs\"\noutput = \"final.rs\"\n"
            ),
        )
        .unwrap();
        (folder, config)
    }

    #[test]
    fn edition_defaults_to_2024_and_accepts_2021_or_2024() {
        let (_dir, path) = write_project("");
        assert_eq!(Config::read(&path).unwrap().edition, "2024");

        let (_dir, path) = write_project("edition = \"2021\"\n");
        assert_eq!(Config::read(&path).unwrap().edition, "2021");

        let (_dir, path) = write_project("edition = \"2024\"\n");
        assert_eq!(Config::read(&path).unwrap().edition, "2024");
    }

    #[test]
    fn invalid_edition_is_rejected() {
        for bad in ["2015", "2018", "2027", ""] {
            let (_dir, path) = write_project(&format!("edition = \"{bad}\"\n"));
            let error = Config::read(&path).err().unwrap().to_string();
            assert!(
                error.contains("not a supported Rust edition")
                    && error.contains("2021")
                    && error.contains("2024"),
                "{bad}: {error}"
            );
        }
    }
}
