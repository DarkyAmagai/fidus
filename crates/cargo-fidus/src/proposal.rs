//! What the AI delivers, and the filter that takes away its ways to cheat.
//!
//! `verus --no-cheating` already rejects `assume`, `admit` and `external_body`, but it lets other
//! things through: `cfg` (different code when verifying and when compiling), loops that never
//! end, locks that wait forever and declaring oneself `trusted`. This filter closes those too.

use std::collections::BTreeSet;

use anyhow::{Result, bail};
use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};
use serde::Serialize;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Proposal {
    pub helpers: String,
    pub body: String,
}

pub enum Answer {
    Proposal(Proposal),
    GiveUp(String),
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Cheat {
    pub at: String,
    pub message: String,
}

/// Attributes that only help the prover. Any other is rejected.
const ATTRIBUTES: &[&str] = &[
    "trigger",
    "auto",
    "doc",
    "verifier::loop_isolation",
    "verifier::spinoff_prover",
    "verifier::nonlinear",
    "verifier::rlimit",
    "verifier::opaque",
    "verifier::inline",
];

const MACROS: &[&str] = &[
    "vec",
    "seq",
    "set",
    "map",
    "calc",
    "assert_seqs_equal",
    "matches",
];

const FORBIDDEN: &[(&str, &str)] = &[
    ("assume", "takes something as true without proving it"),
    ("assume_", "takes something as true without proving it"),
    ("admit", "takes something as true without proving it"),
    ("axiom", "adds an unproved axiom"),
    (
        "assume_specification",
        "makes up the contract of another function",
    ),
    ("global", "adds an assumption about the platform"),
    ("unsafe", "leaves what Verus checks"),
    ("extern", "leaves what Verus checks"),
    ("macro_rules", "can hide code from the filter"),
    ("macro", "can hide code from the filter"),
    ("impl", "can change what the types in the contract mean"),
    ("trait", "can change what the types in the contract mean"),
    ("static", "adds global state"),
    ("mod", "helpers already get their own module"),
    (
        "std",
        "the function must be pure; use only what vstd::prelude brings",
    ),
    (
        "core",
        "the function must be pure; use only what vstd::prelude brings",
    ),
    (
        "alloc",
        "the function must be pure; use only what vstd::prelude brings",
    ),
    ("builtin", "gives direct access to the primitives of Verus"),
    (
        "verus_builtin",
        "gives direct access to the primitives of Verus",
    ),
    ("print_u64", "the function must be pure"),
    ("__call_panic", "panics"),
    ("runtime_assert", "panics if it fails"),
];

/// The only parts of `vstd` that may be used. Locks and threads are out (Verus accepts them even
/// if they wait forever), and so are pointers and anything that touches the system.
const VSTD: &[&str] = &[
    "arithmetic",
    "array",
    "bits",
    "bytes",
    "calc_macro",
    "compute",
    "endian",
    "function",
    "imap",
    "imap_lib",
    "iset",
    "iset_lib",
    "laws_cmp",
    "laws_eq",
    "map",
    "map_lib",
    "math",
    "multiset",
    "multiset_lib",
    "pervasive",
    "prelude",
    "relations",
    "seq",
    "seq_lib",
    "set",
    "set_lib",
    "slice",
    "std_specs",
    "string",
    "utf8",
    "view",
    "wrapping",
];

/// Words after which `!(...)` is a negation and not a macro.
const BEFORE_NEGATION: &[&str] = &[
    "return",
    "if",
    "while",
    "match",
    "in",
    "else",
    "break",
    "implies",
    "invariant",
    "invariant_except_break",
    "ensures",
    "requires",
    "recommends",
    "returns",
    "by",
];

impl Proposal {
    pub fn read(text: &str) -> Result<Answer> {
        const TITLES: [&str; 3] = ["=== helpers", "=== body", "=== give up"];
        let mut sections: [Option<String>; 3] = Default::default();
        let mut current = None;
        for line in text.lines() {
            if let Some(i) = TITLES.iter().position(|t| *t == line.trim_end()) {
                if sections[i].is_some() {
                    bail!("the section `{line}` appears twice");
                }
                sections[i] = Some(String::new());
                current = Some(i);
            } else if let Some(section) = current.and_then(|i: usize| sections[i].as_mut()) {
                // Many AIs wrap the code in ```; once it closes, what follows is just talk.
                if line.trim_start().starts_with("```") {
                    if !section.trim().is_empty() {
                        current = None;
                    }
                    continue;
                }
                section.push_str(line);
                section.push('\n');
            }
        }
        let [helpers, body, give_up] = sections;
        if let Some(reason) = give_up {
            return Ok(Answer::GiveUp(reason.trim().to_string()));
        }
        let Some(body) = body else {
            bail!("missing the section `=== body`")
        };
        Ok(Answer::Proposal(Self {
            helpers: helpers.unwrap_or_default(),
            body,
        }))
    }

