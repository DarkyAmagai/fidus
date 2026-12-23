mod ai_loop;
mod cache;
mod config;
mod contract;
mod examine;
mod hints;
mod mutants;
mod parallel;
mod process;
mod project;
mod proposal;
mod prune;
mod verus;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};

use ai_loop::Outcome;
use cache::Cache;
use config::{Config, Target};
use contract::Piece;
use examine::{Bench, Defect, Exam};
use parallel::spread;
use project::{Project, Selection, label};
use proposal::{Answer, Proposal};
use verus::{Verdict, Verus};

/// Accepts code from an AI only once Verus proves that it meets its contract.
///
/// Exits with 0 if it was proved, 1 if it was rejected or the AI gave up, and 2 if something failed.
#[derive(Parser)]
#[command(name = "cargo fidus", bin_name = "cargo fidus", version)]
struct Cli {
    #[arg(long, global = true, default_value = "fidus.toml")]
    config: PathBuf,
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Look for impossible or lazy contracts, and for bugs they would let through.
    Examine {
        /// `[contract::]piece`. All of them if left out.
        piece: Option<String>,
        /// How many planted bugs to try on each proved piece.
        #[arg(long, default_value_t = 40)]
        mutants: usize,
        #[command(flatten)]
        work: Work,
    },
    /// Approve the contract as it stands. Run by a person, after reading it.
    Seal {
        /// Name of the contract, without folder or extension.
        contract: String,
        #[command(flatten)]
        work: Work,
    },
    /// Show what the AI would receive for a piece: of the contract, only what the piece reaches.
    Prompt {
        /// `[contract::]piece[.variant]`
        piece: String,
        /// Show the whole contract.
        #[arg(long)]
        full: bool,
        #[command(flatten)]
        note: Note,
    },
    /// Verify one proposal once and answer in JSON.
    Verify {
        /// `[contract::]piece[.variant]`
        piece: String,
        /// File with the proposal, or `-` to read it from standard input.
        proposal: PathBuf,
        /// If it passes, save it as accepted.
        #[arg(long)]
        accept: bool,
        #[command(flatten)]
        timeout: Timeout,
    },
    /// Ask the AI, verify, and send the errors back until it passes or gives up.
    Loop {
        /// `[contract::]piece[.variant]`
        piece: String,
        /// Command that reads the prompt from standard input and writes the proposal to standard output.
        #[arg(long)]
        ai: String,
        #[arg(long, default_value_t = 8, value_parser = clap::value_parser!(u32).range(1..))]
        max: u32,
        /// Seconds to wait for the AI on each attempt.
        #[arg(long, default_value_t = 600)]
        ai_timeout: u64,
        /// Where to log each attempt. Defaults to `target/fidus-attempts.jsonl`.
        #[arg(long)]
        log: Option<PathBuf>,
        #[command(flatten)]
        note: Note,
        #[command(flatten)]
        timeout: Timeout,
    },
    /// Check every piece and variant, but only what changed. For while you work.
    Check {
        #[command(flatten)]
        work: Work,
    },
    /// Prove everything from scratch and write the files that get compiled.
    Generate {
        #[command(flatten)]
        work: Work,
    },
    /// The gate for CI: prove everything from scratch and fail if a file is not what was proved.
    Gate {
        #[command(flatten)]
        work: Work,
    },
}

#[derive(Args)]
struct Note {
    /// Anything else to tell the AI, such as which algorithm you want. It does not change the contract.
    #[arg(long)]
    note: Option<String>,
}

#[derive(Args)]
struct Timeout {
    /// Seconds Verus may take.
    #[arg(long, default_value_t = 60)]
    timeout: u64,
}

#[derive(Args)]
struct Work {
    /// How many copies of Verus to run at once.
    #[arg(long, default_value_t = parallel::default_jobs())]
    jobs: usize,
    #[command(flatten)]
    timeout: Timeout,
}

