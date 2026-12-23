//! Bugs planted on purpose in code that was already proved.
//!
//! If one passes, either the contract cannot tell that bug apart or the change makes no
//! difference. Only code that runs is touched: changing a proof says nothing about the contract.

use std::ops::Range;

use anyhow::{Result, anyhow};
use proc_macro2::{Delimiter, Group, Spacing, TokenStream, TokenTree};

use crate::proposal::Proposal;

pub struct Mutant {
    /// `body:3` or `helpers:12`.
    pub at: String,
    pub edit: String,
    pub proposal: Proposal,
}

struct Edit {
    span: Range<usize>,
    line: usize,
    new: New,
}

enum New {
    Text(String),
    /// The same condition, the other way around.
    Negated,
}

/// What follows these words, up to the block of the loop or function, is specification.
const CLAUSES: &[&str] = &[
    "invariant",
    "invariant_except_break",
    "invariant_ensures",
    "requires",
    "ensures",
    "decreases",
    "recommends",
    "returns",
];

#[derive(Clone, Copy, Default)]
struct Tail {
    /// Reaching the end of this block returns from the function.
    function: bool,
    /// Reaching the end of this block starts the next iteration of the enclosing loop.
    in_loop: bool,
    /// Directly inside the `{ .. }` of a `match`, where each arm's block inherits this tail.
    match_arms: bool,
}

#[derive(Clone, Copy)]
enum BlockKind {
    Loop,
    IfElse,
    Match,
}

pub fn mutate(proposal: &Proposal) -> Result<Vec<Mutant>> {
    let mut mutants = Vec::new();
    for (part, text) in [("helpers", &proposal.helpers), ("body", &proposal.body)] {
        let tokens: TokenStream = text.parse().map_err(|e| anyhow!("{part}: {e}"))?;
        let mut edits = Vec::new();
        if part == "body" {
            code(
                &list(tokens),
                Tail {
                    function: true,
                    ..Tail::default()
                },
                &mut edits,
            );
        } else {
            items(&list(tokens), &mut edits);
        }
        for c in edits {
            let old = &text[c.span.clone()];
            let new_text = match c.new {
                New::Text(new_text) => new_text,
                New::Negated => format!("!({old})"),
            };
            let mutated = format!(
                "{}{}{}",
                &text[..c.span.start],
                new_text,
                &text[c.span.end..]
            );
            let mut mutated_proposal = proposal.clone();
            if part == "body" {
                mutated_proposal.body = mutated;
            } else {
                mutated_proposal.helpers = mutated;
            }
            mutants.push(Mutant {
                at: format!("{part}:{}", c.line),
                edit: if new_text.is_empty() {
                    format!("remove `{old}`")
                } else {
                    format!("`{old}` to `{new_text}`")
                },
                proposal: mutated_proposal,
            });
        }
    }
    Ok(mutants)
}

fn list(tokens: TokenStream) -> Vec<TokenTree> {
    tokens.into_iter().collect()
}

fn word(token: Option<&TokenTree>) -> String {
    match token {
        Some(TokenTree::Ident(i)) => i.to_string(),
        _ => String::new(),
    }
}

fn punct(token: Option<&TokenTree>) -> char {
    match token {
        Some(TokenTree::Punct(p)) => p.as_char(),
        _ => ' ',
    }
}

/// The `{ }` block that ends a list of clauses: the first one not followed by an operator or a
/// comma, which would make it part of an expression such as `match`.
fn block(tokens: &[TokenTree], from: usize) -> Option<(usize, &Group)> {
    (from..tokens.len()).find_map(|i| match &tokens[i] {
        TokenTree::Group(g)
            if g.delimiter() == Delimiter::Brace
                && !matches!(punct(tokens.get(i + 1)), ',' | '&' | '=' | '<' | '>' | '+') =>
        {
            Some((i, g))
        }
        _ => None,
    })
}

/// In the helpers only functions that run matter, not `proof fn` or `spec fn`.
fn items(tokens: &[TokenTree], edits: &mut Vec<Edit>) {
    let mut i = 0;
    let mut is_proof = false;
    while i < tokens.len() {
        match word(tokens.get(i)).as_str() {
            "proof" | "spec" | "broadcast" => is_proof = true,
            "fn" => {
                let Some((end, body)) = block(tokens, i) else {
                    return;
                };
                if !is_proof {
                    code(
                        &list(body.stream()),
                        Tail {
                            function: true,
                            ..Tail::default()
                        },
                        edits,
                    );
                }
                is_proof = false;
                i = end;
            }
            _ => {}
        }
        i += 1;
    }
}

