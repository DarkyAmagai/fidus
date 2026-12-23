//! Tests the contract instead of the code. Verus says whether the code does what the contract
//! asks; this helps you see whether the contract asks for enough.

use anyhow::Result;
use serde::Serialize;

use crate::cache::Cache;
use crate::contract::Piece;
use crate::mutants;
use crate::parallel::spread;
use crate::project::{Project, Selection};
use crate::proposal::Proposal;
use crate::verus::{Failure, Verdict, Verus};

#[derive(Debug, Default, Serialize)]
pub struct Exam {
    pub piece: String,
    pub defect: Option<Defect>,
    /// Bodies that do nothing and still satisfy it.
    pub lazy: Vec<String>,
    /// Bodies that do nothing and that Verus could not decide about.
    pub undecided: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mutants: Option<Mutants>,
}

/// Why a contract is useless, whatever code it is given, or could be.
#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Defect {
    /// Verus cannot read it.
    DoesNotCompile(Vec<Failure>),
    /// No input satisfies the `requires`, so any code at all would be proved.
    Contradictory,
    /// Verus did not finish in time, so it could be either of the above.
    TimedOut,
    /// The prover gave up before knowing whether some input satisfies the `requires`.
    Undecided,
}

impl Defect {
    /// Whether the contract cannot be sealed like this. What could not be decided is for the person
    /// to judge.
    pub fn blocks(&self) -> bool {
        !matches!(self, Self::Undecided)
    }
}

#[derive(Debug, Default, Serialize)]
pub struct Mutants {
    /// How many could be planted. If there are too many, only some are tried.
    pub possible: usize,
    pub rejected: usize,
    /// Not valid Rust, or not decided: they count neither for nor against.
    pub uncounted: usize,
    pub survivors: Vec<String>,
}

pub struct Bench<'a> {
    pub project: &'a Project,
    pub verus: &'a Verus,
    pub cache: &'a Cache,
    pub jobs: usize,
}

const LAZY: &[&str] = &[
    "",
    "0",
    "false",
    "true",
    "None",
    "Some(0)",
    "Vec::new()",
    "String::new()",
];

impl Bench<'_> {
    pub fn examine(&self, piece: &Piece, sel: &Selection, max_mutants: usize) -> Result<Exam> {
        let mut exam = Exam {
            piece: piece.name.clone(),
            ..Exam::default()
        };
        exam.defect = self.defect(piece, sel)?;
        if exam.defect.as_ref().is_some_and(Defect::blocks) {
            return Ok(exam);
        }
        let mut lazy: Vec<String> = LAZY.iter().map(|f| f.to_string()).collect();
        for p in piece.parameters() {
            lazy.push(p.clone());
            lazy.push(format!("*{p}"));
        }
        let verdicts = spread(&lazy, self.jobs, |f| self.attempt_body(piece, sel, f))?;
        for (f, verdict) in lazy.into_iter().zip(verdicts) {
            let f = if f.is_empty() { "(nothing)".into() } else { f };
            if matches!(verdict, Verdict::Proved { .. }) {
                exam.lazy.push(f);
            } else if verdict.undecided() {
                exam.undecided.push(f);
            }
        }
        if let Some(proposal) = sel.get(piece.name.as_str())
            && max_mutants > 0
        {
            exam.mutants = Some(self.mutate(piece, proposal, sel, max_mutants)?);
        }
        Ok(exam)
    }

    /// `unreached` fits any type and requires `false`. So if this does not compile, the problem is
    /// in the contract, and if it passes, the `requires` can never be met. The answer that shows the
    /// `requires` are fine is an error in that very call.
    pub fn defect(&self, piece: &Piece, sel: &Selection) -> Result<Option<Defect>> {
        Ok(
            match self.attempt_body(piece, sel, "vstd::pervasive::unreached()")? {
                Verdict::Proved { .. } => Some(Defect::Contradictory),
                Verdict::Rejected {
                    compiles: false,
                    errors,
                } => Some(Defect::DoesNotCompile(errors)),
                Verdict::TimedOut { .. } => Some(Defect::TimedOut),
                Verdict::Rejected { errors, .. }
                    if !errors.iter().any(Failure::in_body)
                        && errors.iter().any(Failure::ran_out) =>
                {
                    Some(Defect::Undecided)
                }
                _ => None,
            },
        )
    }

    fn attempt_body(&self, piece: &Piece, sel: &Selection, body: &str) -> Result<Verdict> {
        let proposal = Proposal {
            helpers: String::new(),
            body: body.to_string(),
        };
        let assembled = self.project.assemble_for(piece, &proposal, sel);
        Ok(self.cache.verify(self.verus, &assembled)?.0)
    }

    fn mutate(
        &self,
        piece: &Piece,
        proposal: &Proposal,
        sel: &Selection,
        max_mutants: usize,
    ) -> Result<Mutants> {
        let all = mutants::mutate(proposal)?;
        // If there are too many, take evenly spaced ones, always the same, across all the code.
        let sampled = sample(&all, max_mutants);
        let verdicts = spread(&sampled, self.jobs, |m| {
            let assembled = self.project.assemble_for(piece, &m.proposal, sel);
            Ok(self.cache.verify(self.verus, &assembled)?.0)
        })?;
        let mut tally = Mutants {
            possible: all.len(),
            ..Mutants::default()
        };
        for (m, v) in sampled.iter().zip(verdicts) {
            match v {
                Verdict::Proved { .. } => {
                    tally.survivors.push(format!("{}: {}", m.at, m.edit));
                }
                v if v.undecided() => tally.uncounted += 1,
                Verdict::Rejected { compiles: true, .. } => tally.rejected += 1,
                _ => tally.uncounted += 1,
            }
        }
        Ok(tally)
    }
}

fn sample<T>(items: &[T], limit: usize) -> Vec<&T> {
    if items.len() <= limit {
        return items.iter().collect();
    }
    (0..limit)
        .map(|i| &items[i * items.len() / limit])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampling_is_smooth_around_the_limit() {
        for n in [0, 1, 4, 39, 40, 41, 42, 80, 81, 123] {
            let items: Vec<usize> = (0..n).collect();
            let picked: Vec<usize> = sample(&items, 40).into_iter().copied().collect();
            assert_eq!(picked.len(), n.min(40), "n={n}");
            assert!(
                picked.windows(2).all(|w| w[0] < w[1]),
                "not strictly increasing for n={n}: {picked:?}"
            );
        }
        assert_eq!(sample(&[0, 1, 2, 3], 2), vec![&0, &2]);
        assert_eq!(sample(&[0, 1, 2, 3, 4], 1).len(), 1);
        assert!(sample(&[0, 1, 2], 0).is_empty());
    }
}
