//! What to write instead, for the mistakes whose message does not say it.
//!
//! A hint only goes with an error that shows its mistake. The answer from Verus does not depend on
//! anything here.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::proposal::VSTD;
use crate::verus::Failure;

/// Part of the message, something its code has to meet, and the hint.
type Hint = (&'static str, fn(&str) -> bool, &'static str);

const HINTS: &[Hint] = &[
    (
        "expected ",
        cast_before_less_than,
        "after `as T`, a `<` is read as the start of a generic type. Put any cast in \
         parentheses: `(i as int) < n`, `(x as u128) < y`, also inside `0 <= (i as int) < n`",
    ),
    ("automatically infer triggers", any, TRIGGERS),
    ("trigger does not cover variable", any, TRIGGERS),
    (
        "mismatched types",
        |code| code.contains("found `Option<Set<"),
        "a `Set` is always finite, so `Set::new(f)` gives an `Option`. The set of everything that \
         meets `f`, finite or not, is `ISet::new(f)`",
    ),
    (
        "mismatched types",
        index_needs_int,
        "`Seq` is indexed by `int`, not `usize` or `nat`: write `s[i as int]`",
    ),
    (
        "with mode spec",
        any,
        "a `spec fn` only exists in ghost code: call it only inside `proof { }`, `assert`, \
         `invariant`, or another `spec fn`",
    ),
    (
        "decreases not satisfied at end of loop",
        |code| code.contains("&&"),
        "every pass has to lower `decreases`, also the one that only changes a flag to leave the \
         loop. Leave with `break` or `return` instead, or advance in that pass too",
    ),
    (" not satisfied", equal_inside_a_call, EQUAL),
    ("assertion failed", equal_inside_a_call, EQUAL),
];

const TRIGGERS: &str = "a trigger is a call or an index, such as `f(i)` or `s[i]`, never arithmetic \
    or a comparison, and together they have to mention every variable: \
    `forall|i: int, j: int| #![trigger s[i], s[j]] ...`";

const EQUAL: &str = "if it only holds because two `Seq`, `Set` or `Map` have the same elements, \
    prove that first: `assert(a =~= b)`. Verus does not try it inside a call, such as \
    `f(a) == f(b)`";

/// How alike a name has to be to suggest it, from 0 to 1.
const ALIKE: f64 = 0.35;
/// The same when nothing says that the name was meant to come from vstd.
const ALIKE_ANYWHERE: f64 = 0.6;
const SUGGESTIONS: usize = 3;

fn any(_: &str) -> bool {
    true
}

/// `x as int < y`
fn cast_before_less_than(code: &str) -> bool {
    code.split(" as ").skip(1).any(|after| {
        let after = after
            .trim_start()
            .trim_start_matches(|c: char| c.is_alphanumeric() || c == '_')
            .trim_start();
        after.starts_with('<') && !after.starts_with("<=")
    })
}

/// `s[i]` in spec/proof where `i` is `usize` or `nat`.
fn index_needs_int(code: &str) -> bool {
    code.contains('[')
        && code.contains("expected `int`")
        && (code.contains("found `usize`") || code.contains("found `nat`"))
}

/// `f(s.subrange(0, n)) == ...`
fn equal_inside_a_call(code: &str) -> bool {
    let changes = [".subrange(", ".push(", ".insert(", ".remove(", ".update("];
    let equal = code.replace("==>", "").contains("==");
    equal && code.contains('(') && changes.iter().any(|c| code.contains(c))
}

/// Adds the hints to `errors`, each one only once. `vir` is the file where Verus keeps vstd.
pub fn add(errors: &mut [Failure], piece: &str, helpers: &str, vir: &Path) {
    let mut given = BTreeSet::new();
    let mut vstd = None;
    for error in errors {
        // Only the code of the proposal: the contract cannot be changed.
        let code: Vec<&str> = error
            .locations
            .iter()
            .filter(|l| l.at.starts_with("body") || l.at.starts_with("helpers"))
            .flat_map(|l| [l.code.as_str(), l.note.as_deref().unwrap_or("")])
            .collect();
        if code.is_empty() {
            continue;
        }
        let code = code.join("\n");
        let hint = HINTS
            .iter()
            .find(|(message, applies, _)| error.message.contains(message) && applies(&code))
            .map(|(_, _, hint)| hint.to_string())
            .or_else(|| {
                let missing = Missing::read(&error.message)?;
                missing.helper(piece, helpers).or_else(|| {
                    let names = vstd.get_or_insert_with(|| {
                        std::fs::read(vir).map_or_else(|_| Names::default(), |v| Names::read(&v))
                    });
                    missing.in_vstd(names)
                })
            });
        if let Some(hint) = hint
            && given.insert(hint.clone())
        {
            error.notes.insert(0, hint);
        }
    }
}

