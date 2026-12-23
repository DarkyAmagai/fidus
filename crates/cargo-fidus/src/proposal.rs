//! What the AI delivers, and the filter that takes away its ways to cheat.
//!
//! `verus --no-cheating` already rejects `assume`, `admit` and `external_body`, but it lets other
//! things through: `cfg` (different code when verifying and when compiling), loops that never
//! end, locks that wait forever and declaring oneself `trusted`. This filter closes those too.

use std::collections::BTreeSet;
use std::ops::Range;

use anyhow::{Result, bail, ensure};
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

/// A change to the previous proposal: `old` has to be in it exactly once.
struct Edit {
    old: String,
    new: String,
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
    (
        "opens_invariant_mask",
        "changes the contract of the function",
    ),
    ("no_unwind_when", "changes the contract of the function"),
    ("extra_dependency", "changes the contract of the function"),
    ("atomic_spec", "changes the contract of the function"),
];

/// The only parts of `vstd` that may be used. Locks and threads are out (Verus accepts them even
/// if they wait forever), and so are pointers and anything that touches the system.
pub const VSTD: &[&str] = &[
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

/// Words that start an item. In Rust, an item is visible in its whole block.
const ITEMS: &[&str] = &[
    "use", "fn", "const", "struct", "enum", "union", "type", "group",
];

/// Clauses that are also functions of Verus: called at the start of a function, they add to its
/// contract.
const CLAUSES: &[&str] = &[
    "requires",
    "recommends",
    "ensures",
    "returns",
    "invariant",
    "invariant_except_break",
    "decreases",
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
    "decreases",
    "when",
    "no_unwind_when",
    "by",
];

/// Keywords that can stand right before a type (and never name a macro).
const TYPE_PREFIX_KEYWORDS: &[&str] = &[
    "as", "box", "const", "dyn", "ghost", "impl", "mut", "pub", "tracked", "where",
];

/// Keywords that cannot end a value expression on the left of `!=`.
const NON_VALUE_KEYWORDS: &[&str] = &[
    "as", "async", "box", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "fn", "for", "ghost", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "static", "struct", "super", "tracked", "trait", "type", "union", "unsafe",
    "use", "where", "while",
];

/// Words that can immediately follow a return or cast type, never the operand of unary `!`.
const AFTER_TYPE_KEYWORDS: &[&str] = &[
    "as",
    "decreases",
    "default_ensures",
    "ensures",
    "no_unwind",
    "no_unwind_when",
    "opens_invariants",
    "recommends",
    "requires",
    "returns",
    "unwind",
    "via",
    "when",
    "where",
];

const HELPERS: &str = "=== helpers";
const BODY: &str = "=== body";
const GIVE_UP: &str = "=== give up";
const REPLACE: &str = "=== replace";
const WITH: &str = "=== with";

/// The sections in the order they came, each with its title.
fn sections(text: &str) -> Vec<(&'static str, String)> {
    let mut sections: Vec<(&str, String)> = Vec::new();
    let mut open = false;
    let mut fenced = false;
    for line in text.lines() {
        let title = [HELPERS, BODY, GIVE_UP, REPLACE, WITH]
            .into_iter()
            .find(|t| *t == line.trim_end());
        let fence = line.trim_start().starts_with("```");
        if let Some(title) = title {
            sections.push((title, String::new()));
            open = true;
        } else if let Some((title, section)) = sections.last_mut().filter(|_| open) {
            // Many AIs wrap the code in ```; once it closes, what follows is just talk.
            if !fence {
                section.push_str(line);
                section.push('\n');
            } else if !section.trim().is_empty() || (*title == WITH && fenced) {
                // Only the text that goes in place of another may be empty.
                open = false;
            }
        }
        fenced ^= fence;
    }
    sections
}

impl Proposal {
    /// With a `previous` proposal, the answer may also be a list of edits to it.
    pub fn read(text: &str, previous: Option<&Self>) -> Result<Answer> {
        let (mut helpers, mut body, mut give_up) = (None, None, None);
        let mut edits = Vec::new();
        let mut sections = sections(text).into_iter().peekable();
        while let Some((title, section)) = sections.next() {
            let whole = match title {
                HELPERS => &mut helpers,
                BODY => &mut body,
                GIVE_UP => &mut give_up,
                REPLACE => {
                    let Some((_, new)) = sections.next_if(|(t, _)| *t == WITH) else {
                        bail!("a `{REPLACE}` has no `{WITH}` right after it");
                    };
                    let trim = |t: &str| t.trim_matches('\n').to_string();
                    edits.push(Edit {
                        old: trim(&section),
                        new: trim(&new),
                    });
                    continue;
                }
                _ => bail!("a `{WITH}` has no `{REPLACE}` right before it"),
            };
            ensure!(whole.is_none(), "the section `{title}` appears twice");
            *whole = Some(section);
        }
        if let Some(reason) = give_up {
            return Ok(Answer::GiveUp(reason.trim().to_string()));
        }
        let helpers = helpers.map(clean_helpers);
        if !edits.is_empty() {
            let Some(previous) = previous else {
                bail!("there is no previous proposal to edit: send `{HELPERS}` and `{BODY}` whole");
            };
            return Ok(Answer::Proposal(previous.edited(&edits, helpers, body)?));
        }
        let (helpers, body) = match (helpers, body, previous) {
            (None, None, _) | (_, None, None) => bail!("missing the section `{BODY}`"),
            (helpers, body, Some(prev)) => (
                helpers.unwrap_or_else(|| prev.helpers.clone()),
                body.unwrap_or_else(|| prev.body.clone()),
            ),
            (helpers, Some(body), None) => (helpers.unwrap_or_default(), body),
        };
        Ok(Answer::Proposal(Self { helpers, body }))
    }

    /// Applies every edit or none. A section that came whole replaces the previous one.
    fn edited(
        &self,
        edits: &[Edit],
        helpers: Option<String>,
        body: Option<String>,
    ) -> Result<Self> {
        let mut problems = Vec::new();
        let mut places: Vec<(usize, Range<usize>, usize)> = Vec::new();
        for (i, Edit { old, .. }) in edits.iter().enumerate() {
            let found: Vec<(usize, Range<usize>, usize)> = [&self.helpers, &self.body]
                .into_iter()
                .enumerate()
                .flat_map(|(part, text)| {
                    (0..text.len())
                        .filter(|at| text.as_bytes()[*at..].starts_with(old.as_bytes()))
                        .map(move |at| (part, at..at + old.len(), i))
                })
                .collect();
            let problem = match found.as_slice() {
                _ if old.trim().is_empty() => "the text to replace is empty".to_string(),
                [] => "this text is not in your previous attempt, copy it exactly".to_string(),
                [(0, ..)] if helpers.is_some() => format!("you also sent `{HELPERS}` whole"),
                [(1, ..)] if body.is_some() => format!("you also sent `{BODY}` whole"),
                [one] => {
                    places.push(one.clone());
                    continue;
                }
                many => format!(
                    "this text appears {} times, include more of what is around it",
                    many.len()
                ),
            };
            problems.push(format!("edit {}: {problem}:\n{old}", i + 1));
        }
        places.sort_by_key(|(part, range, _)| (*part, range.start));
        for pair in places.windows(2) {
            if pair[0].0 == pair[1].0 && pair[0].1.end > pair[1].1.start {
                let (a, b) = (pair[0].2 + 1, pair[1].2 + 1);
                problems.push(format!("edits {a} and {b} change the same text"));
            }
        }
        ensure!(
            problems.is_empty(),
            "none of the edits were applied:\n{}",
            problems.join("\n")
        );
        let mut parts = [self.helpers.clone(), self.body.clone()];
        // From the end, so the places still to come do not move.
        for (part, range, i) in places.into_iter().rev() {
            parts[part].replace_range(range, &edits[i].new);
        }
        let [old_helpers, old_body] = parts;
        Ok(Self {
            helpers: helpers.unwrap_or(old_helpers),
            body: body.unwrap_or(old_body),
        })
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
                Ok(tokens) => {
                    let place = Place {
                        part,
                        in_contract_block: part == "body",
                        in_arguments: false,
                        in_path: false,
                        in_visibility: false,
                    };
                    scan(place, tokens, &mut cheats);
                }
                Err(e) => cheats.push(Cheat {
                    at: format!("{part}:{}", e.span().start().line),
                    message: format!(
                        "cannot be read: a bracket, quote or comment does not match from here: {}",
                        line_of(text, e.span().start().line)
                    ),
                }),
            }
        }
        cheats
    }
}

