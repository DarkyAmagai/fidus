//! The contract: a Verus file written by a person, with one hole per function.
//!
//! The AI never delivers the whole file, only what goes in the hole. That leaves it no way to
//! change a signature, a `requires` or an `ensures`.

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};
use sha2::{Digest, Sha256};

use crate::proposal::{Proposal, words};

const HOLE: &str = "//@body";

pub struct Piece {
    pub name: String,
    before: String,
    after: String,
}

pub struct Contract {
    pub path: PathBuf,
    pub preamble: String,
    pub pieces: Vec<Piece>,
    epilogue: String,
    pub fingerprint: String,
}

/// Which part of the assembled file the AI wrote in this attempt.
pub struct Assembled {
    pub text: String,
    pub body: Range<usize>,
    pub helpers: Range<usize>,
    /// The functions Verus has to report as checked.
    pub pieces: Vec<String>,
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub fn fingerprint(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Piece {
    /// From `pub fn` to the type it returns, on one line.
    pub fn signature(&self) -> String {
        const CLAUSES: &[&str] = &[
            "requires",
            "recommends",
            "ensures",
            "returns",
            "decreases",
            "opens_invariants",
            "no_unwind",
        ];
        // `before` ends with the open brace of the function; it has to be closed to be parsed.
        let tokens = format!("{}}}", self.before).parse::<TokenStream>();
        let mut tokens = tokens.unwrap_or_default().into_iter().peekable();
        while tokens
            .next_if(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == '#'))
            .is_some()
        {
            tokens.next();
        }
        let signature: Vec<TokenTree> = tokens
            .take_while(|t| match t {
                TokenTree::Ident(i) => !CLAUSES.contains(&i.to_string().as_str()),
                TokenTree::Group(g) => g.delimiter() != Delimiter::Brace,
                _ => true,
            })
            .collect();
        let text = match signature.as_slice() {
            [first, .., last] => {
                &self.before[first.span().byte_range().start..last.span().byte_range().end]
            }
            _ => &self.before,
        };
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// The parameter names, taken from the signature.
    pub fn parameters(&self) -> Vec<String> {
        // `before` ends with the open brace of the function; it has to be closed to be parsed.
        let Ok(tokens) = format!("{}}}", self.before).parse::<TokenStream>() else {
            return Vec::new();
        };
        let Some(group) = tokens
            .into_iter()
            .skip_while(|t| !matches!(t, TokenTree::Ident(i) if *i == self.name))
            .find_map(|t| match t {
                TokenTree::Group(g) if g.delimiter() == Delimiter::Parenthesis => Some(g),
                _ => None,
            })
        else {
            return Vec::new();
        };
        let tokens: Vec<TokenTree> = group.stream().into_iter().collect();
        tokens
            .windows(2)
            .filter_map(|pair| match pair {
                [TokenTree::Ident(i), TokenTree::Punct(p)]
                    if p.as_char() == ':' && p.spacing() == Spacing::Alone =>
                {
                    Some(i.to_string())
                }
                _ => None,
            })
            .collect()
    }
}

impl Contract {
    pub fn read(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("could not read the contract {}", path.display()))?;
        Self::parse(path, &text).with_context(|| format!("contract {}", path.display()))
    }

    pub fn parse(path: &Path, text: &str) -> Result<Self> {
        // For Rust both line endings are the same. The fingerprint is still that of the file as it is.
        let unix = text.replace("\r\n", "\n");
        let mut start = 0;
        let end = unix.split_inclusive('\n').find_map(|line| {
            let from = start;
            start += line.len();
            (line.trim_end() == "//@end" && from > 0).then(|| (from - 1, start))
        });
        let (end, after) = end.context("missing the `//@end` line before the closing brace")?;
        let (rest, epilogue) = (&unix[..end], &unix[after..]);
        let mut chunks = rest.split("\n//@piece ");
        let preamble = chunks.next().unwrap_or_default().to_string() + "\n";
        ensure!(
            !preamble.lines().any(|l| l.trim() == HOLE),
            "there is a `{HOLE}` before the first piece"
        );

        let mut pieces: Vec<Piece> = Vec::new();
        for chunk in chunks {
            let (name, code) = chunk.split_once('\n').context("there is an empty piece")?;
            let name = name.trim();
            ensure!(valid_name(name), "`{name}` is not a valid piece name");
            ensure!(
                pieces.iter().all(|p| p.name != name),
                "the piece `{name}` appears twice"
            );
            ensure!(
                code.contains(&format!("fn {name}")),
                "the piece `{name}` does not contain `fn {name}`"
            );
            let lines: Vec<&str> = code.lines().collect();
            let holes: Vec<usize> = (0..lines.len())
                .filter(|&i| lines[i].trim() == HOLE)
                .collect();
            let &[hole] = holes.as_slice() else {
                bail!("the piece `{name}` needs exactly one `{HOLE}`, alone on its line");
            };
            pieces.push(Piece {
                name: name.to_string(),
                before: lines[..hole].join("\n") + "\n",
                after: lines[hole + 1..].join("\n").trim_end().to_string() + "\n",
            });
        }
        ensure!(!pieces.is_empty(), "there is no `//@piece`");
        Ok(Self {
            path: path.to_path_buf(),
            preamble,
            pieces,
            epilogue: epilogue.to_string(),
            fingerprint: fingerprint(text),
        })
    }

    /// The file name without its extension.
    pub fn name(&self) -> &str {
        self.path.file_stem().and_then(|n| n.to_str()).unwrap_or("")
    }

    /// The words in what is always included: the preamble and the epilogue.
    pub fn common_words(&self) -> BTreeSet<String> {
        let mut all = words(&self.preamble);
        all.extend(words(&self.epilogue));
        all
    }

    pub fn piece(&self, name: &str) -> Result<&Piece> {
        self.pieces
            .iter()
            .find(|p| p.name == name)
            .with_context(|| {
                let known: Vec<&str> = self.pieces.iter().map(|p| p.name.as_str()).collect();
                format!(
                    "there is no piece `{name}`; there are: {}",
                    known.join(", ")
                )
            })
    }

    fn seal_path(&self) -> PathBuf {
        self.path.with_extension("seal")
    }

    pub fn seal(&self) -> Result<PathBuf> {
        let path = self.seal_path();
        std::fs::write(&path, format!("{}\n", self.fingerprint))?;
        Ok(path)
    }

    /// Refuses to go on if the contract changed since a person sealed it.
    pub fn require_seal(&self) -> Result<()> {
        let seal = std::fs::read_to_string(self.seal_path())
            .context("the contract is not sealed: review it and run `cargo fidus seal`")?;
        ensure!(
            seal.trim() == self.fingerprint,
            "the contract changed after it was sealed; review the change and seal it again yourself"
        );
        Ok(())
    }

    /// The text of the piece with its hole, as shown to the AI.
    pub fn statement(&self, piece: &Piece) -> String {
        format!("{}    {HOLE}\n{}", piece.before, piece.after)
    }

    /// Joins the contract with the proposals. Pieces without a proposal are left out.
    /// The line ranges (starting at 1) are those of `target`.
    pub fn assemble<'a>(
        &self,
        proposal_of: impl Fn(&str) -> Option<&'a Proposal>,
        target: &str,
    ) -> Assembled {
        let mut text = self.preamble.clone();
        let (mut body, mut helpers) = (0..0, 0..0);
        let mut pieces = Vec::new();
        for piece in &self.pieces {
            let Some(proposal) = proposal_of(&piece.name) else {
                continue;
            };
            pieces.push(piece.name.clone());
            text += "\n";
            text += &piece.before;
            let body_lines = append(&mut text, &proposal.body);
            text += &piece.after;
            let mut helper_lines = 0..0;
            if !proposal.helpers.trim().is_empty() {
                text += &format!(
                    "\nmod ai_{} {{\n#[allow(unused_imports)]\nuse super::*;\n",
                    piece.name
                );
                helper_lines = append(&mut text, &proposal.helpers);
                text += "}\n";
            }
            if piece.name == target {
                body = body_lines;
                helpers = helper_lines;
            }
        }
        text += "\n";
        text += &self.epilogue;
        Assembled {
            text,
            body,
            helpers,
            pieces,
        }
    }
}