    pub fn render(&self) -> String {
        let mut text = String::new();
        if !self.helpers.trim().is_empty() {
            text += &format!("=== helpers\n{}\n", self.helpers.trim_end());
        }
        text + &format!("=== body\n{}\n", self.body.trim_end())
    }

    pub fn words(&self) -> BTreeSet<String> {
        let mut all = words(&self.helpers);
        all.extend(words(&self.body));
        all
    }

    pub fn cheats(&self) -> Vec<Cheat> {
        let mut cheats = Vec::new();
        for (part, text) in [("helpers", &self.helpers), ("body", &self.body)] {
            // Reading it as tokens guarantees that braces are balanced: the proposal cannot
            // escape its hole or leave a comment open.
            match text.parse::<TokenStream>() {
                Ok(tokens) => scan(part, tokens, &mut cheats),
                Err(e) => cheats.push(Cheat {
                    at: format!("{part}:{}", e.span().start().line),
                    message: "cannot be read: there are unclosed braces, quotes or comments".into(),
                }),
            }
        }
        cheats
    }
}

/// The words in a text, comments included: here an extra one is harmless and a missing one is not.
pub fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

fn scan(part: &str, tokens: TokenStream, cheats: &mut Vec<Cheat>) {
    let tokens: Vec<TokenTree> = tokens.into_iter().collect();
    let mut record = |token: &TokenTree, message: String| {
        cheats.push(Cheat {
            at: format!("{part}:{}", token.span().start().line),
            message,
        });
    };
    for (i, token) in tokens.iter().enumerate() {
        match token {
            TokenTree::Punct(p) if p.as_char() == '#' => {
                let skip = usize::from(is_punct(tokens.get(i + 1), '!'));
                if let Some(TokenTree::Group(g)) = tokens.get(i + 1 + skip)
                    && g.delimiter() == Delimiter::Bracket
                {
                    let attribute = path(g.stream());
                    if !ATTRIBUTES.contains(&attribute.as_str()) {
                        record(token, format!("the attribute `{attribute}` is not allowed"));
                    }
                }
            }
            TokenTree::Ident(ident) => {
                let ident = ident.to_string();
                let name = ident.strip_prefix("r#").unwrap_or(&ident);
                if name == "vstd" {
                    // Only `vstd::module`, written in full: no aliases and no `vstd::{...}`.
                    let module = match tokens.get(i + 1..i + 4) {
                        Some(
                            [
                                TokenTree::Punct(a),
                                TokenTree::Punct(b),
                                TokenTree::Ident(m),
                            ],
                        ) if a.as_char() == ':' && b.as_char() == ':' => m.to_string(),
                        _ => String::new(),
                    };
                    if !VSTD.contains(&module.as_str()) {
                        record(
                            token,
                            format!(
                                "the only parts of vstd you may use, with the full path, are: {}",
                                VSTD.join(", ")
                            ),
                        );
                    }
                } else if let Some((_, reason)) = FORBIDDEN.iter().find(|(p, _)| *p == name) {
                    record(token, format!("`{name}` is not allowed: {reason}"));
                } else if is_punct(tokens.get(i + 1), '!')
                    && matches!(tokens.get(i + 2), Some(TokenTree::Group(_)))
                    && !BEFORE_NEGATION.contains(&ident.as_str())
                    && !MACROS.contains(&name)
                {
                    record(token, format!("the macro `{name}!` is not allowed"));
                }
            }
            _ => {}
        }
    }
    for token in tokens {
        if let TokenTree::Group(group) = token {
            scan(part, group.stream(), cheats);
        }
    }
}

fn is_punct(token: Option<&TokenTree>, punct: char) -> bool {
    matches!(token, Some(TokenTree::Punct(p)) if p.as_char() == punct && p.spacing() == Spacing::Alone)
}

/// `verifier::rlimit(20)` -> `verifier::rlimit`.
fn path(tokens: TokenStream) -> String {
    let mut path = String::new();
    let mut need_segment = true;
    for token in tokens {
        match token {
            TokenTree::Ident(i) if need_segment => {
                path += &i.to_string();
                need_segment = false;
            }
            TokenTree::Punct(p) if p.as_char() == ':' => {
                path.push(':');
                need_segment = true;
            }
            _ => break,
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cheats(body: &str) -> Vec<Cheat> {
        Proposal {
            helpers: String::new(),
            body: body.into(),
        }
        .cheats()
    }

    #[test]
    fn lets_honest_code_through() {
        for bueno in [
            "if !(a == b) { return !(c); }",
            "/// note\nlet v = vec![1, 2]; assert(a != b) by (nonlinear_arith);",
            "#[verifier::loop_isolation(false)]\nwhile i < n invariant !(a), i <= n, decreases n - i { i += 1; }",
            "assert forall|n: u8| n < 9 implies !(f(n)) by {}",
            "vstd::seq_lib::lemma_x(); use vstd::multiset::*;",
            "assert forall|i: int| #![trigger f(i)] g(i) by {}\n// assume(false) in a comment",
        ] {
            assert_eq!(cheats(bueno), [], "{bueno}");
        }
    }

    #[test]
    fn cannot_escape_the_hole() {
        for malo in ["} fn other() {", "/* open", "\"open", "r#\"open\""] {
            assert_eq!(cheats(malo).len(), 1, "{malo}");
        }
    }

    #[test]
    fn finds_forbidden_things_even_nested_or_disguised() {
        for malo in [
            "if a { proof { assume(false); } }",
            "r#assume(false);",
            "#![verifier::exec_allows_no_decreases_clause] loop {}",
            "#![verus::trusted] 1",
            "#[cfg(verus_keep_ghost)] { return 7; }",
            "# ! [cfg_attr(x, y)] 1",
            "if cfg!(verus_keep_ghost) { 7 } else { 1 }",
            "std::process::exit(0)",
            "vstd::pervasive::print_u64(1);",
            "include!(\"x\")",
            "vstd::rwlock::RwLock::new(1, Ghost(p));",
            "use vstd::{thread};",
            "use vstd as v;",
            "use vstd::*;",
        ] {
            assert_eq!(cheats(malo).len(), 1, "{malo}: {:?}", cheats(malo));
        }
    }

    #[test]
    fn round_trip_and_giving_up() {
        let p = Proposal {
            helpers: "a\n".into(),
            body: "b\n".into(),
        };
        let Answer::Proposal(q) = Proposal::read(&format!("hello\n{}", p.render())).unwrap() else {
            panic!()
        };
        assert_eq!(p, q);
        assert!(
            matches!(Proposal::read("=== give up\nno way\n").unwrap(), Answer::GiveUp(m) if m == "no way")
        );
        for wrapped in [
            "=== body\n```rust\nb\n```\nDone.",
            "Here:\n```\n=== body\nb\n```\nDone.",
        ] {
            let Answer::Proposal(p) = Proposal::read(wrapped).unwrap() else {
                panic!()
            };
            assert_eq!(p.body, "b\n");
        }
        assert!(Proposal::read("nothing").is_err());
        assert!(Proposal::read("=== body\na\n=== body\nb").is_err());
    }
}