fn until_semicolon(tokens: &[TokenTree], from: usize) -> usize {
    (from..tokens.len())
        .find(|&i| punct(tokens.get(i)) == ';')
        .unwrap_or(tokens.len())
}

fn is_trailing(tokens: &[TokenTree], after: usize) -> bool {
    tokens[after.min(tokens.len())..]
        .iter()
        .all(|t| punct(Some(t)) == ';')
}

/// Index right after a chain of `{ .. } [else if .. { .. }]* [else { .. }]`.
fn after_if_else(tokens: &[TokenTree], mut brace: usize) -> usize {
    loop {
        let next = brace + 1;
        if word(tokens.get(next)) != "else" {
            return next;
        }
        let Some((end, _)) = block(tokens, next + 1) else {
            return tokens.len();
        };
        brace = end;
    }
}

fn code(tokens: &[TokenTree], tail: Tail, edits: &mut Vec<Edit>) {
    let mut i = 0;
    let mut statement_start = true;
    let mut pending: Option<(usize, BlockKind)> = None;
    while i < tokens.len() {
        let here = word(tokens.get(i));
        let starts = std::mem::replace(&mut statement_start, false);
        match here.as_str() {
            "proof" => {
                i = block(tokens, i).map_or(tokens.len(), |(f, _)| f) + 1;
                statement_start = true;
                continue;
            }
            // `assert(..) by { .. }` may have no semicolon.
            "assert" | "calc" | "reveal" | "broadcast" | "use" => {
                let semi = until_semicolon(tokens, i);
                let brace = block(tokens, i).map_or(tokens.len(), |(f, _)| f);
                i = semi.min(brace) + 1;
                statement_start = true;
                continue;
            }
            "let" if matches!(word(tokens.get(i + 1)).as_str(), "ghost" | "tracked") => {
                i = until_semicolon(tokens, i) + 1;
                statement_start = true;
                continue;
            }
            // The type of a `let` is not code, and it may have no value yet.
            "let" => {
                let semi = until_semicolon(tokens, i);
                let eq = (i..semi).find(|&j| punct(tokens.get(j)) == '=');
                i = eq.unwrap_or(semi) + 1;
                statement_start = eq.is_none();
                continue;
            }
            "while" | "for" | "loop" => {
                if let Some((b, _)) = block(tokens, i) {
                    pending = Some((b, BlockKind::Loop));
                }
            }
            "if" => {
                if let Some(end) = condition(tokens, i + 1) {
                    push_new(&tokens[i + 1], &tokens[end - 1], New::Negated, edits);
                }
                if !tail.match_arms
                    && let Some((b, _)) = block(tokens, i)
                {
                    pending = Some((b, BlockKind::IfElse));
                }
            }
            "else" if word(tokens.get(i + 1)) != "if" => {
                if let Some((b, _)) = block(tokens, i) {
                    pending = Some((b, BlockKind::IfElse));
                }
            }
            "match" => {
                if let Some((b, _)) = block(tokens, i) {
                    pending = Some((b, BlockKind::Match));
                }
            }
            "Ghost" | "Tracked" => {
                i += 2;
                continue;
            }
            c if CLAUSES.contains(&c) => {
                let Some((end, _)) = block(tokens, i) else {
                    return;
                };
                i = end;
                continue;
            }
            "true" | "false" => {
                push_edit(&tokens[i], &tokens[i], negated(&here), edits);
            }
            _ => {}
        }
        if starts && !here.is_empty() {
            remove(tokens, i, tail, edits);
        }
        match &tokens[i] {
            TokenTree::Group(g) => {
                let inner_tail = if g.delimiter() != Delimiter::Brace {
                    Tail::default()
                } else if let Some((_, kind)) = pending.take_if(|(at, _)| *at == i) {
                    match kind {
                        BlockKind::Loop => Tail {
                            function: false,
                            in_loop: true,
                            match_arms: false,
                        },
                        BlockKind::IfElse if is_trailing(tokens, after_if_else(tokens, i)) => {
                            Tail {
                                match_arms: false,
                                ..tail
                            }
                        }
                        BlockKind::Match if is_trailing(tokens, i + 1) => Tail {
                            match_arms: true,
                            ..tail
                        },
                        _ => Tail::default(),
                    }
                } else if tail.match_arms || (starts && is_trailing(tokens, i + 1)) {
                    Tail {
                        match_arms: false,
                        ..tail
                    }
                } else {
                    Tail::default()
                };
                code(&list(g.stream()), inner_tail, edits);
                statement_start = g.delimiter() == Delimiter::Brace;
            }
            TokenTree::Literal(l) => {
                if let Some(next) = next_number(&l.to_string()) {
                    push_edit(&tokens[i], &tokens[i], &next, edits);
                }
            }
            // An attribute only helps the prover.
            TokenTree::Punct(p) if p.as_char() == '#' => {
                i += usize::from(punct(tokens.get(i + 1)) == '!') + 1;
                statement_start = true;
            }
            TokenTree::Punct(p) if p.as_char() == ';' => statement_start = true,
            TokenTree::Punct(_) => i = operator(tokens, i, edits),
            TokenTree::Ident(_) => {}
        }
        i += 1;
    }
}