fn append(text: &mut String, part: &str) -> Range<usize> {
    let start = text.lines().count() + 1;
    // The final newline keeps a trailing `//` from the AI from swallowing the code after it.
    *text += part.trim_end_matches('\n');
    *text += "\n";
    start..text.lines().count() + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "pre\n//@piece a\nfn a()\n{\n    //@body\n}\n\n//@piece b\nfn b()\n{\n    //@body\n}\n\n//@end\n}\n";

    #[test]
    fn assembles_and_locates_the_lines_from_the_ai() {
        let c = Contract::parse(Path::new("x.rs"), TEXT).unwrap();
        let p = Proposal {
            helpers: "fn h() {}".into(),
            body: "one\ntwo // end".into(),
        };
        let assembled = c.assemble(|n| (n == "b").then_some(&p), "b");
        let lines: Vec<&str> = assembled.text.lines().collect();
        assert_eq!(
            &lines[assembled.body.start - 1..assembled.body.end - 1],
            ["one", "two // end"]
        );
        assert_eq!(
            &lines[assembled.helpers.start - 1..assembled.helpers.end - 1],
            ["fn h() {}"]
        );
        assert!(!assembled.text.contains("fn a()"));
        assert!(assembled.text.ends_with("}\n"));
    }

    #[test]
    fn reads_the_parameters_from_the_signature() {
        let text = TEXT.replace(
            "fn b()",
            "pub fn b<'a>(v: &'a Vec<std::vec::Vec<u8>>, mut n: u8) -> (r: u8)\n    ensures f(r: 1)",
        );
        let c = Contract::parse(Path::new("x.rs"), &text).unwrap();
        assert_eq!(c.piece("b").unwrap().parameters(), ["v", "n"]);
    }

    #[test]
    fn line_endings_and_spaces_after_a_mark_do_not_matter() {
        let p = Proposal {
            helpers: "fn h() {}".into(),
            body: "one".into(),
        };
        let assembled = |text: &str| {
            let c = Contract::parse(Path::new("x.rs"), text).unwrap();
            (c.assemble(|_| Some(&p), "b").text, c.fingerprint)
        };
        let (expected, seal) = assembled(TEXT);
        for same in [
            TEXT.replace('\n', "\r\n"),
            TEXT.replace("//@end\n", "//@end \t\n"),
            TEXT.replace("//@piece b\n", "//@piece b \n"),
            TEXT.replace("//@body\n", "//@body \n"),
        ] {
            let (text, other_seal) = assembled(&same);
            assert_eq!(text, expected, "{same:?}");
            // It is another file, so the person has to look at it again.
            assert_ne!(other_seal, seal);
        }
    }

    #[test]
    fn rejects_malformed_contracts() {
        for malo in [
            TEXT.replace("//@end", ""),
            TEXT.replace("//@end", "//@ending"),
            TEXT.replace("//@piece b", "//@piece a"),
            TEXT.replacen("    //@body\n", "", 1),
            TEXT.replacen("    //@body\n", "    //@body\n    //@body\n", 1),
        ] {
            assert!(Contract::parse(Path::new("x.rs"), &malo).is_err(), "{malo}");
        }
    }
}
