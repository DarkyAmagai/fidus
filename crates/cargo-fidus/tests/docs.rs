//! The threat model says how many cheats the tests try and how many Verus alone accepts. This fails
//! if a cheat is added and the text is left behind. The README gives no number, only the link.

use std::path::Path;

use proc_macro2::{TokenStream, TokenTree};

fn read(file: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// The `true` or `false` that ends each row of the table `CHEATS`: whether Verus alone accepts it.
fn cheats() -> Vec<bool> {
    let code: TokenStream = read("crates/cargo-fidus/tests/with_verus.rs")
        .parse()
        .expect("with_verus.rs is valid Rust");
    let table = code
        .into_iter()
        .skip_while(|t| !matches!(t, TokenTree::Ident(i) if *i == "CHEATS"))
        .skip_while(|t| !matches!(t, TokenTree::Punct(p) if p.as_char() == '='))
        .find_map(|t| match t {
            TokenTree::Group(g) => Some(g.stream()),
            _ => None,
        })
        .expect("with_verus.rs has the table CHEATS");
    table
        .into_iter()
        .filter_map(|t| match t {
            TokenTree::Group(row) => row.stream().into_iter().last(),
            _ => None,
        })
        .map(|last| last.to_string().parse().expect("a row ends in a bool"))
        .collect()
}

#[test]
fn the_threat_model_counts_the_cheats() {
    let cheats = cheats();
    let accepted = cheats.iter().filter(|accepts| **accepts).count();
    let text = read("docs/THREAT-MODEL.md");
    for expected in [
        format!("There are {} cheats in", cheats.len()),
        format!("`verus --no-cheating` alone accepts {accepted} of them"),
    ] {
        assert!(
            text.contains(&expected),
            "docs/THREAT-MODEL.md should say: {expected}"
        );
    }
}
