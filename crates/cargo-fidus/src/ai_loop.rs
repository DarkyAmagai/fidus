//! Write, verify, fix, and repeat until it passes or there is a clear reason to stop.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::{Value, json};

use crate::contract::{Contract, Piece};
use crate::process;
use crate::project::{Project, Selection};
use crate::proposal::{Answer, Proposal};
use crate::prune::Shown;
use crate::verus::{Verdict, Verus};

const GUIDE: &str = include_str!("../guide.md");
/// This many identical failures in a row means it is no longer making progress.
const STUCK: usize = 3;
/// How many attempts before the previous one the AI gets a summary of.
const EARLIER: usize = 5;
/// How many lines a summary has at most for each thing it lists, and how long they can be.
const SHOWN: usize = 6;
const WIDTH: usize = 100;

/// Only from the second attempt on: before that there is nothing to edit.
const EDITS: &str = "
## How to answer this time

Do not send again what is already right. Send only the changes to your previous attempt, as many
pairs as you need:

```
=== replace
(text copied exactly from your previous attempt; it must appear there only once)
=== with
(what goes in its place; leave it empty to delete the text)
```

Everything else stays as it was. To add something, replace a line with itself plus the new lines.
You can also send `=== helpers` or `=== body` whole, and it takes the place of the previous one.
";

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

struct Attempt {
    /// What was checked. If the answer could not be read, the answer.
    text: String,
    /// What the next edits apply to.
    proposal: Option<Proposal>,
    response: Value,
}

impl Attempt {
    /// What failed, without raw line numbers: moving the code down is not progress, but advancing
    /// to another occurrence of the same line is.
    fn failure(&self) -> Value {
        let mut response = self.response.clone();
        for error in list_in(&mut response, "errors") {
            normalize_place(error, self.proposal.as_ref());
            for location in list_in(error, "locations") {
                normalize_place(location, self.proposal.as_ref());
            }
        }
        response
    }

    /// One line per error, with the code instead of its line number: the AI no longer sees that text.
    fn summary(&self) -> String {
        let Some(errors) = self.response["errors"].as_array() else {
            return format!("- {}\n", self.response);
        };
        let lines = errors.iter().map(|error| {
            let message = error["message"].as_str().or(error.as_str()).unwrap_or("?");
            let codes = error["locations"].as_array().into_iter().flatten();
            let codes = codes.filter_map(|l| l["code"].as_str());
            let mut line = format!("- {}", one_line(message));
            for code in codes.filter(|c| !c.is_empty()) {
                line += &format!(" `{}`", one_line(code));
            }
            line
        });
        shorten(lines)
    }

    /// The lines that are not in both.
    fn changes(&self, before: &Self) -> String {
        let only_in = |sign: &str, a: &Self, b: &Self| {
            let mut other: Vec<&str> = b.text.lines().map(str::trim).collect();
            let lines = a.text.lines().map(str::trim).filter(|line| {
                let common = other.iter().position(|o| o == line);
                common.map(|i| other.swap_remove(i)).is_none() && !line.is_empty()
            });
            shorten(lines.map(|line| format!("{sign} {}", one_line(line))))
        };
        only_in("-", before, self) + &only_in("+", self, before)
    }
}

/// At most `SHOWN` lines.
fn shorten(lines: impl Iterator<Item = String>) -> String {
    let lines: Vec<String> = lines.collect();
    let mut text: String = lines.iter().take(SHOWN).map(|l| format!("{l}\n")).collect();
    if lines.len() > SHOWN {
        text += &format!("(and {} more)\n", lines.len() - SHOWN);
    }
    text
}

fn one_line(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(WIDTH) {
        Some((end, _)) => format!("{}...", &line[..end]),
        None => line,
    }
}

fn list_in<'a>(value: &'a mut Value, key: &str) -> impl Iterator<Item = &'a mut Value> {
    let list = value.get_mut(key).and_then(Value::as_array_mut);
    list.into_iter().flatten()
}