fn negated(b: &str) -> &'static str {
    if b == "true" { "false" } else { "true" }
}

/// `0x0F_u8` -> `16u8`. Nothing if it is not a whole number.
fn next_number(text: &str) -> Option<String> {
    const TYPES: &[&str] = &[
        "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize",
    ];
    let suffix = TYPES.iter().find(|t| text.ends_with(**t)).unwrap_or(&"");
    let digits = text.strip_suffix(suffix)?.replace('_', "");
    let (digits, base) = match digits.get(..2) {
        Some("0x") => (&digits[2..], 16),
        Some("0o") => (&digits[2..], 8),
        Some("0b") => (&digits[2..], 2),
        _ => (digits.as_str(), 10),
    };
    let next = u128::from_str_radix(digits, base).ok()?.checked_add(1)?;
    Some(format!("{next}{suffix}"))
}

/// Where the condition of an `if` or of a `match` arm ends. Nothing if it is a pattern, or a lone
/// `==` or `!=`, which is already negated by swapping the operator.
fn condition(tokens: &[TokenTree], from: usize) -> Option<usize> {
    let mut operators = Vec::new();
    let mut i = from;
    while i < tokens.len() {
        match &tokens[i] {
            TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => break,
            TokenTree::Ident(w) if *w == "let" => return None,
            TokenTree::Punct(_) => {
                let (text, end) = symbol(tokens, i);
                if text == "=>" {
                    break;
                }
                operators.push(text);
                i = end;
            }
            _ => {}
        }
        i += 1;
    }
    let has = |wanted: [&str; 2]| operators.iter().any(|o| wanted.contains(&o.as_str()));
    let lone_comparison = has(["==", "!="]) && !has(["&&", "||"]);
    (i > from && i < tokens.len() && !lone_comparison).then_some(i)
}

/// Whether what comes before makes `*` and `&` take two operands.
fn after_operand(tokens: &[TokenTree], i: usize) -> bool {
    const NO: &[&str] = &[
        "return", "break", "if", "while", "match", "in", "else", "mut",
    ];
    match i.checked_sub(1).map(|before| &tokens[before]) {
        Some(TokenTree::Literal(_)) => true,
        Some(TokenTree::Ident(w)) => !NO.contains(&w.to_string().as_str()),
        Some(TokenTree::Group(g)) => g.delimiter() != Delimiter::Brace,
        _ => false,
    }
}

/// Joins the characters of an operator. Returns the place of the last one too.
fn symbol(tokens: &[TokenTree], i: usize) -> (String, usize) {
    let mut text = String::new();
    let mut end = i;
    while let Some(TokenTree::Punct(p)) = tokens.get(end) {
        text.push(p.as_char());
        if p.spacing() == Spacing::Alone {
            break;
        }
        end += 1;
    }
    (text, end.min(tokens.len() - 1))
}

