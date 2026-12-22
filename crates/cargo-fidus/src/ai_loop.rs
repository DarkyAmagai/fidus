//! Write, verify, fix, and repeat until it passes or there is a clear reason to stop.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::json;

use crate::contract::{Contract, Piece};
use crate::process;
use crate::project::{Project, Selection};
use crate::proposal::{Answer, Proposal};
use crate::verus::{Verdict, Verus};

const GUIDE: &str = include_str!("../guide.md");
/// This many identical failures in a row means it is no longer making progress.
const STUCK: u32 = 3;

pub struct Options<'a> {
    /// How it appears in the log: the piece and its variant.
    pub name: &'a str,
    pub ai: &'a str,
    pub note: Option<&'a str>,
    pub max_attempts: u32,
    pub ai_timeout: Duration,
    pub log: &'a Path,
}

#[derive(Debug, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    Proved { attempts: u32, proposal: Proposal },
    GaveUp { attempts: u32, reason: String },
}

struct Previous {
    proposal: String,
    response: String,
}

pub fn run(
    project: &Project,
    verus: &Verus,
    piece: &Piece,
    sel: &Selection,
    options: &Options,
) -> Result<Outcome> {
    let contract = &project.contract;
    let mut log = open(options.log)?;
    let mut previous: Option<Previous> = None;
    let mut repeats = 0;

    for attempt in 1..=options.max_attempts {
        let gave_up = |reason: String| Outcome::GaveUp {
            attempts: attempt,
            reason,
        };
        let prompt = write_prompt(contract, piece, sel, options.note, previous.as_ref());
        let mut command = Command::new("sh");
        command
            .args(["-c", options.ai])
            .env("FIDUS_ATTEMPT", attempt.to_string());
        let Some(output) = process::run(command, &prompt, options.ai_timeout)? else {
            return Ok(gave_up("the AI did not answer in time".into()));
        };
        if output.code != Some(0) {
            return Ok(gave_up(format!(
                "the AI command failed: {}",
                output.stderr.trim()
            )));
        }

        let start = Instant::now();
        let (text, response, proved) = match Proposal::read(&output.stdout) {
            Err(e) => (
                output.stdout,
                json!({"verdict": "malformed", "errors": [e.to_string()]}),
                None,
            ),
            Ok(Answer::GiveUp(reason)) => {
                record(
                    &mut log,
                    contract,
                    options.name,
                    attempt,
                    "",
                    &json!({"verdict": "gave_up", "reason": reason}),
                    0,
                )?;
                return Ok(gave_up(format!("the AI gave up: {reason}")));
            }
            Ok(Answer::Proposal(p)) => {
                let verdict = project.evaluate(verus, piece, &p, sel)?;
                let proved = matches!(verdict, Verdict::Proved { .. });
                (
                    p.render(),
                    serde_json::to_value(verdict)?,
                    proved.then_some(p),
                )
            }
        };
        let ms = start.elapsed().as_millis();
        record(
            &mut log,
            contract,
            options.name,
            attempt,
            &text,
            &response,
            ms,
        )?;
        eprintln!(
            "attempt {attempt}: {} ({ms} ms)",
            response["verdict"].as_str().unwrap_or("?")
        );
        if let Some(p) = proved {
            return Ok(Outcome::Proved {
                attempts: attempt,
                proposal: p,
            });
        }

        let response = serde_json::to_string_pretty(&response)?;
        if let Some(a) = &previous {
            if a.proposal == text {
                return Ok(gave_up(
                    "the AI sent exactly the same proposal again".into(),
                ));
            }
            repeats = if a.response == response {
                repeats + 1
            } else {
                0
            };
            if repeats + 1 >= STUCK {
                return Ok(gave_up(format!(
                    "{STUCK} attempts in a row with the same errors:\n{response}"
                )));
            }
        }
        previous = Some(Previous {
            proposal: text,
            response,
        });
    }
    let last = previous.map(|a| a.response).unwrap_or_default();
    Ok(Outcome::GaveUp {
        attempts: options.max_attempts,
        reason: format!("out of attempts; the last failure was:\n{last}"),
    })
}

/// What the AI receives: the guide, the contract and, after a first attempt, what failed.
pub fn prompt(contract: &Contract, piece: &Piece, sel: &Selection, note: Option<&str>) -> String {
    write_prompt(contract, piece, sel, note, None)
}

fn write_prompt(
    contract: &Contract,
    piece: &Piece,
    sel: &Selection,
    note: Option<&str>,
    previous: Option<&Previous>,
) -> String {
    let mut text = GUIDE.to_string();
    text += "\n## Contract (you cannot change it)\n\n```rust\n";
    text += &contract.preamble;
    for other in contract.pieces.iter().take_while(|p| p.name != piece.name) {
        if sel.contains_key(other.name.as_str()) {
            text += "\n// Already proved, you may call it:\n";
            text += &contract.statement(other);
        }
    }
    text += &format!("```\n\n## Your piece: `{}`\n\n```rust\n", piece.name);
    text += &contract.statement(piece);
    text += "```\n";
    if let Some(note) = note {
        text += &format!("\n## Also\n\n{note}\n");
    }
    if let Some(a) = previous {
        text += "\n## Your previous attempt\n\n```\n";
        text += &a.proposal;
        text += "```\n\n## Why it did not pass\n\n```json\n";
        text += &a.response;
        text += "\n```\n";
    }
    text
}

fn open(path: &Path) -> Result<File> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("could not open the log {}", path.display()))
}

fn record(
    log: &mut File,
    contract: &Contract,
    name: &str,
    attempt: u32,
    proposal: &str,
    response: &serde_json::Value,
    ms: u128,
) -> Result<()> {
    let line = json!({
        "contract": contract.fingerprint,
        "piece": name,
        "attempt": attempt,
        "verify_ms": u64::try_from(ms)?,
        "proposal": proposal,
        "response": response,
    });
    writeln!(log, "{line}")?;
    Ok(())
}