fn main() -> ExitCode {
    // Cargo calls `cargo-fidus fidus ...`.
    let arguments = std::env::args_os()
        .enumerate()
        .filter(|(i, a)| !(*i == 1 && a == "fidus"))
        .map(|(_, a)| a);
    match run(&Cli::parse_from(arguments)) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn open_verus(config: &Config, timeout: &Timeout) -> Result<Verus> {
    let verus = Verus::new(&config.edition, Duration::from_secs(timeout.timeout))?;
    verus.require(&config.verus)?;
    Ok(verus)
}

fn run(cli: &Cli) -> Result<bool> {
    let config = Config::read(&cli.config)?;
    match &cli.action {
        Action::Examine {
            piece,
            mutants,
            work,
        } => examine(&config, piece.as_deref(), *mutants, work),
        Action::Seal { contract, work } => {
            let project = config
                .projects
                .iter()
                .find(|p| p.name() == contract)
                .with_context(|| format!("fidus.toml has no contract `{contract}`"))?;
            seal(&config, project, work)
        }
        Action::Prompt { piece, full, note } => {
            let Target { project, piece, .. } = config.target(piece)?;
            project.contract.require_seal()?;
            let accepted = project.accepted()?;
            let sel = project.selection(&accepted);
            print!(
                "{}",
                ai_loop::prompt(&project.contract, piece, &sel, note.note.as_deref(), *full)
            );
            Ok(true)
        }
        Action::Verify {
            piece,
            proposal,
            accept,
            timeout,
        } => {
            let Target {
                project,
                piece,
                variant,
            } = config.target(piece)?;
            project.contract.require_seal()?;
            let verus = open_verus(&config, timeout)?;
            let Answer::Proposal(proposal) = Proposal::read(&read(proposal)?, None)? else {
                bail!("the proposal says it gives up");
            };
            let accepted = project.accepted()?;
            let sel = project.selection(&accepted);
            let verdict = project.evaluate(&verus, piece, &proposal, &sel)?;
            println!("{}", serde_json::to_string_pretty(&verdict)?);
            let passes = matches!(verdict, Verdict::Proved { .. });
            if passes && *accept {
                project.save(piece, &variant, &proposal)?;
            }
            Ok(passes)
        }
        Action::Loop {
            piece,
            ai,
            max,
            ai_timeout,
            log,
            note,
            timeout,
        } => {
            let Target {
                project,
                piece,
                variant,
            } = config.target(piece)?;
            project.contract.require_seal()?;
            let verus = open_verus(&config, timeout)?;
            let accepted = project.accepted()?;
            let options = ai_loop::Options {
                name: &label(&piece.name, &variant),
                ai,
                note: note.note.as_deref(),
                max_attempts: *max,
                ai_timeout: Duration::from_secs(*ai_timeout),
                log: &log
                    .clone()
                    .unwrap_or_else(|| config.root.join("target/fidus-attempts.jsonl")),
            };
            let sel = project.selection(&accepted);
            let end = ai_loop::run(project, &verus, piece, &sel, &options)?;
            println!("{}", serde_json::to_string_pretty(&end)?);
            let Outcome::Proved { proposal, .. } = end else {
                return Ok(false);
            };
            project.save(piece, &variant, &proposal)?;
            Ok(true)
        }
        Action::Check { work } => check(&config, work),
        Action::Generate { work } => {
            // Nothing is written until every contract passes, so what gets compiled is never half
            // of one version and half of another.
            let proved = finish(&config, work, |_, _| Ok(())).context("no file was changed")?;
            for (project, assembled) in proved {
                std::fs::write(&project.output, &assembled.text)
                    .with_context(|| format!("could not write {}", project.output.display()))?;
            }
            Ok(true)
        }
        Action::Gate { work } => {
            finish(&config, work, Project::compare)?;
            Ok(true)
        }
    }
}

/// Only a contract that something could satisfy can be sealed.
fn seal(config: &Config, project: &Project, work: &Work) -> Result<bool> {
    let verus = open_verus(config, &work.timeout)?;
    let bench = Bench {
        project,
        verus: &verus,
        cache: &Cache::open(&config.root, &verus)?,
        jobs: work.jobs,
    };
    let pieces: Vec<&Piece> = project.contract.pieces.iter().collect();
    let no_proposals = Selection::new();
    let defects = spread(&pieces, work.jobs, |p| bench.defect(p, &no_proposals))?;
    let mut ok = true;
    let mut unchecked = Vec::new();
    for (piece, defect) in pieces.iter().zip(defects) {
        if let Some(defect) = defect {
            if defect.blocks() {
                ok = false;
            } else {
                unchecked.push(piece.name.as_str());
            }
            println!("{}::{}", project.name(), piece.name);
            print_defect(&defect)?;
        }
    }
    if ok {
        println!("sealed in {}", project.contract.seal()?.display());
        if !unchecked.is_empty() {
            println!(
                "WARNING: sealed without checking the `requires` of: {}. Read what it says above",
                unchecked.join(", ")
            );
        }
    } else {
        println!("not sealed");
    }
    Ok(ok)
}

fn check(config: &Config, work: &Work) -> Result<bool> {
    let verus = open_verus(config, &work.timeout)?;
    let cache = Cache::open(&config.root, &verus)?;
    let mut all_good = true;
    for project in &config.projects {
        project.contract.require_seal()?;
        let accepted = project.accepted()?;
        let sel = project.selection(&accepted);
        let selected = selected(project, &accepted);
        let verdicts = spread(&selected, work.jobs, |(piece, _, proposal)| {
            let cheats = proposal.cheats();
            if !cheats.is_empty() {
                return Ok((Verdict::Cheat { errors: cheats }, false));
            }
            cache.verify(&verus, &project.assemble_for(piece, proposal, &sel))
        })?;
        for ((piece, variant, _), (verdict, cached)) in selected.iter().zip(verdicts) {
            let name = format!("{}::{}", project.name(), label(&piece.name, variant));
            if matches!(verdict, Verdict::Proved { .. }) {
                let origin = if cached { " (unchanged)" } else { "" };
                println!("✔ {name}{origin}");
            } else {
                all_good = false;
                println!("✘ {name}\n{}", serde_json::to_string_pretty(&verdict)?);
            }
        }
        for piece in &project.contract.pieces {
            if !sel.contains_key(piece.name.as_str()) {
                all_good = false;
                let missing = label(&piece.name, project.chosen(&piece.name));
                println!("✘ {}::{missing}: missing", project.name());
            }
        }
    }
    Ok(all_good)
}

fn selected<'a>(
    project: &'a Project,
    accepted: &'a project::Accepted,
) -> Vec<(&'a Piece, &'a str, &'a Proposal)> {
    project
        .contract
        .pieces
        .iter()
        .flat_map(|piece| {
            accepted
                .get(&piece.name)
                .into_iter()
                .flatten()
                .map(move |(variant, p)| (piece, variant.as_str(), p))
        })
        .collect()
}