/// A name that is not where the code looked for it.
#[derive(Debug, PartialEq)]
struct Missing<'a> {
    name: &'a str,
    /// The module or the type, or nothing if it was used on its own.
    place: &'a str,
    /// It is there, but it is not `pub`.
    private: bool,
}

impl<'a> Missing<'a> {
    fn read(message: &'a str) -> Option<Self> {
        let mut quoted = message.split('`').skip(1).step_by(2);
        let name = quoted.next()?;
        if message.starts_with("unresolved import") {
            let (place, name) = name.rsplit_once("::")?;
            return Some(Self {
                name,
                place,
                private: false,
            });
        }
        let private = message.ends_with(" is private");
        let known = private
            || message.starts_with("cannot find ")
            || (message.starts_with("no ") && message.contains(" named `"));
        let place = quoted.next().unwrap_or("");
        let place = place.trim_start_matches(['&', ' ']);
        let place = place.split('<').next().unwrap_or("");
        known.then_some(Self {
            name,
            place,
            private,
        })
    }

    /// The mistakes when calling a helper of one's own.
    fn helper(&self, piece: &str, helpers: &str) -> Option<String> {
        let name = self.name;
        let module = format!("ai_{piece}");
        let written = helpers.split("fn ").skip(1).any(|after| {
            after
                .trim_start()
                .strip_prefix(name)
                .is_some_and(|rest| rest.trim_start().starts_with(['(', '<']))
        });
        if name == module && helpers.trim().is_empty() {
            return Some(format!(
                "there is no `{module}` because the proposal has no `=== helpers` section: \
                 write there every helper you call"
            ));
        }
        if self.private {
            return written.then(|| {
                "the body is outside the module of the helpers: declare with `pub` every helper it \
                 calls"
                    .to_string()
            });
        }
        if written && self.place.is_empty() {
            return Some(format!("from the body, call it `{module}::{name}`"));
        }
        self.place.ends_with(&module).then(|| {
            format!("`{name}` is not in your `=== helpers`: write it there with its proof")
        })
    }

    fn in_vstd(&self, names: &Names) -> Option<String> {
        let from_vstd = self.place.starts_with("vstd");
        if self.private || (!from_vstd && !self.place.is_empty()) {
            return None;
        }
        let least = if from_vstd { ALIKE } else { ALIKE_ANYWHERE };
        let found = names.like(self, least);
        (!found.is_empty()).then(|| {
            format!(
                "vstd has no `{}` there. The closest names it has: {}",
                self.name,
                found.join(", ")
            )
        })
    }
}

/// What the installed vstd has, by its full path.
#[derive(Default)]
struct Names(BTreeSet<String>);

impl Names {
    /// Verus keeps vstd in a binary file. The paths of its functions are in it in two ways: methods
    /// as text, `vstd::seq::Seq::push`, and the rest piece by piece. If a later version of Verus
    /// changes that, there will be fewer suggestions, never a wrong verdict.
    fn read(vir: &[u8]) -> Self {
        let mut names = BTreeSet::new();
        let mut i = 0;
        while i < vir.len() {
            // Most of it is something else, and there are 40 MB.
            if vir[i] != b'v' && vir[i] != MODULE {
                i += 1;
                continue;
            }
            let path = if vir[i..].starts_with(b"vstd::") {
                let part = |b: &u8| b.is_ascii_alphanumeric() || b"_:".contains(b);
                let end = vir[i..].iter().position(|b| !part(b));
                let end = end.map_or(vir.len(), |n| i + n);
                let text = String::from_utf8_lossy(&vir[i..end]).into_owned();
                i = end;
                text
            } else if let Some((MODULE, _, _)) = segment(&vir[i..]) {
                let mut path = "vstd".to_string();
                let mut last = MODULE;
                while last == MODULE
                    && let Some((kind, name, length)) = segment(&vir[i..])
                {
                    path = path + "::" + name;
                    last = kind;
                    i += length;
                }
                if last == MODULE {
                    continue;
                }
                path
            } else {
                i += 1;
                continue;
            };
            if usable(&path) {
                names.insert(path);
            }
        }
        Self(names)
    }