/// `body:3` -> `body#before/after`, counting identical lines in that part of the proposal.
/// Shifting the code leaves both counts unchanged; fixing one occurrence or moving the failure to
/// another changes them.
fn normalize_place(place: &mut Value, proposal: Option<&Proposal>) {
    let Some(at) = place.get_mut("at") else {
        return;
    };
    let Some((part, line)) = at.as_str().and_then(|a| a.split_once(':')) else {
        return;
    };
    let source = proposal.and_then(|p| match part {
        "body" => Some(p.body.as_str()),
        "helpers" => Some(p.helpers.as_str()),
        _ => None,
    });
    if let Some(source) = source
        && let Some(index) = line.parse::<usize>().ok().and_then(|n| n.checked_sub(1))
    {
        let lines: Vec<&str> = source.lines().map(str::trim).collect();
        if let Some(&target) = lines.get(index)
            && !target.is_empty()
        {
            let before = lines[..index].iter().filter(|&&l| l == target).count();
            let after = lines[index + 1..].iter().filter(|&&l| l == target).count();
            *at = format!("{part}#{before}/{after}").into();
            return;
        }
    }
    *at = part.into();
}

/// First summarized attempt and the full previous attempt shown in the prompt.
fn shown_window(history: &[Attempt]) -> (usize, usize) {
    let editable = history.iter().rposition(|a| a.proposal.is_some());
    let previous = editable.unwrap_or(history.len().saturating_sub(1));
    let first = previous.saturating_sub(EARLIER);
    (first, previous)
}