/// Swaps an operator for its neighbour. Returns the place of its last character.
fn operator(tokens: &[TokenTree], i: usize, edits: &mut Vec<Edit>) -> usize {
    let (text, end) = symbol(tokens, i);
    // `Vec::<u8>` and `&'a` are not operators.
    let generic = i >= 1 && punct(tokens.get(i - 1)) == ':' || text.starts_with("::");
    let new_text = match text.as_str() {
        _ if generic => return end,
        "<" => "<=",
        "<=" => "<",
        ">" => ">=",
        ">=" => ">",
        "==" => "!=",
        "!=" => "==",
        "&&" => "||",
        "||" => "&&",
        "+" => "-",
        "-" => "+",
        "+=" => "-=",
        "-=" => "+=",
        "*" if after_operand(tokens, i) => "+",
        "/" => "*",
        "%" => "/",
        "*=" => "+=",
        "/=" => "*=",
        "%=" => "/=",
        "&" if after_operand(tokens, i) => "|",
        "|" => "&",
        "^" => "|",
        "&=" => "|=",
        "|=" => "&=",
        "^=" => "|=",
        "<<" => ">>",
        ">>" => "<<",
        "<<=" => ">>=",
        ">>=" => "<<=",
        // `a[i..]` and the `..` of a pattern have nothing after them.
        ".." if end + 1 < tokens.len() && !matches!(punct(tokens.get(end + 1)), ',') => "..=",
        "..=" => "..",
        _ => return end,
    };
    push_edit(&tokens[i], &tokens[end], new_text, edits);
    end
}

/// `x = ..;`, `a.b(..);` and an early `return ..` can be removed and the program still makes sense.
fn remove(tokens: &[TokenTree], i: usize, tail: Tail, edits: &mut Vec<Edit>) {
    const NO: &[&str] = &["if", "while", "match", "loop", "for", "fn"];
    const EXITS: &[&str] = &["return", "break", "continue"];
    let here = word(tokens.get(i));
    let mut end = until_semicolon(tokens, i);
    if NO.contains(&here.as_str()) {
        return;
    }
    if end == tokens.len() {
        if !EXITS.contains(&here.as_str()) {
            return;
        }
        end -= 1;
    }
    let at_end = is_trailing(tokens, end + 1);
    if at_end && here == "return" && tail.function {
        return;
    }
    // A bare `continue` at the end of a loop does nothing; `continue 'label` jumps further out.
    let bare_continue =
        here == "continue" && (end == i || (end == i + 1 && punct(tokens.get(end)) == ';'));
    if at_end && bare_continue && tail.in_loop {
        return;
    }
    let blocks = tokens[i..end]
        .iter()
        .any(|t| matches!(t, TokenTree::Group(g) if g.delimiter() == Delimiter::Brace));
    if !blocks {
        push_edit(&tokens[i], &tokens[end], "", edits);
    }
}

fn push_edit(from: &TokenTree, to: &TokenTree, new_text: &str, edits: &mut Vec<Edit>) {
    push_new(from, to, New::Text(new_text.to_string()), edits);
}