    /// The names that share the most words with the one that is missing. The rarer a word is in
    /// vstd, the more it counts: almost every lemma has `lemma`.
    fn like(&self, missing: &Missing, least: f64) -> Vec<String> {
        let words = |path: &str| -> BTreeSet<String> {
            let name = path.rsplit("::").next().unwrap_or(path);
            let words = name.split('_').filter(|w| !w.is_empty());
            words.map(str::to_lowercase).collect()
        };
        let all: Vec<(&String, BTreeSet<String>)> =
            self.0.iter().map(|path| (path, words(path))).collect();
        let mut times: BTreeMap<&str, f64> = BTreeMap::new();
        for word in all.iter().flat_map(|(_, words)| words) {
            *times.entry(word).or_default() += 1.0;
        }
        let weight = |word: &String| {
            let times = times.get(word.as_str()).copied().unwrap_or(0.0);
            0.1 + ((all.len() as f64 + 1.0) / (times + 1.0)).ln()
        };
        let wanted = words(missing.name);
        let mut found: Vec<(f64, &String)> = all
            .iter()
            .map(|(path, words)| {
                let common: f64 = wanted.intersection(words).map(weight).sum();
                let total: f64 = wanted.union(words).map(weight).sum();
                (common / total, *path)
            })
            .filter(|(alike, _)| *alike >= least)
            .map(|(alike, path)| {
                let near = path
                    .rsplit_once("::")
                    .is_some_and(|(p, _)| p == missing.place);
                (alike + if near { 0.3 } else { 0.0 }, path)
            })
            .collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
        found.truncate(SUGGESTIONS);
        found.iter().map(|(_, path)| written(path)).collect()
    }
}

const MODULE: u8 = 1;
const FUNCTION: u8 = 0;

/// One piece of a path: its kind, its name and how many bytes it takes.
fn segment(bytes: &[u8]) -> Option<(u8, &str, usize)> {
    let (head, rest) = bytes.split_at_checked(12)?;
    let (kind, length) = head.split_at(4);
    let kind = u32::from_le_bytes(kind.try_into().ok()?);
    let kind = u8::try_from(kind)
        .ok()
        .filter(|k| [MODULE, FUNCTION].contains(k))?;
    let length = usize::try_from(u64::from_le_bytes(length.try_into().ok()?)).ok()?;
    let (name, end) = rest.split_at_checked(length.min(rest.len()))?;
    let plain = !name.is_empty() && name.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'_');
    if length > 100 || !plain || !end.starts_with(&[0; 4]) {
        return None;
    }
    Some((kind, std::str::from_utf8(name).ok()?, 12 + length + 4))
}

/// Leaves out what the filter rejects, what is private and what Verus makes for itself.
fn usable(path: &str) -> bool {
    let parts: Vec<&str> = path.split("::").collect();
    let hidden = |p: &&str| {
        p.is_empty()
            || p.starts_with('_')
            || p.contains("VERUS")
            || p.contains("internal")
            || p.ends_with("_laws")
    };
    let is_type = |p: &str| p.starts_with(|c: char| c.is_ascii_uppercase());
    parts.len() > 2
        && VSTD.contains(&parts[1])
        && !["std_specs", "laws_eq", "laws_cmp"].contains(&parts[1])
        && !parts.iter().any(hidden)
        && !is_type(parts[parts.len() - 1])
}

