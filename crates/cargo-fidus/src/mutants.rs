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
    new_text: String,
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

pub fn mutate(proposal: &Proposal) -> Result<Vec<Mutant>> {
    let mut mutants = Vec::new();
    for (part, text) in [("helpers", &proposal.helpers), ("body", &proposal.body)] {
        let tokens: TokenStream = text.parse().map_err(|e| anyhow!("{part}: {e}"))?;
        let mut edits = Vec::new();
        if part == "body" {
            code(&list(tokens), &mut edits);
        } else {
            items(&list(tokens), &mut edits);
        }
        for c in edits {
            let old = &text[c.span.clone()];
            let mutated = format!(
                "{}{}{}",
                &text[..c.span.start],
                c.new_text,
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
                edit: if c.new_text.is_empty() {
                    format!("remove `{old}`")
                } else {
                    format!("`{old}` to `{}`", c.new_text)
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
                    code(&list(body.stream()), edits);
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

fn code(tokens: &[TokenTree], edits: &mut Vec<Edit>) {
    let mut i = 0;
    let mut statement_start = true;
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
            // The type of a `let` is not code.
            "let" => {
                let eq = (i..tokens.len()).find(|&j| punct(tokens.get(j)) == '=');
                i = eq.unwrap_or(tokens.len()) + 1;
                continue;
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
            remove(tokens, i, edits);
        }
        match &tokens[i] {
            TokenTree::Group(g) => {
                code(&list(g.stream()), edits);
                statement_start = g.delimiter() == Delimiter::Brace;
            }
            TokenTree::Literal(l) => {
                let text = l.to_string();
                let digits = text.trim_end_matches(|c: char| !c.is_ascii_digit());
                if let Ok(n) = digits.parse::<u64>()
                    && let Some(next) = n.checked_add(1)
                {
                    push_edit(&tokens[i], &tokens[i], &next.to_string(), edits);
                }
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

/// Joins the characters of an operator and swaps it for its neighbour. Returns the last one.
fn operator(tokens: &[TokenTree], i: usize, edits: &mut Vec<Edit>) -> usize {
    let mut text = String::new();
    let mut end = i;
    while let Some(TokenTree::Punct(p)) = tokens.get(end) {
        text.push(p.as_char());
        if p.spacing() == Spacing::Alone {
            break;
        }
        end += 1;
    }
    let end = end.min(tokens.len() - 1);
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
        "/" => "*",
        "%" => "/",
        "|" => "&",
        "<<" => ">>",
        ">>" => "<<",
        _ => return end,
    };
    push_edit(&tokens[i], &tokens[end], new_text, edits);
    end
}

/// `x = ..;` and `a.b(..);` can be removed and the program still makes sense.
fn remove(tokens: &[TokenTree], i: usize, edits: &mut Vec<Edit>) {
    const NO: &[&str] = &[
        "return", "break", "continue", "if", "while", "match", "loop", "for", "fn",
    ];
    let end = until_semicolon(tokens, i);
    if end == tokens.len() || NO.contains(&word(tokens.get(i)).as_str()) {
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
    edits.push(Edit {
        span: from.span().byte_range().start..to.span().byte_range().end,
        line: from.span().start().line,
        new_text: new_text.to_string(),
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
}
