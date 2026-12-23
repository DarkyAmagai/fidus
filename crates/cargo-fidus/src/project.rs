//! A contract with its accepted proposals, and the final file assembled from them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use anyhow::{Context, Result, bail, ensure};

use crate::contract::{Assembled, Contract, Piece, valid_name};
use crate::hints;
use crate::proposal::{Answer, Proposal, words};
use crate::verus::{Verdict, Verus};

pub struct Project {
    pub contract: Contract,
    pub output: PathBuf,
    pub variants: BTreeMap<String, String>,
}

/// The variants of each piece. The unnamed one is `""`.
pub type Accepted = BTreeMap<String, BTreeMap<String, Proposal>>;

/// The proposal in use for each piece.
pub type Selection<'a> = BTreeMap<&'a str, &'a Proposal>;

pub fn label(piece: &str, variant: &str) -> String {
    if variant.is_empty() {
        piece.to_string()
    } else {
        format!("{piece}.{variant}")
    }
}

impl Project {
    pub fn name(&self) -> &str {
        self.contract.name()
    }

    fn folder(&self) -> PathBuf {
        self.contract.path.with_extension("accepted")
    }

    /// Reads the saved proposals. A file that matches no piece is an error: if it were ignored,
    /// someone could believe it had been proved.
    pub fn accepted(&self) -> Result<Accepted> {
        let mut all = Accepted::new();
        let folder = self.folder();
        if !folder.exists() {
            return Ok(all);
        }
        for file in std::fs::read_dir(&folder)? {
            let path = file?.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let known = name.strip_suffix(".txt").and_then(|n| {
                let (piece, variant) = n.split_once('.').unwrap_or((n, ""));
                let ok = self.contract.piece(piece).is_ok() && (n == piece || valid_name(variant));
                ok.then_some((piece, variant))
            });
            let Some((piece, variant)) = known else {
                bail!("{} does not match any piece", path.display());
            };
            let text = std::fs::read_to_string(&path)?;
            let Answer::Proposal(p) =
                Proposal::read(&text, None).with_context(|| format!("in {}", path.display()))?
            else {
                bail!("{} is not a proposal", path.display());
            };
            all.entry(piece.to_string())
                .or_default()
                .insert(variant.to_string(), p);
        }
        Ok(all)
    }

    pub fn chosen(&self, piece: &str) -> &str {
        self.variants.get(piece).map_or("", String::as_str)
    }

    /// The chosen variant of each piece that already has it.
    pub fn selection<'a>(&'a self, accepted: &'a Accepted) -> Selection<'a> {
        self.contract
            .pieces
            .iter()
            .filter_map(|p| {
                let variants = accepted.get(&p.name)?;
                Some((p.name.as_str(), variants.get(self.chosen(&p.name))?))
            })
            .collect()
    }

    /// The smallest file that can judge a proposal: the proposal itself and the earlier pieces it
    /// mentions, directly or not. That way, changing a piece does not recheck the ones that do
    /// not use it. If one were missing, Verus would not find the name and would reject it.
    pub fn assemble_for(&self, piece: &Piece, proposal: &Proposal, sel: &Selection) -> Assembled {
        let earlier: Vec<&Piece> = self
            .contract
            .pieces
            .iter()
            .take_while(|p| p.name != piece.name)
            .filter(|p| sel.contains_key(p.name.as_str()))
            .collect();
        let mut mentioned = self.contract.common_words();
        mentioned.extend(words(&self.contract.statement(piece)));
        mentioned.extend(proposal.words());
        let mut used = BTreeSet::new();
        // One backwards pass is enough: a piece can only use the ones before it.
        for other in earlier.iter().rev() {
            if mentioned.contains(&other.name) || mentioned.contains(&format!("ai_{}", other.name))
            {
                used.insert(other.name.as_str());
                mentioned.extend(words(&self.contract.statement(other)));
                mentioned.extend(sel[other.name.as_str()].words());
            }
        }
        self.contract.assemble(
            |n| {
                if n == piece.name {
                    Some(proposal)
                } else {
                    used.contains(n).then(|| sel[n])
                }
            },
            &piece.name,
        )
    }

    /// Runs the filter, then Verus.
    pub fn evaluate(
        &self,
        verus: &Verus,
        piece: &Piece,
        proposal: &Proposal,
        sel: &Selection,
    ) -> Result<Verdict> {
        let cheats = proposal.cheats();
        if !cheats.is_empty() {
            return Ok(Verdict::Cheat { errors: cheats });
        }
        let mut verdict = verus.verify(&self.assemble_for(piece, proposal, sel))?;
        if let Verdict::Rejected { errors, .. } = &mut verdict {
            hints::add(errors, &piece.name, &proposal.helpers, &verus.vstd());
        }
        Ok(verdict)
    }

    pub fn save(&self, piece: &Piece, variant: &str, proposal: &Proposal) -> Result<PathBuf> {
        std::fs::create_dir_all(self.folder())?;
        let path = self
            .folder()
            .join(format!("{}.txt", label(&piece.name, variant)));
        std::fs::write(&path, proposal.render())?;
        Ok(path)
    }

    /// Proves the whole file again from the contract and the proposals, trusting nothing saved.
    pub fn assemble_all(&self, verus: &Verus, accepted: &Accepted) -> Result<(Assembled, u64)> {
        let sel = self.selection(accepted);
        for piece in &self.contract.pieces {
            let name = piece.name.as_str();
            let proposal = sel.get(name).with_context(|| {
                format!("`{}` is not proved yet", label(name, self.chosen(name)))
            })?;
            let cheats = proposal.cheats();
            ensure!(cheats.is_empty(), "cheat in `{name}`: {cheats:?}");
        }
        let mut assembled = self.contract.assemble(|n| sel.get(n).copied(), "");
        let variants: String = self
            .variants
            .iter()
            .map(|(p, v)| format!("// Variant of {p}: {v}\n"))
            .collect();
        assembled.text.insert_str(
            0,
            &format!(
                "// Generated by fidus. Do not edit it: change the contract or the proposal.\n\
                 // Contract: {}\n// Verus: {}\n{variants}",
                self.contract.fingerprint, verus.version
            ),
        );
        match verus.verify(&assembled)? {
            Verdict::Proved { functions } => Ok((assembled, functions)),
            other => bail!(
                "the whole file does not pass: {}",
                serde_json::to_string_pretty(&other)?
            ),
        }
    }

    pub fn compare(&self, assembled: &Assembled) -> Result<()> {
        let current = std::fs::read_to_string(&self.output)
            .with_context(|| format!("could not read {}", self.output.display()))?;
        ensure!(
            current == assembled.text,
            "{} is not what was proved; someone edited it or it needs to be generated again",
            self.output.display()
        );
        Ok(())
    }
}