/// Proves each final file and the variants that were not chosen from scratch. Never uses the cache.
fn finish<'a>(
    config: &'a Config,
    work: &Work,
    finish_one: impl Fn(&Project, &contract::Assembled) -> Result<()>,
) -> Result<Vec<(&'a Project, contract::Assembled)>> {
    let verus = open_verus(config, &work.timeout)?;
    let mut proved = Vec::new();
    for project in &config.projects {
        project.contract.require_seal()?;
        let accepted = project.accepted()?;
        let (assembled, functions) = project
            .assemble_all(&verus, &accepted)
            .with_context(|| format!("contract `{}`", project.name()))?;
        let sel = project.selection(&accepted);
        let mut others = selected(project, &accepted);
        others.retain(|(piece, variant, _)| *variant != project.chosen(&piece.name));
        spread(
            &others,
            work.jobs,
            |(piece, variant, proposal)| match project.evaluate(&verus, piece, proposal, &sel)? {
                Verdict::Proved { .. } => Ok(()),
                other => bail!(
                    "the variant `{}` does not pass: {}",
                    label(&piece.name, variant),
                    serde_json::to_string_pretty(&other)?
                ),
            },
        )?;
        finish_one(project, &assembled)?;
        println!(
            "✔ {}: {functions} proofs, 0 errors; {} other variants proved",
            project.output.display(),
            others.len()
        );
        proved.push((project, assembled));
    }
    println!("Verus {}, no axioms added", verus.version);
    Ok(proved)
}

