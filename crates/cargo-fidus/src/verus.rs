//! Runs Verus on the assembled file and turns its answer into something an AI can use.

use std::ffi::OsStr;
use std::fs::File;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::contract::Assembled;
use crate::process::{self, Output};
use crate::proposal::Cheat;

#[derive(Debug, Serialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum Verdict {
    /// Verus proved everything, with no assumptions.
    Proved { functions: u64 },
    /// The code is wrong, does not compile, or its proof is incomplete.
    Rejected {
        /// `true` if it is valid Rust and what fails is the proof.
        compiles: bool,
        errors: Vec<Failure>,
    },
    /// The proposal uses something that could bypass the proof. Verus was not run.
    Cheat { errors: Vec<Cheat> },
    /// Verus did not finish in time.
    TimedOut { seconds: u64 },
}

impl Verdict {
    /// Verus ran out of time or of effort: it says nothing about the code, for or against.
    pub fn undecided(&self) -> bool {
        match self {
            Self::TimedOut { .. } => true,
            Self::Rejected {
                compiles: true,
                errors,
            } => !errors.is_empty() && errors.iter().all(Failure::ran_out),
            _ => false,
        }
    }
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Failure {
    pub message: String,
    pub locations: Vec<Location>,
    /// The condition that failed, split up: ✔ what holds, ✘ what does not.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl Failure {
    /// Not an answer: the prover stopped before deciding.
    pub fn ran_out(&self) -> bool {
        ran_out(&self.message)
    }

    /// Whether it points at some line of the body.
    pub fn in_body(&self) -> bool {
        self.locations.iter().any(|l| l.at.starts_with("body:"))
    }
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Location {
    /// "body:3", "helpers:1" or "contract", which the AI cannot change.
    pub at: String,
    pub code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Deserialize)]
struct Diagnostic {
    message: String,
    level: String,
    #[serde(default)]
    spans: Vec<Span>,
    #[serde(default)]
    children: Vec<Diagnostic>,
}

impl Diagnostic {
    /// Advice such as "consider importing this function" is of no use without what to write.
    fn into_note(self) -> Option<String> {
        let write: Vec<&str> = self
            .spans
            .iter()
            .filter_map(|s| s.suggested_replacement.as_deref())
            .map(str::trim)
            .filter(|r| !r.is_empty())
            .collect();
        // The proof lives in a crate that is not the one where the result gets compiled.
        if self.message.is_empty()
            || is_noise(&self.message)
            || write.iter().any(|r| r.starts_with("use crate::"))
        {
            return None;
        }
        if write.is_empty() {
            return Some(self.message);
        }
        // The filter does not take a `use` directly in the body.
        let place = if write.iter().any(|r| r.starts_with("use ")) {
            ", inside `proof { }` or in the helpers"
        } else {
            ""
        };
        Some(format!("{}: `{}`{place}", self.message, write.join("`, `")))
    }
}

#[derive(Deserialize)]
struct Span {
    file_name: String,
    line_start: usize,
    column_start: usize,
    line_end: usize,
    column_end: usize,
    label: Option<String>,
    suggested_replacement: Option<String>,
    #[serde(default)]
    text: Vec<Line>,
}

impl Span {
    fn contains(&self, other: &Span) -> bool {
        self.file_name == other.file_name
            && (self.line_start, self.column_start) <= (other.line_start, other.column_start)
            && (self.line_end, self.column_end) >= (other.line_end, other.column_end)
    }
}

#[derive(Deserialize)]
struct Line {
    text: String,
}

/// Rustc notes that add noise without telling the AI what to change.
fn is_noise(message: &str) -> bool {
    message.contains("method defined here")
        || message.contains("you might be missing a crate named")
        || message.contains("shadowing the methods of the same name")
        || (message.contains("additionally, there are ")
            && message.contains("other available methods"))
}

/// Z3 stops after a fixed amount of effort, which has nothing to do with the time limit.
fn ran_out(message: &str) -> bool {
    message.contains("resource limit (rlimit) exceeded")
}

/// What Verus suggests, `--profile`, is of no use to whoever writes the proposal.
const RAN_OUT_ADVICE: &str = "the prover gave up before deciding; this does not mean it is false. \
    Split the proof into smaller `pub proof fn` helpers and `assert` the steps in between. Only if \
    that is not enough, raise the limit, which is 10: `#[verifier::rlimit(20)]` on a helper, or \
    `#![verifier::rlimit(20)]` as the first line of the body";

/// The Verus in use and how long to wait for it.
pub struct Verus {
    program: PathBuf,
    pub version: String,
    edition: String,
    timeout: Duration,
}

const FLAGS: &[&str] = &[
    "--crate-type=lib",
    "--no-cheating",
    "--expand-errors",
    "--output-json",
    "--error-format=json",
];

impl Verus {
    pub fn new(edition: &str, timeout: Duration) -> Result<Self> {
        let wanted = std::env::var_os("VERUS").unwrap_or_else(|| "verus".into());
        let program = locate(&wanted).with_context(|| {
            format!(
                "could not find `{}`; put it in PATH or set VERUS to its path",
                wanted.display()
            )
        })?;
        let output = Command::new(&program)
            .arg("--version")
            .output()
            .with_context(|| format!("could not run `{}`", program.display()))?;
        let version = String::from_utf8_lossy(&output.stdout)
            .lines()
            .find_map(|l| l.trim().strip_prefix("Version: ").map(str::to_string))
            .with_context(|| {
                format!(
                    "`verus --version` did not print its version:\n{}",
                    String::from_utf8_lossy(&output.stderr)
                )
            })?;
        Ok(Self {
            program,
            version,
            edition: edition.to_string(),
            timeout,
        })
    }