/// Whether `history[index]` was shown to the AI in the prompt for the next attempt.
fn is_shown(history: &[Attempt], index: usize) -> bool {
    if history.is_empty() {
        return false;
    }
    let (first, previous) = shown_window(history);
    (first..=previous).contains(&index) || index == history.len() - 1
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
    let mut history: Vec<Attempt> = Vec::new();
    let task = prompt(contract, piece, sel, options.note, false);

    for attempt in 1..=options.max_attempts {
        let gave_up = |reason: String| Outcome::GaveUp {
            attempts: attempt,
            reason,
        };
        let prompt = task.clone() + &follow_up(&history);
        let mut command = Command::new("sh");
        command
            .args(["-c", options.ai])
            .env("FIDUS_ATTEMPT", attempt.to_string());
        let Some(output) = process::run(command, &prompt, options.ai_timeout)? else {
            return Ok(gave_up("the AI did not answer in time".into()));
        };
        if output.incomplete {
            eprintln!(
                "attempt {attempt}: warning: the AI output may be incomplete (a process kept its pipes open)"
            );
        }
        if output.code != Some(0) {
            let cut = if output.incomplete {
                " (output incomplete: a process kept its pipes open)"
            } else {
                ""
            };
            return Ok(gave_up(format!(
                "the AI command failed{cut}: {}",
                output.stderr.trim()
            )));
        }

        let start = Instant::now();
        let mut proved = false;
        let previous = history.iter().rev().find_map(|a| a.proposal.as_ref());
        let (text, response, mut proposal) = match Proposal::read(&output.stdout, previous) {
            Err(e) if output.incomplete => {
                return Ok(gave_up(format!(
                    "the AI output was incomplete (a process kept its pipes open): {e}"
                )));
            }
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
                proved = matches!(verdict, Verdict::Proved { .. });
                (p.render(), serde_json::to_value(verdict)?, Some(p))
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
        if let Some(p) = proposal.take_if(|_| proved) {
            return Ok(Outcome::Proved {
                attempts: attempt,
                proposal: p,
            });
        }

        if let Some(i) = history
            .iter()
            .enumerate()
            .position(|(i, a)| is_shown(&history, i) && a.text == text)
        {
            return Ok(gave_up(format!(
                "the AI sent exactly the same proposal as in attempt {}",
                i + 1
            )));
        }
        history.push(Attempt {
            text,
            proposal,
            response,
        });
        let last = &history[history.len() - 1];
        let failure = last.failure();
        let same = history.iter().rev().take_while(|a| a.failure() == failure);
        if same.count() >= STUCK {
            return Ok(gave_up(format!(
                "{STUCK} attempts in a row with the same errors:\n{:#}",
                last.response
            )));
        }
    }
    let last = history.last().map(|a| format!("{:#}", a.response));
    Ok(Outcome::GaveUp {
        attempts: options.max_attempts,
        reason: format!(
            "out of attempts; the last failure was:\n{}",
            last.unwrap_or_default()
        ),
    })
}

/// What the AI receives first: the guide and the contract. Unless it is `full`, only the part of the
/// contract that the piece reaches.
pub fn prompt(
    contract: &Contract,
    piece: &Piece,
    sel: &Selection,
    note: Option<&str>,
    full: bool,
) -> String {
    let earlier: Vec<&Piece> = contract
        .pieces
        .iter()
        .take_while(|p| p.name != piece.name)
        .filter(|p| sel.contains_key(p.name.as_str()))
        .collect();
    let shown = if full {
        Shown::all(contract, earlier)
    } else {
        Shown::reached(contract, piece, note, earlier)
    };
    let mut text = GUIDE.to_string();
    text += "\n## Contract (you cannot change it)\n\n```rust\n";
    text += &shown.preamble;
    if !shown.hidden.is_empty() {
        let hidden = shown.hidden.join("`, `");
        text += &format!("\n// Left out, because your piece does not use it: `{hidden}`.\n");
    }
    for other in shown.whole {
        text += "\n// Already proved, you may call it:\n";
        text += &contract.statement(other);
    }
    if !shown.signature.is_empty() {
        text += "\n// Already proved too, but about other things:\n";
    }
    for other in shown.signature {
        text += &format!("// {}\n", other.signature());
    }
    text += &format!("```\n\n## Your piece: `{}`\n\n```rust\n", piece.name);
    text += &contract.statement(piece);
    text += "```\n";
    if let Some(note) = note {
        text += &format!("\n## Also\n\n{note}\n");
    }
    text
}

/// After an attempt: what it was, why it failed and how to fix it.
fn follow_up(history: &[Attempt]) -> String {
    let mut text = String::new();
    let Some(last) = history.last() else {
        return text;
    };
    // If the last answer could not be read, the edits still apply to the one before it.
    let editable = history.iter().rposition(|a| a.proposal.is_some());
    // Only the previous one goes whole, because the edits need it. The rest is there so the AI does
    // not go back to what already failed.
    let (first, previous) = shown_window(history);
    let mut before: Option<&Attempt> = None;
    if previous > 0 {
        text += "\n## Earlier attempts\n\nNone of these passed. Do not go back to them.\n";
    }
    for (i, a) in history[..=previous].iter().enumerate() {
        let changes = before
            .filter(|_| a.proposal.is_some())
            .map(|b| format!(" changed:\n\n```diff\n{}```\n", a.changes(b)));
        if a.proposal.is_some() {
            before = Some(a);
        }
        if previous == 0 || i < first {
            continue;
        }
        text += &format!("\nAttempt {}", i + 1);
        text += changes.as_deref().unwrap_or(".\n");
        // Why the previous one failed comes next, in full.
        if i < previous {
            text += &format!("\nIt failed with:\n\n{}", a.summary());
        }
    }
    let mut show = |title: &str, a: &Attempt| {
        text += &format!("\n## {title}\n\n```\n{}\n```\n", a.text.trim_end());
        text += &format!(
            "\n## Why it did not pass\n\n```json\n{:#}\n```\n",
            a.response
        );
    };
    show("Your previous attempt", &history[previous]);
    if previous + 1 < history.len() {
        show("Your last answer, which could not be used", last);
    }
    if editable.is_some() {
        text += EDITS;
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