fn examine(config: &Config, piece: Option<&str>, mutants: usize, work: &Work) -> Result<bool> {
    let verus = open_verus(config, &work.timeout)?;
    let cache = Cache::open(&config.root, &verus)?;
    let targets: Vec<(&Project, &Piece)> = match piece {
        Some(p) => {
            let b = config.target(p)?;
            vec![(b.project, b.piece)]
        }
        None => config
            .projects
            .iter()
            .flat_map(|p| p.contract.pieces.iter().map(move |z| (p, z)))
            .collect(),
    };
    let mut possible = true;
    for (project, piece) in targets {
        let accepted = project.accepted()?;
        let bench = Bench {
            project,
            verus: &verus,
            cache: &cache,
            jobs: work.jobs,
        };
        let exam = bench.examine(piece, &project.selection(&accepted), mutants)?;
        possible &= !exam.defect.as_ref().is_some_and(Defect::blocks);
        print_exam(project, &exam)?;
    }
    Ok(possible)
}

fn print_defect(defect: &Defect) -> Result<()> {
    match defect {
        Defect::Contradictory => {
            println!("  ✘ no input satisfies the `requires`: any code at all would be proved")
        }
        Defect::DoesNotCompile(errors) => println!(
            "  ✘ the contract has an error:\n{}",
            serde_json::to_string_pretty(errors)?
        ),
        Defect::TimedOut => {
            println!("  ✘ Verus did not finish reading the contract in time: raise `--timeout`")
        }
        Defect::Undecided => println!(
            "  ! NOT CHECKED: whether some input satisfies the `requires`. The prover gave up before \
             deciding (rlimit).\n    If none does, any code at all would be proved. Find one input \
             that satisfies all of them yourself"
        ),
    }
    Ok(())
}

fn print_exam(project: &Project, exam: &Exam) -> Result<()> {
    println!("{}::{}", project.name(), exam.piece);
    if let Some(defect) = &exam.defect {
        print_defect(defect)?;
        if defect.blocks() {
            return Ok(());
        }
    }
    for lazy_body in &exam.lazy {
        println!("  ! a function that only returns `{lazy_body}` already meets the contract");
    }
    for undecided in &exam.undecided {
        println!("  ? could not decide whether only returning `{undecided}` meets it");
    }
    if exam.lazy.is_empty() && exam.undecided.is_empty() {
        println!("  ✔ no filler answer meets it");
    }
    if let Some(m) = &exam.mutants {
        println!(
            "  {} planted bugs rejected, {} accepted, {} not counted",
            m.rejected,
            m.survivors.len(),
            m.uncounted
        );
        let tried = m.rejected + m.survivors.len() + m.uncounted;
        if tried < m.possible {
            println!(
                "  only {tried} of {} possible bugs tried: raise `--mutants` for the rest",
                m.possible
            );
        }
        for survivor in &m.survivors {
            println!("  ! let through {survivor}");
        }
    }
    Ok(())
}

fn read(path: &Path) -> Result<String> {
    if path == Path::new("-") {
        let mut text = String::new();
        std::io::stdin().read_to_string(&mut text)?;
        return Ok(text);
    }
    std::fs::read_to_string(path).with_context(|| format!("could not read {}", path.display()))
}
