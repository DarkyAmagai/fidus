//! Leaves out of the prompt what the piece does not reach, to spend less of the AI's attention.
//!
//! This only chooses what the AI gets to read: Verus always checks the real file. In doubt, it is
//! shown.

use std::collections::BTreeSet;
use std::ops::Range;

use proc_macro2::{Delimiter, TokenStream, TokenTree};

use crate::contract::{Contract, Piece};
use crate::proposal::words;

/// What a prompt shows of the contract, besides the piece itself.
pub struct Shown<'a> {
    pub preamble: String,
    /// The definitions that were left out.
    pub hidden: Vec<String>,
    /// Pieces shown with their whole contract.
    pub whole: Vec<&'a Piece>,
    /// Pieces of which only the signature is shown.
    pub signature: Vec<&'a Piece>,
}

impl<'a> Shown<'a> {
    pub fn all(contract: &Contract, earlier: Vec<&'a Piece>) -> Self {
        Self {
            preamble: contract.preamble.clone(),
            hidden: Vec::new(),
            whole: earlier,
            signature: Vec::new(),
        }
    }

    pub fn reached(
        contract: &Contract,
        piece: &Piece,
        note: Option<&str>,
        earlier: Vec<&'a Piece>,
    ) -> Self {
        let Some((start, items)) = split(&contract.preamble) else {
            return Self::all(contract, earlier);
        };
        let mut wanted = words(&contract.statement(piece));
        wanted.extend(words(note.unwrap_or("")));
        // Imports and the like have no name to look for, so they stay with all they mention.
        let head = contract.preamble[..start].lines();
        for line in head.filter(|l| !l.trim_start().starts_with("//")) {
            wanted.extend(words(line));
        }
        for item in items.iter().filter(|i| i.name.is_none()) {
            wanted.extend(item.words.clone());
        }
        let base = reach(&items, wanted.clone());

        // A lemma or an earlier function may help if it talks about something the piece uses, or
        // about nothing that can be recognized. What it says has to be readable too.
        let defined = |words: &BTreeSet<String>| -> Vec<bool> {
            let named = items.iter().filter(|i| i.definition);
            let named = named.filter_map(|i| i.name.as_ref());
            let mentioned = named.filter(|n| words.contains(*n));
            mentioned.map(|n| base.contains(n)).collect()
        };
        let related = |words: &BTreeSet<String>| {
            let mentioned = defined(words);
            mentioned.is_empty() || mentioned.contains(&true)
        };
        let (whole, signature): (Vec<&Piece>, Vec<&Piece>) = earlier
            .into_iter()
            .partition(|p| wanted.contains(&p.name) || related(&words(&contract.statement(p))));
        for other in &whole {
            wanted.extend(words(&contract.statement(other)));
        }
        for item in items.iter().filter(|i| !i.definition && related(&i.words)) {
            wanted.extend(item.name.clone());
        }
        let shown = reach(&items, wanted);

        let mut preamble = contract.preamble[..start].to_string();
        let mut end = start;
        let mut hidden = Vec::new();
        for item in &items {
            match &item.name {
                Some(name) if !shown.contains(name) => hidden.push(name.clone()),
                _ => preamble += &contract.preamble[item.text.clone()],
            }
            end = item.text.end;
        }
        preamble += &contract.preamble[end..];
        Self {
            preamble,
            hidden,
            whole,
            signature,
        }
    }
}

struct Item {
    /// Together with the comments before it.
    text: Range<usize>,
    /// `None` if it is not something that can be left out, such as a `use` or an `impl`.
    name: Option<String>,
    /// A type or a `spec fn`: contracts are written with them. The rest are lemmas and functions.
    definition: bool,
    words: BTreeSet<String>,
}

/// Every word of `wanted`, plus those of the items they name, and so on.
fn reach(items: &[Item], mut wanted: BTreeSet<String>) -> BTreeSet<String> {
    loop {
        let before = wanted.len();
        for item in items {
            if item.name.as_ref().is_some_and(|n| wanted.contains(n)) {
                wanted.extend(item.words.clone());
            }
        }
        if wanted.len() == before {
            return wanted;
        }
    }
}

/// Where the items inside `verus! {` start, and the items. `None` if it is not written that way.
fn split(preamble: &str) -> Option<(usize, Vec<Item>)> {
    let mut start = 0;
    for line in preamble.split_inclusive('\n') {
        start += line.len();
        if line.replace(' ', "").trim_end() == "verus!{" {
            break;
        }
    }
    let tokens: Vec<TokenTree> = preamble[start..]
        .parse::<TokenStream>()
        .ok()
        .filter(|t| !t.is_empty())?
        .into_iter()
        .collect();
    let mut items = Vec::new();
    let mut end = start;
    let mut first = 0;
    for (i, token) in tokens.iter().enumerate() {
        let ends = match token {
            TokenTree::Punct(p) => p.as_char() == ';',
            // A `{ }` may also be part of an `ensures`: the item ends if another one follows.
            TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => {
                tokens.get(i + 1).is_none_or(starts_item)
            }
            _ => false,
        };
        if !ends {
            continue;
        }
        let own = &tokens[first..=i];
        let (name, definition) = name(own);
        let mut words = BTreeSet::new();
        identifiers(own.iter().cloned().collect(), &mut words);
        let until = start + token.span().byte_range().end;
        items.push(Item {
            text: end..until,
            name,
            definition,
            words,
        });
        (first, end) = (i + 1, until);
    }
    (first == tokens.len()).then_some((start, items))
}