/// Treats an empty or placeholder `=== helpers` section (such as `(none)` or `// none`) as empty.
fn clean_helpers(text: String) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let inner = if trimmed.starts_with("//") {
        trimmed.trim_start_matches('/')
    } else if let Some(block) = trimmed
        .strip_prefix("/*")
        .and_then(|s| s.strip_suffix("*/"))
    {
        block
    } else {
        trimmed
    }
    .trim();
    let inner = inner
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(inner)
        .trim()
        .trim_end_matches('.');
    if matches!(
        inner.to_ascii_lowercase().as_str(),
        "" | "none" | "n/a" | "no helpers" | "none needed" | "empty" | "-"
    ) {
        String::new()
    } else {
        text
    }
}

fn line_of(text: &str, line: usize) -> &str {
    text.lines().nth(line - 1).unwrap_or("").trim()
}

/// The words in a text, comments included: here an extra one is harmless and a missing one is not.
pub fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

/// Names of top-level `pub` functions declared in `helpers` that are visible from its parent
/// module (`pub`, `pub(super)`, `pub(crate)`).
pub fn pub_fns(helpers: &str) -> Vec<String> {
    const ITEM_STARTERS: &[&str] = &[
        "pub",
        "open",
        "closed",
        "uninterp",
        "spec",
        "proof",
        "exec",
        "axiom",
        "ghost",
        "tracked",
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
    const FN_MODIFIERS: &[&str] = &[
        "open",
        "closed",
        "uninterp",
        "spec",
        "proof",
        "exec",
        "broadcast",
        "const",
        "tracked",
        "ghost",
    ];
    let starts_item = |t: &TokenTree| match t {
        TokenTree::Punct(p) => p.as_char() == '#',
        TokenTree::Ident(i) => ITEM_STARTERS.contains(&i.to_string().as_str()),
        _ => false,
    };
    let Ok(stream) = helpers.parse::<TokenStream>() else {
        return Vec::new();
    };
    let tokens: Vec<TokenTree> = stream.into_iter().collect();
    let mut names = Vec::new();
    let mut first = 0;
    for (i, token) in tokens.iter().enumerate() {
        let ends = match token {
            TokenTree::Punct(p) => p.as_char() == ';',
            TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => {
                tokens.get(i + 1).is_none_or(starts_item)
            }
            _ => false,
        };
        if !ends {
            continue;
        }
        let item = &tokens[first..=i];
        first = i + 1;

        let mut j = 0;
        while let Some([TokenTree::Punct(hash), TokenTree::Group(bracket)]) = item.get(j..j + 2)
            && hash.as_char() == '#'
            && bracket.delimiter() == Delimiter::Bracket
        {
            j += 2;
        }
        if !matches!(item.get(j), Some(TokenTree::Ident(w)) if *w == "pub") {
            continue;
        }
        j += 1;
        if let Some(TokenTree::Group(g)) = item.get(j)
            && g.delimiter() == Delimiter::Parenthesis
        {
            let vis: Vec<TokenTree> = g.stream().into_iter().collect();
            let visible =
                matches!(vis.as_slice(), [TokenTree::Ident(w)] if *w == "super" || *w == "crate");
            if !visible {
                continue;
            }
            j += 1;
        }
        while let Some(TokenTree::Ident(w)) = item.get(j)
            && FN_MODIFIERS.contains(&w.to_string().as_str())
        {
            let is_open = *w == "open";
            j += 1;
            if is_open
                && let Some(TokenTree::Group(g)) = item.get(j)
                && g.delimiter() == Delimiter::Parenthesis
            {
                j += 1;
            }
        }
        if matches!(item.get(j), Some(TokenTree::Ident(w)) if *w == "fn")
            && let Some(TokenTree::Ident(name)) = item.get(j + 1)
        {
            let name = name.to_string();
            if !name.starts_with("r#") && !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

/// Where the tokens being read are.
#[derive(Clone, Copy)]
struct Place<'a> {
    part: &'a str,
    /// Directly in the body. `verus!` puts the clauses of the contract in that same block.
    in_contract_block: bool,
    /// Inside some parentheses or square brackets, at any depth.
    in_arguments: bool,
    /// Inside the braces of a path, as in `use super::{a, b};`.
    in_path: bool,
    /// Inside the parentheses of `pub(...)` or `open(...)`.
    in_visibility: bool,
}

fn scan(place: Place, tokens: TokenStream, cheats: &mut Vec<Cheat>) {
    let tokens: Vec<TokenTree> = tokens.into_iter().collect();
    let mut record = |token: &TokenTree, message: String| {
        cheats.push(Cheat {
            at: format!("{}:{}", place.part, token.span().start().line),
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
                } else {
                    // rustc reads `k#use` as the word `use`.
                    record(token, "a `#` can only start an attribute".to_string());
                }
            }
            // In `'r"..."` rustc reads the label `'r` and a string; proc_macro2 reads a quote and a
            // raw string, which may end somewhere else. From there on they see different code.
            TokenTree::Punct(p) if p.as_char() == '\'' => {
                if !matches!(tokens.get(i + 1), Some(TokenTree::Ident(l)) if !l.to_string().starts_with("r#"))
                {
                    record(
                        token,
                        "a label or a lifetime has to be a plain name followed by a space, such as \
                         `'outer: loop` or `break 'outer 1`"
                            .to_string(),
                    );
                }
            }
            // Verus gives every type a value in ghost code, also `!`, and then takes what follows for
            // unreachable (verus#3787). A `!` is the only way to name that type.
            TokenTree::Punct(p) if p.as_char() == '!' && is_never(&tokens, i) => {
                record(
                    token,
                    "the type `!` is not allowed: in ghost code it proves anything. For code that is \
                     never reached, prove `false` there"
                        .to_string(),
                );
            }
            // rustc takes some letters for others: for it, the Kelvin sign is a `K`.
            TokenTree::Ident(ident) if !ident.to_string().is_ascii() => {
                record(
                    token,
                    format!("the name `{ident}` may only have ASCII letters"),
                );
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
                } else if is_macro_bang(&tokens, i + 1) && !MACROS.contains(&name) {
                    record(token, format!("the macro `{name}!` is not allowed"));
                } else if place.in_contract_block && starts_item(&tokens, i, name) {
                    record(
                        token,
                        format!(
                            "`{name}` directly in the body can change what the names in the \
                             contract mean. Write the full path, such as `vstd::math::max(a, b)`, \
                             put the `use` inside the `proof {{ }}` that needs it, or move the item \
                             to `{HELPERS}`"
                        ),
                    );
                } else if ["crate", "super"].contains(&name)
                    // `pub(crate)` only says who can see it.
                    && !(place.in_visibility && tokens.len() == 1)
                    && (name == "crate" || !leads_to_contract(place, &tokens, i))
                {
                    record(
                        token,
                        format!(
                            "`{name}` is not allowed here: the code is compiled in another crate, \
                             where that path can be something else. What the contract defines is \
                             used by its name alone, and only the helpers can also write \
                             `super::name`"
                        ),
                    );
                } else if place.in_arguments && ["break", "continue"].contains(&name) {
                    // rustc forgets that the other arguments are borrowed (rust#160598), and Verus
                    // trusts it. Leaving with `return` or `?` does not have that problem.
                    record(
                        token,
                        format!(
                            "`{name}` is not allowed inside parentheses or square brackets. Work out \
                             the value first: `let x = match y {{ Some(z) => z, None => {name} }};` \
                             and then `f(a, x)`"
                        ),
                    );
                } else if CLAUSES.contains(&name) && !is_clause(&tokens, i) {
                    record(
                        token,
                        format!(
                            "`{name}` is not allowed as a function: it can change the contract. As \
                             a clause it goes before a block, with a comma after the previous clause"
                        ),
                    );
                }
            }
            _ => {}
        }
    }
    for (i, token) in tokens.iter().enumerate() {
        if let TokenTree::Group(group) = token {
            let inside = Place {
                in_contract_block: false,
                in_arguments: place.in_arguments || group.delimiter() != Delimiter::Brace,
                in_path: place.in_path || after_path_separator(&tokens, i),
                in_visibility: i > 0
                    && matches!(&tokens[i - 1], TokenTree::Ident(w) if *w == "pub" || *w == "open"),
                ..place
            };
            scan(inside, group.stream(), cheats);
        }
    }
}

/// Whether the `!` at `i` is the never type rather than an inner attribute `#![...]`, a macro
/// invocation `name!(...)`, an inequality `lhs != rhs`, or a unary negation `!expr`.
/// Anything in a type or ambiguous position is treated as `!`.
fn is_never(tokens: &[TokenTree], i: usize) -> bool {
    let before = i.checked_sub(1).map(|j| &tokens[j]);
    let next = tokens.get(i + 1);

    // Inner attribute: `#![...]` or `# ! [...]`.
    if is_punct_char(before, '#') && is_group(next, Delimiter::Bracket) {
        return false;
    }

    // Macro invocation: `name!(...)`. Disallowed macro names are rejected by `scan`.
    if is_macro_bang(tokens, i) {
        return false;
    }

    // Inequality: `lhs != rhs`.
    if is_punct_char(next, '=') {
        let joint = is_joint(tokens.get(i));
        let has_rhs = tokens.get(i + 2).is_some();
        return !(joint && has_rhs && can_end_value(tokens, i));
    }

    // Unary prefix negation: `!expr`.
    !(can_precede_negation(tokens, i) && can_start_negated_expr(tokens, i))
}

/// Whether the `!` at `i` opens a macro invocation `name!(...)`, and not a negation after a
/// keyword, a lifetime `'a ! { ... }`, or a type modifier `&mut ! { ... }`.
fn is_macro_bang(tokens: &[TokenTree], i: usize) -> bool {
    let Some(TokenTree::Ident(ident)) = i.checked_sub(1).map(|j| &tokens[j]) else {
        return false;
    };
    let is_lifetime = i >= 2 && is_punct_char(tokens.get(i - 2), '\'');
    let word = ident.to_string();
    !is_lifetime
        && is_punct(tokens.get(i), '!')
        && matches!(tokens.get(i + 1), Some(TokenTree::Group(_)))
        && !BEFORE_NEGATION.contains(&word.as_str())
        && !TYPE_PREFIX_KEYWORDS.contains(&word.as_str())
}

/// Whether the token right before `i` can end a value expression (the left side of `!=`).
fn can_end_value(tokens: &[TokenTree], i: usize) -> bool {
    let Some(before) = i.checked_sub(1).map(|j| &tokens[j]) else {
        return false;
    };
    let before2 = i.checked_sub(2).map(|j| &tokens[j]);
    match before {
        TokenTree::Literal(_) => true,
        TokenTree::Group(g) => {
            !(g.delimiter() == Delimiter::Bracket && is_attribute_bracket(tokens, i - 1))
        }
        TokenTree::Punct(p) => matches!(p.as_char(), '@' | '?'),
        TokenTree::Ident(ident) => {
            !is_punct_char(before2, '\'')
                && !NON_VALUE_KEYWORDS.contains(&ident.to_string().as_str())
        }
    }
}

/// Whether the token before `i` can precede unary `!expr`, and `!` does not sit inside a type
/// introduced by `->`, `as`, `where` or `pub` (even behind `&`, `*`, `'a`, `mut`, `const`, ...).
fn can_precede_negation(tokens: &[TokenTree], i: usize) -> bool {
    if after_type_introducer(tokens, i) {
        return false;
    }
    let Some(before) = i.checked_sub(1).map(|j| &tokens[j]) else {
        return true;
    };
    let before2 = i.checked_sub(2).map(|j| &tokens[j]);
    match before {
        TokenTree::Ident(word) => {
            !is_punct_char(before2, '\'') && BEFORE_NEGATION.contains(&word.to_string().as_str())
        }
        TokenTree::Group(g) => match g.delimiter() {
            Delimiter::Brace => true,
            Delimiter::Bracket => is_attribute_bracket(tokens, i - 1),
            Delimiter::Parenthesis | Delimiter::None => false,
        },
        TokenTree::Punct(p) => match p.as_char() {
            ';' | ',' | '=' | '<' | '|' | '!' | '+' | '-' | '*' | '/' | '%' | '^' | '&' => true,
            // Struct field `S { a: !b }`, not `::!`.
            ':' => !is_punct_char(before2, ':'),
            // Range `0..!n`, not `.!`.
            '.' => is_punct_char(before2, '.') && is_joint(before2),
            // `=>`, `==>`, `<==>`, `>>`, `>`, never `->`.
            '>' => !(is_punct_char(before2, '-') && is_joint(before2)),
            _ => false,
        },
        TokenTree::Literal(_) => false,
    }
}

/// Whether the token right after `i` can start the operand of unary `!expr`.
fn can_start_negated_expr(tokens: &[TokenTree], i: usize) -> bool {
    match tokens.get(i + 1) {
        Some(TokenTree::Ident(word)) => !AFTER_TYPE_KEYWORDS.contains(&word.to_string().as_str()),
        Some(TokenTree::Literal(_)) | Some(TokenTree::Group(_)) => true,
        Some(TokenTree::Punct(p)) => {
            "!*&-<".contains(p.as_char())
                || (p.as_char() == ':'
                    && p.spacing() == Spacing::Joint
                    && is_punct_char(tokens.get(i + 2), ':'))
        }
        None => false,
    }
}

/// Walks back over reference, pointer and mode modifiers (`&`, `*`, `'a`, `mut`, `const`,
/// `tracked`, `ghost`, `dyn`, `impl`) to detect `-> T`, `as T`, `where T` and `pub T`.
fn after_type_introducer(tokens: &[TokenTree], i: usize) -> bool {
    let mut k = i;
    while k > 0 {
        match &tokens[k - 1] {
            TokenTree::Punct(p) if matches!(p.as_char(), '&' | '*') => k -= 1,
            TokenTree::Ident(_) if k >= 2 && is_punct_char(tokens.get(k - 2), '\'') => k -= 2,
            TokenTree::Ident(w)
                if matches!(
                    w.to_string().as_str(),
                    "mut" | "const" | "tracked" | "ghost" | "dyn" | "impl"
                ) =>
            {
                k -= 1;
            }
            _ => break,
        }
    }
    let Some(prev) = k.checked_sub(1).map(|j| &tokens[j]) else {
        return false;
    };
    let prev2 = k.checked_sub(2).map(|j| &tokens[j]);
    let after_arrow =
        is_punct_char(Some(prev), '>') && is_punct_char(prev2, '-') && is_joint(prev2);
    let after_keyword = matches!(
        prev,
        TokenTree::Ident(w) if matches!(w.to_string().as_str(), "as" | "where" | "pub")
    );
    after_arrow || after_keyword
}

/// Whether the bracket group at `j` belongs to `#[...]` or `#![...]`.
fn is_attribute_bracket(tokens: &[TokenTree], j: usize) -> bool {
    let before = j.checked_sub(1).map(|k| &tokens[k]);
    is_punct_char(before, '#')
        || (is_punct_char(before, '!') && j >= 2 && is_punct_char(tokens.get(j - 2), '#'))
}

fn is_punct_char(token: Option<&TokenTree>, punct: char) -> bool {
    matches!(token, Some(TokenTree::Punct(p)) if p.as_char() == punct)
}

fn is_joint(token: Option<&TokenTree>) -> bool {
    matches!(token, Some(TokenTree::Punct(p)) if p.spacing() == Spacing::Joint)
}

fn is_group(token: Option<&TokenTree>, delimiter: Delimiter) -> bool {
    matches!(token, Some(TokenTree::Group(g)) if g.delimiter() == delimiter)
}

fn starts_item(tokens: &[TokenTree], i: usize, name: &str) -> bool {
    let is_ident = |i: usize| matches!(tokens.get(i), Some(TokenTree::Ident(_)));
    let after_broadcast =
        i > 0 && matches!(&tokens[i - 1], TokenTree::Ident(b) if *b == "broadcast");
    ITEMS.contains(&name)
        && match name {
            // `broadcast use` turns lemmas on and brings no names.
            "use" => !after_broadcast,
            "group" => after_broadcast,
            // Otherwise it is the method of a set.
            "union" => is_ident(i + 1),
            _ => true,
        }
}

/// Whether the word at `i` is a clause, as in `invariant (a) < b`, and not a call to the function
/// of the same name, as in `requires(false);`, nor a way to give that function another name.
fn is_clause(tokens: &[TokenTree], i: usize) -> bool {
    let punct = |token: Option<&TokenTree>, options: &str| matches!(token, Some(TokenTree::Punct(p)) if options.contains(p.as_char()));
    let group = |token: Option<&TokenTree>, delimiter: Delimiter| matches!(token, Some(TokenTree::Group(g)) if g.delimiter() == delimiter);
    let before = |n: usize| i.checked_sub(n).map(|i| &tokens[i]);
    let after = |n: usize| tokens.get(i + n);

    let starts_statement = before(1).is_none()
        || punct(before(1), ";:")
        || (group(before(1), Delimiter::Bracket) && punct(before(2), "#!"))
        || (group(before(1), Delimiter::Brace) && group(after(1), Delimiter::Parenthesis));
    let ends = |token: Option<&TokenTree>| token.is_none() || punct(token, ";");
    let is_call = group(after(1), Delimiter::Parenthesis) && ends(after(2));
    let is_name = ends(after(1))
        || punct(after(1), ",:")
        || matches!(after(1), Some(TokenTree::Ident(a)) if *a == "as");
    !starts_statement && !is_call && !is_name
}

fn is_colon(token: &TokenTree) -> bool {
    matches!(token, TokenTree::Punct(p) if p.as_char() == ':')
}

/// Whether what is at `i` comes after `::`, and not after the `:` of a type or a label.
fn after_path_separator(tokens: &[TokenTree], i: usize) -> bool {
    i > 1 && is_colon(&tokens[i - 1]) && is_colon(&tokens[i - 2])
}

/// `super::name` in the helpers, with a single `super`: their parent is the contract.
fn leads_to_contract(place: Place, tokens: &[TokenTree], i: usize) -> bool {
    place.part == "helpers"
        && !place.in_path
        && !after_path_separator(tokens, i)
        && tokens.get(i + 1).is_some_and(is_colon)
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
            "vstd::seq_lib::lemma_x(); proof { use vstd::multiset::*; }",
            "assert forall|i: int| #![trigger f(i)] g(i) by {}\n// assume(false) in a comment",
            "let a = s.union(t); let group = 1; broadcast use vstd::set::group_set_lemmas;",
            "proof { use vstd::math::*; } let f = |x: u8| -> (r: u8) requires x < 9 ensures (r) == x { x };",
            "while (i < n) invariant_except_break (i as int) <= n, ensures (i) == n, decreases (n - i) as nat { }",
            "loop invariant a[i], decreases (n - i), { } assert(a) by (nonlinear_arith) requires (b), {}",
            "if !a && !!b || !*c || !-d < e || !<T as A>::f() || !::a() || !a.b() || !{ c } { }",
            "assert(s@ != t@); assert(v[0] != 1 && 2 != a && f()? != b && a as u8 != b);",
            "assert(a ==> !(b)); let c = !d; #![trigger f(a)] g(!a, !(b), [!c]); S { a: !b }",
            "while (a) { if (b) { break; } let x = match f(c) { Some(x) => x, None => continue }; g(x, d?); }",
            "f(match a { Some(x) => x, None => return None });",
            "'outer: loop { let c: &'a str = \"it's\"; if d == 'r' { break 'outer; } }",
            "let p = &!a; let q = &&!b; let r = &!(a && b); let m = a & !b; let n = a && !{ c };",
            "let x = *p != 0; let y = arr[0] != 1; let z = !0u8; let s = seq![1, 2];",
            "proof { assert(!a); } !b",
            "assert forall|i: int| #![trigger f(i)] !g(i) by {}",
            "let b = !matches!(x, Some(_)); let r = match x { 0 => &!a, _ => &a };",
            "let r = S { a: &!b }; let u = 0..!n; let v = 0..=!n;",
            "let ok = a != !b && !a != b && (!a) != b && true != false && self != other;",
        ] {
            assert_eq!(cheats(bueno), [], "{bueno}");
        }
    }

    #[test]
    fn cannot_escape_the_hole() {
        for malo in ["} fn other() {", "/* open", "\"open", "r#\"open\""] {
            assert_eq!(cheats(malo).len(), 1, "{malo}");
        }
        let [unmatched] = &cheats("let a = 1;\n  f((a)) );\nb")[..] else {
            panic!()
        };
        assert_eq!(unmatched.at, "body:2");
        assert!(unmatched.message.ends_with(": f((a)) );"), "{unmatched:?}");
    }

    /// A text that rustc splits in another way than the filter can hide anything.
    #[test]
    fn rejects_what_rustc_would_read_differently() {
        for malo in [
            r#"'r: { break 'r"" }"#,
            r##"'r: { break 'r#""# }"##,
            r#"'b: { break 'b"" }"#,
            r#"'br: { break 'br"" }"#,
            r#"'c: { break 'c"" }"#,
            r##"'cr: { break 'cr#""# }"##,
            "'r#a: { }",
            "'\u{212a}: { }",
            "let \u{212a} = 1;",
            "proof { k#use vstd::math::max; }",
        ] {
            assert_eq!(cheats(malo).len(), 1, "{malo}: {:?}", cheats(malo));
        }
    }

    #[test]
    fn the_body_cannot_reach_the_contract() {
        for malo in [
            "let a = 1; use vstd::math::*; a",
            "fn f() {}",
            "const A: u8 = 1;",
            "struct A;",
            "enum A { B }",
            "union A { b: u8 }",
            "type A = u8;",
            "broadcast group a { }",
            "requires(false);",
            "requires([false]);",
            "(requires)(false);",
            "requires::<bool>(false);",
            "requires(false) as ();",
            "self::requires(false);",
            "{ requires(false); }",
            "'a: { requires(false); }",
            "let a = 1; ensures(|r: u8| true);",
            "#[verifier::spinoff_prover] requires(false);",
            "#![verifier::spinoff_prover] requires(false);",
            "if a { } requires(false);",
            "opens_invariant_mask(inv_mask_none());",
            "no_unwind_when(false);",
            "extra_dependency(f);",
            "atomic_spec(false);",
            "vstd::prelude::no_unwind_when(false);",
            "r#atomic_spec(false);",
        ] {
            assert_eq!(cheats(malo).len(), 1, "{malo}: {:?}", cheats(malo));
        }
        // In the helpers, items are what is expected, but not another name for a clause.
        for (helpers, count) in [
            (
                "use vstd::math::*; pub fn f(a: u8) requires (a) < 3, ensures true { }",
                0,
            ),
            ("pub fn f(a: u8) no_unwind when a > 0 { }", 0),
            ("pub use vstd::prelude::requires as q;", 1),
            ("pub use vstd::prelude::{max, requires as q};", 1),
            ("pub use vstd::prelude::{requires};", 1),
            ("pub use vstd::prelude::opens_invariant_mask as q;", 1),
            ("pub use vstd::prelude::no_unwind_when as q;", 1),
            ("pub use vstd::prelude::extra_dependency as q;", 1),
            ("pub use vstd::prelude::atomic_spec as q;", 1),
        ] {
            let proposal = Proposal {
                helpers: helpers.into(),
                body: String::new(),
            };
            assert_eq!(proposal.cheats().len(), count, "{helpers}");
        }
    }

    #[test]
    fn a_path_may_only_lead_to_the_contract() {
        for (helpers, count) in [
            ("use super::*; use super::{a, b}; use super::a as c;", 0),
            (
                "fn f(e: super::E) -> u8 { 'a: { super::g(S { a: super::h() }) } }",
                0,
            ),
            ("pub(crate) fn f() { super::g(); self::f(); }", 0),
            (
                "pub(super) open(crate) spec fn f() -> bool { super::g() }",
                0,
            ),
            ("use crate::contract::a;", 1),
            ("use crate as c;", 1),
            ("use {crate::contract::a};", 1),
            ("fn f() { super::super::contract::a() }", 1),
            ("use self::super::super::contract::a;", 2),
            ("use super::{super::contract::a};", 1),
            ("use super::{b, {super::contract::a}};", 1),
            ("use super as s;", 1),
            ("pub(in super::super) fn f() {}", 1),
            ("pub(in crate::contract) fn f() {}", 1),
        ] {
            let proposal = Proposal {
                helpers: helpers.into(),
                body: String::new(),
            };
            let cheats = proposal.cheats();
            assert_eq!(cheats.len(), count, "{helpers}: {cheats:?}");
        }
        for malo in [
            "super::contract::a()",
            "crate::contract::a()",
            "f(super::a())",
        ] {
            assert_eq!(cheats(malo).len(), 1, "{malo}");
        }
        assert_eq!(cheats("self::a()"), []);
    }

    #[test]
    fn finds_the_never_type_however_it_is_written() {
        for malo in [
            "arbitrary::<!>();",
            "arbitrary::<(!, u8)>();",
            "arbitrary::<(u8, !)>();",
            "arbitrary::<[!; 3]>();",
            "arbitrary::<&'a !>();",
            "arbitrary::<spec_fn() -> !>();",
            "let x: ! = arbitrary();",
            "let x: != arbitrary();",
            "let x: !;",
            "let f = |x: !| true;",
            "let f: spec_fn() -> ! = arbitrary();",
            "let f = || -> ! { loop { } };",
            "a as !;",
            "a as ! == b;",
            "<! as A>::f();",
            "proof { fn f() -> ! requires false { } }",
            "proof { fn f() -> (r: !) { } }",
            "proof { type A = !; }",
            "proof { type A =! where; }",
            "proof { fn f<T>() where !: A { } }",
            "proof { struct A { b: ! } }",
            "proof { struct A(!); }",
            "proof { struct A(pub !); }",
            "proof { struct A(pub(crate) !); }",
            "proof { let f = |u: &()| -> &! { arbitrary() }; if true { *f(&()); } }",
            "proof { let f = |u: &()| -> &&! { arbitrary() }; }",
            "proof { let f = |u: &()| -> &mut ! { arbitrary() }; }",
            "proof { let f = |u: &()| -> *const ! { arbitrary() }; }",
            "proof { let f = |u: &()| -> *mut ! { arbitrary() }; }",
            "proof { fn f<'a>(u: &()) -> &'a ! recommends true { arbitrary() } }",
            "proof { fn f<'a>(u: &()) -> &'a ! { arbitrary() } }",
            "proof { fn f<'vec>(u: &()) -> &'vec ! { arbitrary() } }",
            "proof { fn f<'by>(u: &()) -> &'by ! { arbitrary() } }",
            "proof { fn f(u: &()) -> &! recommends true { arbitrary() } }",
            "proof { fn f(u: &()) -> &! requires true { arbitrary() } }",
            "proof { fn f(u: &()) -> &! ensures true { arbitrary() } }",
            "proof { fn f(u: &()) -> &! decreases 0int { arbitrary() } }",
            "proof { fn f(u: &()) -> &! opens_invariants none { arbitrary() } }",
            "proof { fn f(u: &()) -> &! no_unwind { arbitrary() } }",
            "proof { fn f(u: &()) -> &! via g { arbitrary() } }",
            "proof { fn f(u: &()) -> *const ! recommends true { arbitrary() } }",
            "proof { fn f(u: &()) -> *mut ! { arbitrary() } }",
            "proof { fn f(u: &()) -> &mut ! { arbitrary() } }",
            "proof { fn f(u: &()) -> &mut ! opens_invariants none { arbitrary() } }",
            "proof { fn f() -> tracked ! { arbitrary() } }",
            "proof { fn f() -> tracked ! ensures false { arbitrary() } }",
            "proof { fn f() -> ghost ! { arbitrary() } }",
            "proof { fn f<'a>(u: &()) -> &'a &! { arbitrary() } }",
            "proof { fn f(u: &()) -> &! where (): Sized { arbitrary() } }",
            "proof { let x: &'a != arbitrary(); }",
            "proof { let x: &'_ != arbitrary(); }",
            "proof { let x: &'a mut != arbitrary(); }",
            "proof { let x: &mut != arbitrary(); }",
            "proof { let x: &!= arbitrary(); }",
            "proof { let x: &&!= arbitrary(); }",
            "proof { let x: *const != arbitrary(); }",
            "proof { let x: *mut != arbitrary(); }",
            "let x: (!,) = arbitrary();",
            "let x: &[!] = arbitrary();",
            "let x: [!; 1] = arbitrary();",
            "let x: Option<!> = arbitrary();",
            "let x: Result<u64, !> = arbitrary();",
            "let f = |_: !| true;",
            "let f = || -> &! { arbitrary() };",
            "proof { a as *const !; }",
            "proof { a as *const ! < p; }",
            "a as *mut !;",
            "a as &!;",
            "a as &'a !;",
        ] {
            let found = cheats(malo);
            assert_eq!(found.len(), 1, "{malo}: {found:?}");
            assert!(found[0].message.contains("type `!`"), "{malo}: {found:?}");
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
            "assert!(a == b);",
            "std::process::exit(0)",
            "vstd::pervasive::print_u64(1);",
            "include!(\"x\")",
            "vstd::rwlock::RwLock::new(1, Ghost(p));",
            "'b: { f(a, if c { 1 } else { break 'b }); }",
            "loop { a.f({ g(); { continue; } }); }",
            "loop { let a = [&mut b, break]; }",
            "proof { use vstd::{thread}; }",
            "proof { use vstd as v; }",
            "proof { use vstd::*; }",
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
        let Answer::Proposal(q) = Proposal::read(&format!("hello\n{}", p.render()), None).unwrap()
        else {
            panic!()
        };
        assert_eq!(p, q);
        assert!(
            matches!(Proposal::read("=== give up\nno way\n", None).unwrap(), Answer::GiveUp(m) if m == "no way")
        );
        for wrapped in [
            "=== body\n```rust\nb\n```\nDone.",
            "Here:\n```\n=== body\nb\n```\nDone.",
        ] {
            let Answer::Proposal(p) = Proposal::read(wrapped, None).unwrap() else {
                panic!()
            };
            assert_eq!(p.body, "b\n");
        }
        assert!(Proposal::read("nothing", None).is_err());
        assert!(Proposal::read("=== body\na\n=== body\nb", None).is_err());
    }

    fn edit(answer: &str) -> Result<Proposal> {
        let previous = Proposal {
            helpers: "one\ntwo\n".into(),
            body: "  let a = 1;\n  let b = 1;\n  á\n".into(),
        };
        match Proposal::read(answer, Some(&previous))? {
            Answer::Proposal(p) => Ok(p),
            Answer::GiveUp(_) => panic!(),
        }
    }

    #[test]
    fn edits_change_only_what_they_name() {
        let p = edit(
            "=== replace\nlet b = 1;\n=== with\nlet b = 2;\nlet c = 3;\n\n\
             === replace\none\n=== with\nthree\n",
        )
        .unwrap();
        assert_eq!(p.helpers, "three\ntwo\n");
        assert_eq!(p.body, "  let a = 1;\n  let b = 2;\nlet c = 3;\n  á\n");
        // Taking something out, however it is wrapped.
        for answer in [
            "=== replace\ntwo\n=== with\n",
            "=== replace\n```\ntwo\n```\n=== with\n```\n```\nDone.",
            "```\n=== replace\ntwo\n=== with\n```\nDone.",
        ] {
            assert_eq!(edit(answer).unwrap().helpers, "one\n\n", "{answer}");
        }
        // A section sent whole, and edits to the other one.
        let p = edit("=== helpers\nnew\n=== replace\na = 1\n=== with\na = 5\n").unwrap();
        assert_eq!(p.helpers, "new\n");
        assert!(p.body.contains("a = 5") && p.body.contains("b = 1"));
        // Sending only one section keeps the other from the previous attempt.
        let p = edit("=== body\nx\n").unwrap();
        assert_eq!(p.helpers, "one\ntwo\n");
        assert_eq!(p.body, "x\n");
        let p = edit("=== helpers\nonly_helpers\n").unwrap();
        assert_eq!(p.helpers, "only_helpers\n");
        assert_eq!(p.body, "  let a = 1;\n  let b = 1;\n  á\n");
        // Explicitly sending an empty `=== helpers` clears it.
        assert_eq!(
            edit("=== helpers\n=== body\nx\n").unwrap().render(),
            "=== body\nx\n"
        );
        assert_eq!(edit("=== helpers\n").unwrap().helpers, "");
        // Trivial placeholder markers in `=== helpers` count as empty.
        for marker in [
            "(none)",
            "none",
            "None",
            "// none",
            "// (none)",
            "/* none */",
            "N/A",
            "(no helpers)",
        ] {
            let Answer::Proposal(fresh) =
                Proposal::read(&format!("=== helpers\n{marker}\n=== body\nx\n"), None).unwrap()
            else {
                panic!()
            };
            assert_eq!(fresh.helpers, "", "fresh: {marker}");
            let cleared = edit(&format!("=== helpers\n{marker}\n=== body\nx\n")).unwrap();
            assert_eq!(cleared.helpers, "", "cleared: {marker}");
        }
        // Without any section or edit, still fails even with a previous attempt.
        assert!(edit("nothing here").is_err());
    }

    #[test]
    fn edits_that_do_not_fit_say_why() {
        for (answer, reason) in [
            (
                "=== replace\nthree\n=== with\nx",
                "edit 1: this text is not in",
            ),
            ("=== replace\n= 1;\n=== with\nx", "appears 2 times"),
            ("=== replace\n\n=== with\nx", "is empty"),
            ("=== replace\none\n", "no `=== with`"),
            ("=== with\none\n", "no `=== replace`"),
            (
                "=== replace\none\ntwo\n=== with\nx\n=== replace\ntwo\n=== with\ny",
                "edits 1 and 2 change the same text",
            ),
            (
                "=== replace\none\n=== with\nx\n=== replace\nzzz\n=== with\ny",
                "none of the edits were applied:\nedit 2",
            ),
            (
                "=== helpers\nx\n=== replace\none\n=== with\ny",
                "you also sent `=== helpers` whole",
            ),
        ] {
            let error = edit(answer).unwrap_err().to_string();
            assert!(error.contains(reason), "{answer}\n{error}");
        }
        assert!(Proposal::read("=== replace\na\n=== with\nb", None).is_err());
    }

    #[test]
    fn extracts_only_top_level_public_helper_functions() {
        let helpers = "
/// doc
#[verifier::rlimit(20)]
pub open spec fn sp(x: int) -> bool { x > 0 }
pub closed spec fn cl(x: int) -> bool { x > 0 }
pub uninterp spec fn un(x: int) -> int;
pub proof fn lem() ensures match 1int { 1 => true, _ => false }, {
    pub fn nested() {}
}
pub(super) fn sup() -> u64 { 1 }
pub(crate) open(crate) spec fn cr() -> bool { true }
pub(self) fn priv_vis() {}
proof fn priv_lem() {}
fn priv_fn() {}
pub struct S { pub x: u64 }
pub const C: u64 = 1;
pub use super::x;
";
        assert_eq!(pub_fns(helpers), ["sp", "cl", "un", "lem", "sup", "cr"]);
    }
}
