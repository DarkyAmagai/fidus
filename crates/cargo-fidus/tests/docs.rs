//! The threat model says how many cheats the tests try and how many Verus alone accepts. This fails
//! if a cheat is added and the text is left behind. The README gives no number, only the link.

use std::path::Path;

use proc_macro2::{Delimiter, TokenStream, TokenTree};

fn read(file: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// The `true` or `false` that ends each row of the table `CHEATS`: whether Verus alone accepts it.
fn table_cheats(tokens: &[TokenTree]) -> Vec<bool> {
    let table = tokens
        .iter()
        .skip_while(|t| !matches!(t, TokenTree::Ident(i) if *i == "CHEATS"))
        .skip_while(|t| !matches!(t, TokenTree::Punct(p) if p.as_char() == '='))
        .find_map(|t| match t {
            TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket => Some(g.stream()),
            _ => None,
        })
        .expect("with_verus.rs has the table CHEATS");
    table
        .into_iter()
        .filter_map(|t| match t {
            TokenTree::Group(row) if row.delimiter() == Delimiter::Parenthesis => {
                row.stream().into_iter().last()
            }
            _ => None,
        })
        .map(|last| last.to_string().parse().expect("a row ends in a bool"))
        .collect()
}

/// Counts comma-separated items inside a bracket group `[a, b, ...]`.
fn array_len(stream: TokenStream) -> usize {
    let mut count = 0;
    let mut has_item = false;
    for token in stream {
        if matches!(&token, TokenTree::Punct(p) if p.as_char() == ',') {
            if has_item {
                count += 1;
                has_item = false;
            }
        } else {
            has_item = true;
        }
    }
    if has_item {
        count += 1;
    }
    count
}

/// Finds `let <name> = [ ... ]` inside a function body and returns its element count.
fn local_array_len(body: &[TokenTree], name: &str) -> Option<usize> {
    for window in body.windows(4) {
        if let [
            TokenTree::Ident(let_kw),
            TokenTree::Ident(var),
            TokenTree::Punct(eq),
            TokenTree::Group(arr),
        ] = window
            && *let_kw == "let"
            && *var == name
            && eq.as_char() == '='
            && arr.delimiter() == Delimiter::Bracket
        {
            return Some(array_len(arr.stream()));
        }
    }
    None
}

/// Counts every proposal passed to `must_not_be_proved(...)` across test functions in
/// `with_verus.rs`. Each of those tests asserts a closed hole that Verus alone accepts.
fn hole_cheats(tokens: &[TokenTree]) -> usize {
    let mut total = 0;
    for i in 0..tokens.len() {
        let TokenTree::Ident(kw) = &tokens[i] else {
            continue;
        };
        if *kw != "fn" {
            continue;
        }
        let Some(TokenTree::Ident(fn_name)) = tokens.get(i + 1) else {
            continue;
        };
        if *fn_name == "must_not_be_proved" {
            continue;
        }
        let Some(body_group) = tokens[i + 2..].iter().find_map(|t| match t {
            TokenTree::Group(g) if g.delimiter() == Delimiter::Brace => Some(g),
            _ => None,
        }) else {
            continue;
        };
        let body: Vec<TokenTree> = body_group.stream().into_iter().collect();
        for j in 0..body.len() {
            let TokenTree::Ident(call) = &body[j] else {
                continue;
            };
            if *call != "must_not_be_proved" {
                continue;
            }
            let Some(TokenTree::Group(args)) = body.get(j + 1) else {
                continue;
            };
            if args.delimiter() != Delimiter::Parenthesis {
                continue;
            }
            let arg_tokens: Vec<TokenTree> = args.stream().into_iter().collect();
            let comma = arg_tokens
                .iter()
                .position(|t| matches!(t, TokenTree::Punct(p) if p.as_char() == ','))
                .expect("must_not_be_proved takes two arguments");
            let second = &arg_tokens[comma + 1..];
            let count = match second {
                [TokenTree::Punct(amp), TokenTree::Group(arr), ..]
                    if amp.as_char() == '&' && arr.delimiter() == Delimiter::Bracket =>
                {
                    array_len(arr.stream())
                }
                [TokenTree::Punct(amp), TokenTree::Ident(var), ..] if amp.as_char() == '&' => {
                    local_array_len(&body, &var.to_string()).unwrap_or_else(|| {
                        panic!("cannot find array `{var}` in `{fn_name}`");
                    })
                }
                _ => panic!("unrecognized proposals argument to must_not_be_proved in `{fn_name}`"),
            };
            total += count;
        }
    }
    total
}

#[test]
fn the_threat_model_counts_the_cheats() {
    let code: TokenStream = read("crates/cargo-fidus/tests/with_verus.rs")
        .parse()
        .expect("with_verus.rs is valid Rust");
    let tokens: Vec<TokenTree> = code.into_iter().collect();
    let table = table_cheats(&tokens);
    let table_accepted = table.iter().filter(|accepts| **accepts).count();
    let holes = hole_cheats(&tokens);
    assert!(holes > 0, "expected hole tests in with_verus.rs");

    let total = table.len() + holes;
    let accepted = table_accepted + holes;
    let text = read("docs/THREAT-MODEL.md");
    for expected in [
        format!("There are {total} cheats in"),
        format!(
            "`verus --no-cheating` alone accepts {accepted} of them: {holes} are variants of the"
        ),
        format!("and the other {table_accepted} are"),
    ] {
        assert!(
            text.contains(&expected),
            "docs/THREAT-MODEL.md should say: {expected}"
        );
    }
}