/// `vstd::seq::Seq::push` -> `Seq::push`, which is how a method is called.
fn written(path: &str) -> String {
    let parts: Vec<&str> = path.split("::").collect();
    match parts.as_slice() {
        [.., of, name] if of.starts_with(|c: char| c.is_ascii_uppercase()) => {
            format!("`x.{name}(...)` where `x` is a `{of}`")
        }
        _ => format!("`{path}`"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verus::Location;

    /// The notes of an error, with a file for vstd that has these functions.
    fn notes(message: &str, code: &str, helpers: &str) -> Vec<String> {
        let mut vir = Vec::new();
        for path in [
            &["seq_lib", "lemma_flat_len"][..],
            &["seq_lib", "lemma_sum_positive"],
            &["set_lib", "lemma_flat_len"],
            &["set", "group_set_lemmas"],
            &["thread", "lemma_flat"],
        ] {
            for (i, part) in path.iter().enumerate() {
                let kind = u32::from(i + 1 < path.len());
                vir.extend(kind.to_le_bytes());
                vir.extend((part.len() as u64).to_le_bytes());
                vir.extend(part.as_bytes());
                vir.extend([0; 4]);
            }
            vir.extend([7, 0, 9]);
        }
        vir.extend(b"\x05\0\0vstd::seq::Seq::lemma_no_dup_flat\x03\0vstd::seq::Seq::push\x01");
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), vir).unwrap();
        let mut errors = [Failure {
            message: message.into(),
            locations: vec![Location {
                at: "body:1".into(),
                code: code.into(),
                note: None,
            }],
            parts: Vec::new(),
            notes: Vec::new(),
        }];
        add(&mut errors, "sort", helpers, file.path());
        let [error] = errors;
        error.notes
    }

    #[test]
    fn a_hint_goes_only_with_its_mistake() {
        let hint = |message: &str, code: &str| notes(message, code, "").join("");
        for code in [
            "assert(0 <= i as int < v.len());",
            "let a = n as usize<3;",
            "let b = x as u128 < y;",
            "a as int\n< b",
        ] {
            let h = hint("expected `,`", code);
            assert!(
                h.contains("(i as int) < n") && h.contains("(x as u128) < y"),
                "{code}: {h}"
            );
        }
        for code in ["f(a, b c)", "(i as int) < n", "i as int <= n"] {
            assert_eq!(hint("expected `,`", code), "", "{code}");
        }
        let trigger = "trigger does not cover variable b";
        assert!(hint(trigger, "forall|a: int, b: int| p(a)").contains("#![trigger"));
        let decreases = "decreases not satisfied at end of loop";
        assert!(hint(decreases, "while i < n && ok").contains("flag"));
        assert_eq!(hint(decreases, "while i < n"), "");
        let failed = "assertion failed";
        assert!(hint(failed, "f(s.subrange(0, n)) == f(s)").contains("=~="));
        assert_eq!(hint(failed, "f(s.subrange(0, n)) ==> p"), "");
        assert_eq!(hint(failed, "a == b"), "");
        assert_eq!(hint("mismatched types", "let x: u64 = true;"), "");
        assert_eq!(
            hint(
                "mismatched types",
                "let x: int = i;\nexpected `int`, found `usize`"
            ),
            ""
        );
        for found in ["usize", "nat"] {
            let code = format!("assert(s[i] == 0);\nexpected `int`, found `{found}`");
            let h = hint("mismatched types", &code);
            assert!(h.contains("s[i as int]"), "{found}: {h}");
        }
        let spec_mode = hint(
            "cannot call function `root::contract::foo` with mode spec",
            "if foo(x) {}",
        );
        assert!(
            spec_mode.contains("proof") && spec_mode.contains("spec fn"),
            "{spec_mode}"
        );
    }

    #[test]
    fn helpers_that_are_there_but_not_like_that() {
        let helpers = "proof fn lemma_a<T>(s: Seq<T>) {}\npub proof fn lemma_b () {}";
        let hint = |message, helpers| notes(message, "x", helpers).join("");
        let alone = "cannot find function `lemma_b` in this scope";
        assert_eq!(
            hint(alone, helpers),
            "from the body, call it `ai_sort::lemma_b`"
        );
        assert_eq!(hint(alone, "pub fn lemma_bc() {}"), "");
        assert!(hint("function `lemma_a` is private", helpers).contains("with `pub`"));
        let module = "cannot find module or crate `ai_sort` in this scope";
        assert!(hint(module, "").contains("no `=== helpers`"));
        let lost = "cannot find function `lemma_c` in module `crate::contract::ai_sort`";
        assert!(hint(lost, helpers).contains("write it there"));
    }

    #[test]
    fn suggests_names_that_vstd_has() {
        let hint = |message| notes(message, "x", "").join("");
        // In the module that was asked for first.
        assert!(
            hint("cannot find function `lemma_len_flat` in module `vstd::set_lib`")
                .ends_with("has: `vstd::set_lib::lemma_flat_len`, `vstd::seq_lib::lemma_flat_len`")
        );
        assert!(
            hint("cannot find function `lemma_no_dup_flat` in module `vstd::seq_lib`")
                .contains("`x.lemma_no_dup_flat(...)` where `x` is a `Seq`")
        );
        assert!(
            hint("unresolved import `vstd::set::group_set_axioms`").contains("group_set_lemmas")
        );
        assert!(
            hint(
                "no method named `no_dup` found for struct `vstd::seq::Seq<A>` in the current scope"
            )
            .contains("lemma_no_dup_flat")
        );
        // Nothing alike, or nothing to do with vstd.
        assert_eq!(hint("cannot find function `foo` in module `vstd::seq`"), "");
        assert_eq!(hint("cannot find function `lemma_step` in this scope"), "");
        assert_eq!(
            hint("no method named `flat_len` found for struct `Vec<u8>` in the current scope"),
            ""
        );
    }
}
