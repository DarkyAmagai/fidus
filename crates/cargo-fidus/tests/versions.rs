//! The same three versions are written in several files, because each tool reads its own. This fails
//! if one of them is left behind. `flake.nix` takes the version of fidus from `Cargo.toml`.

use std::path::Path;

fn read(file: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// Every version that comes right after `before`.
fn versions(file: &str, before: &str) -> Vec<String> {
    let text = read(file);
    let found: Vec<String> = text
        .split(before)
        .skip(1)
        .map(|rest| {
            rest.chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '.')
                .collect::<String>()
        })
        .filter(|v| v.starts_with(|c: char| c.is_ascii_digit()))
        .collect();
    assert!(!found.is_empty(), "{file} no longer has `{before}`");
    found
}

fn all_say(expected: &str, places: &[(&str, &str)]) {
    for (file, before) in places {
        for found in versions(file, before) {
            assert_eq!(found, expected, "{file}, after `{before}`");
        }
    }
}

#[test]
fn fidus_has_one_version() {
    let version = env!("CARGO_PKG_VERSION");
    all_say(version, &[("install.sh", "\nVERSION=")]);
    // The notes of the release come from here. Older versions follow.
    assert_eq!(
        versions("CHANGELOG.md", "\n## ")[0],
        version,
        "CHANGELOG.md"
    );
}

#[test]
fn rust_has_one_version() {
    all_say(
        env!("CARGO_PKG_RUST_VERSION"),
        &[
            ("rust-toolchain.toml", "channel = \""),
            ("install.sh", "\nRUST="),
            ("Dockerfile", "FROM rust:"),
            ("README.md", "rustup toolchain install "),
            ("README.md", "cargo +"),
        ],
    );
}

#[test]
fn verus_has_one_version() {
    all_say(
        &versions("examples/fidus.toml", "\nverus = \"")[0],
        &[
            ("install.sh", "\nVERUS="),
            ("flake.nix", " version = \""),
            ("README.md", "Download Verus "),
            ("README.md", "\nverus = \""),
        ],
    );
}