const MODIFIERS: &[&str] = &[
    "pub", "open", "closed", "uninterp", "spec", "proof", "exec", "axiom", "ghost", "tracked",
];

fn starts_item(token: &TokenTree) -> bool {
    const OTHERS: &[&str] = &[
        "fn",
        "struct",
        "enum",
        "union",
        "const",
        "static",
        "type",
        "use",
        "mod",
        "impl",
        "trait",
        "broadcast",
        "unsafe",
        "extern",
        "global",
        "assume_specification",
        "macro_rules",
    ];
    match token {
        TokenTree::Punct(p) => p.as_char() == '#',
        TokenTree::Ident(i) => {
            let word = i.to_string();
            MODIFIERS.contains(&word.as_str()) || OTHERS.contains(&word.as_str())
        }
        _ => false,
    }
}

/// The name of an item that can be left out, and whether it is a definition.
fn name(tokens: &[TokenTree]) -> (Option<String>, bool) {
    let mut words = tokens.iter().filter_map(|t| match t {
        TokenTree::Ident(i) => Some(i.to_string()),
        _ => None,
    });
    let mut spec = false;
    for word in words.by_ref() {
        match word.as_str() {
            "struct" | "enum" | "type" => return (words.next(), true),
            "fn" => return (words.next(), spec),
            word if MODIFIERS.contains(&word) => spec |= word == "spec",
            _ => break,
        }
    }
    (None, false)
}

fn identifiers(tokens: TokenStream, found: &mut BTreeSet<String>) {
    for token in tokens {
        match token {
            TokenTree::Ident(i) => drop(found.insert(i.to_string())),
            TokenTree::Group(g) => identifiers(g.stream(), found),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    const PREAMBLE: &str = "// About `apart`.
use vstd::prelude::*;

verus! {

broadcast use vstd::seq::group_seq_axioms;

/// A point, not a `Line`.
pub struct Point {
    pub x: Unit,
}

pub enum Unit { Metre, Mile }

pub struct Line(pub Point, pub Point);

/// Uses `long`.
#[verifier::opaque]
pub open spec fn origin(p: Point) -> bool
    recommends ({ let q = p; true }),
{
    p.x is Metre
}

pub open spec fn long(l: Line) -> bool {
    !origin(l.0) && match l.1.x { Unit::Metre => true, _ => false }
}

pub open spec fn apart(n: int) -> bool {
    n > 3
}

pub proof fn lemma_long(l: Line)
    ensures match long(l) { true => true, _ => true },
{
}

pub proof fn lemma_apart()
    ensures apart(4),
{
}

pub proof fn lemma_free()
    ensures true,
{
}

impl Point {}
";

    fn shown(first: &str, second: &str, note: Option<&str>) -> (String, String) {
        let text = format!(
            "{PREAMBLE}
//@piece one
/// Number one.
pub fn one{first}
{{
    //@body
}}
//@piece two
pub fn two{second}
{{
    //@body
}}
//@end
}}
"
        );
        let contract = Contract::parse(Path::new("x.rs"), &text).unwrap();
        let [one, two] = &contract.pieces[..] else {
            panic!()
        };
        let shown = Shown::reached(&contract, two, note, vec![one]);
        let signatures: Vec<String> = shown.signature.iter().map(|p| p.signature()).collect();
        assert_eq!(shown.whole.len() + shown.signature.len(), 1);
        for name in &shown.hidden {
            assert!(!shown.preamble.contains(&format!("fn {name}")), "{name}");
        }
        (shown.hidden.join(" "), signatures.join(" "))
    }

    #[test]
    fn shows_what_the_piece_reaches() {
        // `Point` stays because of the `impl`, and what it needs with it.
        let number = "(n: u64) -> (r: u64) ensures apart(r as int),";
        assert_eq!(
            shown(
                "(\n    p: &Point,\n) -> (r: bool)\n    ensures r == origin(*p),",
                number,
                None
            ),
            ("Line long lemma_long".into(), "".into())
        );
        assert_eq!(
            shown(
                "(n: u64) ensures n == n,",
                "(\n    l: &Line,\n) -> (r: bool)\n    requires long(*l),",
                None
            )
            .0,
            "apart lemma_apart"
        );
        let all = "(l: &Line) requires long(*l), apart(4),";
        assert_eq!(shown(number, all, None).0, "");
    }

    #[test]
    fn other_functions_are_reduced_to_their_signature() {
        let number = "(\n    n: u64,\n) -> (r: u64)\n    ensures apart(r as int),";
        let point = "(p: &Point) requires origin(*p),";
        assert_eq!(
            shown(number, point, None),
            (
                "Line long apart lemma_long lemma_apart".into(),
                "pub fn one( n: u64, ) -> (r: u64)".into()
            )
        );
        // Something else may ask for it.
        for note in ["use one", "remember apart"] {
            assert_eq!(shown(number, point, Some(note)).1, "", "{note}");
        }
    }

    #[test]
    fn what_cannot_be_split_is_shown_whole() {
        for preamble in [
            "fn a() {}\n",
            "verus! {\nfn a() { \"\n",
            "verus! {\nfn a()\n",
            "",
        ] {
            assert!(split(preamble).is_none(), "{preamble}");
        }
    }
}