    fn flags(&self) -> Vec<String> {
        FLAGS
            .iter()
            .map(|&f| f.to_string())
            .chain(std::iter::once(format!("--edition={}", self.edition)))
            .collect()
    }

    pub fn require(&self, version: &str) -> Result<()> {
        ensure!(
            self.version == version,
            "fidus.toml asks for Verus {version} and this is {}",
            self.version
        );
        Ok(())
    }

    /// Where this Verus keeps what it knows about vstd.
    pub fn vstd(&self) -> PathBuf {
        self.program.with_file_name("vstd.vir")
    }

    /// Covers everything that decides a verdict besides the file: Verus with Z3 and vstd, byte by
    /// byte, the flags and this very program.
    pub fn fingerprint(&self) -> Result<String> {
        let mut hash = Sha256::new();
        hash.update(self.flags().join("\0"));
        hash.update([0]);
        let folder = self.program.parent().context("verus has no folder")?;
        let mut files: Vec<PathBuf> = std::fs::read_dir(folder)?
            .map(|a| a.map(|a| a.path()))
            .collect::<std::io::Result<_>>()?;
        files.retain(|a| a.is_file());
        files.push(std::env::current_exe()?);
        files.sort();
        for file in files {
            hash.update(file.as_os_str().as_encoded_bytes());
            hash.update([0]);
            let mut part = Sha256::new();
            std::io::copy(&mut File::open(&file)?, &mut part)?;
            hash.update(part.finalize());
        }
        Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
    }