fn push_new(from: &TokenTree, to: &TokenTree, new: New, edits: &mut Vec<Edit>) {
    edits.push(Edit {
        span: from.span().byte_range().start..to.span().byte_range().end,
        line: from.span().start().line,
        new,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edits(helpers: &str, body: &str) -> Vec<String> {
        let p = Proposal {
            helpers: helpers.into(),
            body: body.into(),
        };
        mutate(&p).unwrap().into_iter().map(|m| m.edit).collect()
    }

    #[test]
    fn changes_the_code_and_not_the_proof() {
        let body = "let mut i: usize = 0;
while i < n
    invariant i <= n, match x { Some(a) => a < 1, None => true },
    decreases n - i,
{
    proof { assert(i + 1 > 0); }
    assert(i < 9) by { lemma(3); }
    let ghost g = 5;
    v.push(i);
    i += 1;
}
Vec::<u8>::new()";
        assert_eq!(
            edits("", body),
            [
                "`0` to `1`",
                "`<` to `<=`",
                "remove `v.push(i);`",
                "remove `i += 1;`",
                "`+=` to `-=`",
                "`1` to `2`",
            ]
        );
    }

    #[test]
    fn negates_whole_conditions_and_removes_exits() {
        let body = "if found { return i; }
if a < b && c { break }
if a == b { continue; }
if let Some(x) = y { f(x) }
match z { Some(n) if n.ok() => 1, _ => n }";
        assert_eq!(
            edits("", body),
            [
                "`found` to `!(found)`",
                "remove `return i;`",
                "`a < b && c` to `!(a < b && c)`",
                "`<` to `<=`",
                "`&&` to `||`",
                "remove `break`",
                "`==` to `!=`",
                "remove `continue;`",
                "`n.ok()` to `!(n.ok())`",
                "`1` to `2`",
            ]
        );
    }

    #[test]
    fn changes_products_bits_ranges_and_numbers_of_any_type() {
        assert_eq!(
            edits(
                "",
                "f(w as u64 * h, *p, &q, a & 0x7f, 5u8 ^ 1_000, 2.5, \"3\"); d *= *p; x <<= n"
            ),
            [
                "remove `f(w as u64 * h, *p, &q, a & 0x7f, 5u8 ^ 1_000, 2.5, \"3\");`",
                "`*` to `+`",
                "`&` to `|`",
                "`0x7f` to `128`",
                "`5u8` to `6u8`",
                "`^` to `|`",
                "`1_000` to `1001`",
                "remove `d *= *p;`",
                "`*=` to `+=`",
                "`<<=` to `>>=`",
            ]
        );
        assert_eq!(
            edits("", "for i in a..b { g(v[c..], h..=k) }"),
            ["`..` to `..=`", "`..=` to `..`"]
        );
    }

    #[test]
    fn a_let_without_a_value_does_not_hide_what_follows() {
        assert_eq!(
            edits("", "let r: Vec<u8>;\nif a == b { r = c; }"),
            ["`==` to `!=`", "remove `r = c;`"]
        );
    }

    #[test]
    fn attributes_are_not_code() {
        assert_eq!(
            edits(
                "",
                "#![verifier::rlimit(20)]\n#[verifier::loop_isolation(false)]\ni += a;"
            ),
            ["remove `i += a;`", "`+=` to `-=`"]
        );
    }

    #[test]
    fn only_the_helpers_that_run() {
        let helpers = "pub proof fn a() ensures 1 < 2 { b(3); }
pub fn c(x: u8) -> (r: bool) requires x < 4, ensures r == true { x == 5 }";
        assert_eq!(edits(helpers, ""), ["`==` to `!=`", "`5` to `6`"]);
    }

    #[test]
    fn the_edit_lands_in_place_after_non_ascii_text() {
        let p = Proposal {
            helpers: String::new(),
            body: "// naïve\na && b".into(),
        };
        let m = &mutate(&p).unwrap()[0];
        assert_eq!(
            (m.proposal.body.as_str(), m.at.as_str()),
            ("// naïve\na || b", "body:2")
        );
    }

    #[test]
    fn trailing_returns_and_continues_are_not_removed() {
        // Final `return;` and `return expr;` are not removed, while expressions inside still mutate.
        assert_eq!(edits("", "a(); return;"), ["remove `a();`"]);
        assert_eq!(edits("", "a(); return"), ["remove `a();`"]);
        assert_eq!(edits("", "return x + 1;"), ["`+` to `-`", "`1` to `2`"]);
        assert_eq!(edits("pub fn h() { a(); return; }", ""), ["remove `a();`"]);
        assert_eq!(
            edits("", "if c { return x; } else { return y; }"),
            ["`c` to `!(c)`"]
        );
        assert_eq!(
            edits(
                "",
                "match m { Some(v) => { return v; } None => { return 0; } }"
            ),
            ["`0` to `1`"]
        );
        // Trailing `continue;` in a loop (direct or at the end of a trailing `if/else`) is not removed.
        assert_eq!(
            edits(
                "",
                "while c invariant true, decreases 0int { a(); continue; }"
            ),
            ["remove `a();`"]
        );
        assert_eq!(edits("", "while c { a(); continue }"), ["remove `a();`"]);
        assert_eq!(
            edits("", "while c { if a { b(); continue; } else { d(); } }"),
            ["`a` to `!(a)`", "remove `b();`", "remove `d();`"]
        );
        // Early exits, returns inside loops, and labelled continues still get removed.
        assert_eq!(
            edits(
                "",
                "while c { if a { return; } if b { continue; } d(); continue 'outer; }"
            ),
            [
                "`a` to `!(a)`",
                "remove `return;`",
                "`b` to `!(b)`",
                "remove `continue;`",
                "remove `d();`",
                "remove `continue 'outer;`",
            ]
        );
    }
}