    /// Verifies the whole file.
    pub fn verify(&self, assembled: &Assembled) -> Result<Verdict> {
        let folder = tempfile::tempdir()?;
        std::fs::write(folder.path().join("contract.rs"), &assembled.text)?;
        // `untrusted` at the root keeps anything inside from declaring itself trusted.
        std::fs::write(
            folder.path().join("root.rs"),
            "#![cfg_attr(verus_keep_ghost, verus::untrusted)]\nmod contract;\n",
        )?;
        let mut command = Command::new(&self.program);
        command
            .args(self.flags())
            .arg("root.rs")
            .current_dir(folder.path());
        let Some(Output {
            code,
            stdout,
            stderr,
            incomplete,
        }) = process::run(command, "", self.timeout)?
        else {
            return Ok(Verdict::TimedOut {
                seconds: self.timeout.as_secs(),
            });
        };
        ensure!(
            !incomplete,
            "Verus output was incomplete (its pipes stayed open after it exited)"
        );

        let errors = read_failures(&stderr, assembled);
        let report: serde_json::Value = serde_json::from_str(&stdout).unwrap_or_default();
        let summary = &report["verification-results"];
        let clean = code == Some(0)
            && summary["success"] == true
            && summary["errors"] == 0
            && summary["encountered-error"] == false
            && summary["is-verifying-entire-crate"] == true;
        if !clean {
            ensure!(
                !errors.is_empty(),
                "Verus failed without saying why:\n{stderr}\n{stdout}"
            );
            // If it counted proof errors, the code compiled and what fails is the proof.
            let compiles = summary["errors"].as_u64().is_some_and(|n| n > 0);
            return Ok(Verdict::Rejected { compiles, errors });
        }
        ensure!(
            errors.is_empty(),
            "Verus reported success but also printed errors:\n{stderr}"
        );
        for piece in &assembled.pieces {
            ensure!(
                report["func-details"]
                    .get(format!("root::contract::{piece}"))
                    .is_some(),
                "Verus did not check `{piece}`"
            );
        }
        let functions = summary["verified"]
            .as_u64()
            .context("Verus did not say how many it verified")?;
        Ok(Verdict::Proved { functions })
    }
}

fn locate(wanted: &OsStr) -> Option<PathBuf> {
    let candidates: Vec<PathBuf> = if Path::new(wanted).components().count() > 1 {
        vec![wanted.into()]
    } else {
        std::env::split_paths(&std::env::var_os("PATH")?)
            .map(|c| c.join(wanted))
            .collect()
    };
    // Links are resolved so the fingerprint covers the folder where Verus really lives.
    candidates
        .into_iter()
        .filter(|c| c.is_file())
        .find_map(|c| c.canonicalize().ok())
}

fn read_failures(stderr: &str, assembled: &Assembled) -> Vec<Failure> {
    let mut failures: Vec<Failure> = Vec::new();
    // The errors since the last expansion, with their place in `failures`.
    let mut recent: Vec<(usize, Vec<Span>)> = Vec::new();
    for d in stderr
        .lines()
        .filter_map(|l| serde_json::from_str::<Diagnostic>(l).ok())
    {
        if d.level == "note" && d.message.starts_with("diagnostics via expansion") {
            // Verus splits up one condition per function and prints it after all of its errors,
            // without saying which one it explains. The code it points at does.
            let mut parts: Vec<String> = d.message.lines().skip(1).map(str::to_string).collect();
            parts.retain(|l| !l.trim().is_empty());
            if !parts.iter().any(|l| l.contains('✔') || l.contains('✘')) {
                recent.clear();
                continue;
            }
            let explains = |spans: &[Span]| {
                !d.spans.is_empty()
                    && d.spans
                        .iter()
                        .all(|part| spans.iter().any(|s| s.contains(part)))
            };
            let mut candidates = recent.iter().filter(|(_, spans)| explains(spans));
            let explained = match (recent.as_slice(), candidates.next(), candidates.next()) {
                ([(only, _)], _, _) | (_, Some((only, _)), None) => Some(*only),
                _ => None,
            };
            if let Some(i) = explained {
                failures[i].parts = parts;
            } else if !d.spans.is_empty() {
                // On its own it is still useful; under the wrong error it would mislead.
                failures.push(Failure {
                    message: "one of the conditions that failed above, split up".to_string(),
                    locations: d.spans.iter().map(|s| locate_span(s, assembled)).collect(),
                    parts,
                    notes: Vec::new(),
                });
            }
            recent.clear();
        } else if d.level == "error" && !d.message.starts_with("aborting due to") {
            let mut notes: Vec<String> = d
                .children
                .into_iter()
                .filter_map(Diagnostic::into_note)
                .collect();
            if ran_out(&d.message) {
                notes.push(RAN_OUT_ADVICE.to_string());
            }
            let index = failures.len();
            failures.push(Failure {
                message: d.message,
                locations: d.spans.iter().map(|t| locate_span(t, assembled)).collect(),
                parts: Vec::new(),
                notes,
            });
            recent.push((index, d.spans));
        }
    }
    failures
}

fn locate_span(span: &Span, assembled: &Assembled) -> Location {
    let inside = |range: &Range<usize>| range.contains(&span.line_start);
    let line = |range: &Range<usize>| span.line_start - range.start + 1;
    let at = if Path::new(&span.file_name) != Path::new("contract.rs") {
        "library".to_string()
    } else if inside(&assembled.body) {
        format!("body:{}", line(&assembled.body))
    } else if inside(&assembled.helpers) {
        format!("helpers:{}", line(&assembled.helpers))
    } else {
        "contract".to_string()
    };
    let code: Vec<&str> = span.text.iter().take(6).map(|l| l.text.trim()).collect();
    Location {
        at,
        code: code.join("\n"),
        note: span.label.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Verus prints, cut down to what is read: (level, message, [line, from, to]).
    fn failures(diagnostics: &[(&str, &str, &[[usize; 3]])]) -> Vec<(String, String)> {
        let stderr: Vec<String> = diagnostics
            .iter()
            .map(|(level, message, spans)| {
                let spans: Vec<_> = spans
                    .iter()
                    .map(|[line, from, to]| {
                        serde_json::json!({
                            "file_name": "contract.rs", "label": null,
                            "line_start": line, "column_start": from,
                            "line_end": line, "column_end": to,
                        })
                    })
                    .collect();
                serde_json::json!({"level": level, "message": message, "spans": spans}).to_string()
            })
            .collect();
        let assembled = Assembled {
            text: String::new(),
            body: 0..0,
            helpers: 0..0,
            pieces: Vec::new(),
        };
        read_failures(&stderr.join("\n"), &assembled)
            .into_iter()
            .map(|f| (f.message, f.parts.join("|")))
            .collect()
    }

    fn pairs(expected: &[(&str, &str)]) -> Vec<(String, String)> {
        let owned = |(a, b): &(&str, &str)| (a.to_string(), b.to_string());
        expected.iter().map(owned).collect()
    }

    #[test]
    fn the_split_condition_goes_with_the_error_it_explains() {
        let split = "diagnostics via expansion\n\nr is None ==>\n    big ✘\n";
        assert_eq!(
            failures(&[
                ("error", "first exit", &[[32, 1, 10], [15, 9, 40]]),
                ("error", "second exit", &[[28, 17, 28], [16, 9, 42]]),
                ("error", "invariant", &[[23, 9, 39]]),
                ("note", split, &[[16, 9, 42]]),
                ("error", "another function", &[[40, 1, 5]]),
            ]),
            pairs(&[
                ("first exit", ""),
                ("second exit", "r is None ==>|    big ✘"),
                ("invariant", ""),
                ("another function", ""),
            ])
        );
        // It points inside a definition, but there is only one error it can be about.
        assert_eq!(
            failures(&[
                ("error", "alone", &[[12, 1, 9]]),
                ("note", split, &[[3, 1, 5]])
            ]),
            pairs(&[("alone", "r is None ==>|    big ✘")])
        );
    }

    #[test]
    fn a_split_condition_that_could_be_of_two_errors_goes_under_neither() {
        let split = "diagnostics via expansion\n\nr > 3 ✔\nr < 9 ✘\n";
        assert_eq!(
            failures(&[
                ("error", "one exit", &[[7, 16, 25], [4, 13, 27]]),
                ("error", "other exit", &[[6, 12, 20], [4, 13, 27]]),
                ("note", split, &[[4, 22, 27]]),
            ]),
            pairs(&[
                ("one exit", ""),
                ("other exit", ""),
                (
                    "one of the conditions that failed above, split up",
                    "r > 3 ✔|r < 9 ✘"
                ),
            ])
        );
    }

    #[test]
    fn fingerprint_changes_with_edition() {
        let folder = tempfile::tempdir().unwrap();
        let program = folder.path().join("verus");
        std::fs::write(&program, b"stub").unwrap();
        let make = |edition: &str| Verus {
            program: program.clone(),
            version: "0.0.0".to_string(),
            edition: edition.to_string(),
            timeout: Duration::from_secs(1),
        };
        let fp_2021 = make("2021").fingerprint().unwrap();
        let fp_2024 = make("2024").fingerprint().unwrap();
        assert_ne!(fp_2021, fp_2024);
        assert_eq!(fp_2024, make("2024").fingerprint().unwrap());
    }

    #[test]
    fn atomic_parts_without_check_or_cross_are_dropped() {
        let atomic = "diagnostics via expansion\n\nr == 7 \n";
        assert_eq!(
            failures(&[
                ("error", "postcondition not satisfied", &[[10, 1, 5]]),
                ("note", atomic, &[[10, 1, 5]]),
            ]),
            pairs(&[("postcondition not satisfied", "")])
        );
        // Ambiguous case also drops noise rather than adding an extra failure.
        assert_eq!(
            failures(&[
                ("error", "one exit", &[[7, 16, 25], [4, 13, 27]]),
                ("error", "other exit", &[[6, 12, 20], [4, 13, 27]]),
                ("note", atomic, &[[4, 22, 27]]),
            ]),
            pairs(&[("one exit", ""), ("other exit", "")])
        );
    }

    #[test]
    fn noisy_rustc_notes_are_filtered_out() {
        let diag = |message: &str| Diagnostic {
            message: message.into(),
            level: "note".into(),
            spans: Vec::new(),
            children: Vec::new(),
        };
        for noise in [
            "method defined here",
            "you might be missing a crate named `foo`",
            "the `spec_index` call is resolved to the method in `Seq`, shadowing the methods of the same name on `Slice`",
            "additionally, there are 3 other available methods that aren't in scope",
        ] {
            assert_eq!(diag(noise).into_note(), None, "{noise}");
        }
        assert_eq!(
            diag("useful note").into_note().as_deref(),
            Some("useful note")
        );
    }
}
