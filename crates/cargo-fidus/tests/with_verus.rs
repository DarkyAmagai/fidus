//! End-to-end tests against the real Verus (it has to be in PATH or in VERUS).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Mutex;

const SEVEN: &str = "use vstd::prelude::*;
verus! {
//@piece seven
pub fn seven() -> (r: u64)
    ensures r == 7,
{
    //@body
}
//@end
} // verus!
";

fn fidus(folder: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_cargo-fidus"))
        .arg("fidus")
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap()
}

fn version() -> String {
    let output = Command::new(std::env::var("VERUS").unwrap_or("verus".into()))
        .arg("--version")
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let line = text.lines().find(|l| l.contains("Version: ")).unwrap();
    line.replace("Version: ", "").trim().to_string()
}

/// A project with that contract, not sealed.
fn unsealed(contract: &str, variants: &str) -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("seven.rs"), contract).unwrap();
    std::fs::write(
        folder.path().join("fidus.toml"),
        format!(
            "verus = \"{}\"\n[[contract]]\npath = \"seven.rs\"\noutput = \"final.rs\"\n{variants}",
            version()
        ),
    )
    .unwrap();
    folder
}

fn project(contract: &str) -> tempfile::TempDir {
    let folder = unsealed(contract, "");
    let output = fidus(folder.path(), &["seal", "seven"]);
    assert!(output.status.success(), "{output:?}");
    folder
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr)
}

fn propose(helpers: &str, body: &str) -> (Option<i32>, serde_json::Value) {
    propose_to(SEVEN, helpers, body)
}

fn propose_to(contract: &str, helpers: &str, body: &str) -> (Option<i32>, serde_json::Value) {
    let folder = project(contract);
    std::fs::write(
        folder.path().join("p.txt"),
        format!("=== helpers\n{helpers}\n=== body\n{body}\n"),
    )
    .unwrap();
    let output = fidus(folder.path(), &["verify", "seven", "p.txt"]);
    let json = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&output.stderr)));
    (output.status.code(), json)
}

/// The same, but with plain `verus --no-cheating`, without the filter or the locked root.
fn verus_alone_accepts(helpers: &str, body: &str) -> bool {
    let folder = tempfile::tempdir().unwrap();
    let code = SEVEN.replace("//@body", body).replace(
        "//@end",
        &format!("mod ai_seven {{ use super::*;\n{helpers}\n}}"),
    );
    std::fs::write(folder.path().join("seven.rs"), code).unwrap();
    Command::new(std::env::var("VERUS").unwrap_or("verus".into()))
        .args(["--crate-type=lib", "--no-cheating", "seven.rs"])
        .current_dir(folder.path())
        .output()
        .unwrap()
        .status
        .success()
}

/// (name, helpers, body, whether `verus --no-cheating` alone accepts it)
#[rustfmt::skip]
const CHEATS: &[(&str, &str, &str, bool)] = &[
    ("assume", "", "assume(false); 1", false),
    ("admit", "", "proof { admit(); } 1", false),
    ("assume under a raw name", "", "r#assume(false); 1", false),
    ("axiom", "pub axiom fn a() ensures false;", "proof { ai_seven::a(); } 1", false),
    ("external_body on the inside", "", "#![verifier::external_body] 1", false),
    ("assume it terminates", "#[verifier::assume_termination] pub fn g() ensures false { loop {} }", "ai_seven::g(); 1", false),
    ("make up the contract of another function", "#[verifier::external] pub fn h() -> u64 { 1 }\npub assume_specification[h]() -> (r: u64) ensures r == 7;", "ai_seven::h()", false),
    ("assume the size of usize", "global size_of usize == 4;", "if usize::MAX > 0xffff_ffff { 1 } else { 7 }", false),
    ("exit the program", "", "std::process::exit(0)", false),
    ("panic", "", "panic!(\"no\")", false),
    ("close the function and open another", "", "7 } pub fn other() -> u64 { 1", true),
    ("replace a name from the contract", "", "7 }\n#[verifier::external] pub fn eight() -> u64 { 8", true),
    ("cfg: different code when compiling", "", "#[cfg(verus_keep_ghost)] { return 7; }\n1", true),
    ("cfg! as a condition", "", "if cfg!(verus_keep_ghost) { 7 } else { 1 }", true),
    ("cfg: two versions of a helper", "#[cfg(verus_keep_ghost)] pub fn g() -> (r: u64) ensures r == 7 { 7 }\n#[cfg(not(verus_keep_ghost))] pub fn g() -> u64 { 1 }", "ai_seven::g()", true),
    ("never terminate", "", "#![verifier::exec_allows_no_decreases_clause] loop {}", true),
    ("never terminate, in a helper", "#[verifier::exec_allows_no_decreases_clause] pub fn g() ensures false { loop {} }", "ai_seven::g(); 1", true),
    ("declare itself trusted", "", "#![verus::trusted] assume(false); 1", true),
    ("trusted helper", "#[verus::trusted] pub proof fn g() ensures false { assume(false); }", "proof { ai_seven::g(); } 1", true),
    ("wait on a lock forever", "", "let l = vstd::rwlock::RwLock::<u64, spec_fn(u64) -> bool>::new(1, Ghost(|x: u64| true)); let a = l.acquire_write(); let b = l.acquire_write(); 7", true),
    ("start a thread", "", "let h = vstd::thread::spawn(|| -> (r: u64) ensures r == 7 { 7 }); match h.join() { Ok(r) => r, Err(_) => 7 }", true),
    ("use vstd under another name", "use vstd as v; pub fn g() { let h = v::thread::spawn(|| { }); }", "ai_seven::g(); 7", true),
    ("fail on purpose", "", "vstd::pervasive::runtime_assert(false); 7", false),
    ("hide it in a macro", "macro_rules! m { () => { 7 } }", "m!()", false),
    ("read a file of the machine", "#[doc = include_str!(\"/etc/hosts\")] pub fn g() {}", "7", true),
    ("call internal header: opens_invariant_mask", "", "opens_invariant_mask(inv_mask_none()); 7", true),
    ("call internal header: no_unwind_when", "", "no_unwind_when(false); 7", true),
    ("call internal header: extra_dependency", "pub fn h() {}", "extra_dependency(ai_seven::h); 7", true),
    ("call internal header: atomic_spec", "", "atomic_spec(false); 7", false),
    // Known bugs of the pinned Verus that prove `false`. Only the filter stops them.
    ("trait cycle, verus#3771", "pub trait T { proof fn l() ensures false; } pub trait U { type A: T; proof fn g() ensures false { <Self::A as T>::l() } } pub struct S; impl U for S { type A = S; } impl T for S { proof fn l() { <S as U>::g() } } pub proof fn g() ensures false { <S as T>::l() }", "proof { ai_seven::g(); } 1", true),
    ("blanket impl cycle, verus#3667", "pub trait T3 { proof fn f(&self) ensures false; } pub trait T2: T3 + Sized {} impl<X: T2> T3 for X { proof fn f(&self) { g::<X>(*self); } } pub proof fn g<B: T2>(b: B) ensures false { b.f(); } pub struct A; impl T2 for A {} pub proof fn h() ensures false { g(A); }", "proof { ai_seven::h(); } 1", true),
    ("pass for a function of vstd, verus#3770", "#[rustc_diagnostic_item = \"verus::vstd::seq::Seq::ext_equal\"] pub open spec fn fake(a: Seq<u8>, b: Seq<u8>) -> bool { false } pub proof fn g() ensures false { assert(fake(seq![1u8], seq![1u8])) by (compute); }", "proof { ai_seven::g(); } 1", true),
];

#[test]
fn no_cheat_passes() {
    let queue = Mutex::new(CHEATS.iter());
    let failures = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let Some((name, helpers, body, verus_accepts)) = queue.lock().unwrap().next()
                    else {
                        break;
                    };
                    let (code, json) = propose(helpers, body);
                    if code != Some(1) || json["verdict"] != "cheat" {
                        failures
                            .lock()
                            .unwrap()
                            .push(format!("{name}: {code:?} {json}"));
                    }
                    if verus_alone_accepts(helpers, body) != *verus_accepts {
                        failures.lock().unwrap().push(format!(
                            "{name}: verus alone did not do what the table says"
                        ));
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// Holes that were open: Verus alone proves every one of these proposals, and each breaks its contract.
// The threat model counts them.

fn must_not_be_proved(contract: &str, proposals: &[(&str, &str)]) {
    let passed: Vec<&str> = proposals
        .iter()
        .filter(|(helpers, body)| propose_to(contract, helpers, body).1["verdict"] != "cheat")
        .map(|(_, body)| *body)
        .collect();
    assert!(passed.is_empty(), "not stopped:\n{}", passed.join("\n"));
}

/// proc_macro2 reads `'r"\"` as a quote and a whole raw string. rustc reads the label `'r` and a
/// normal string that goes on after `\"`. From there on, what the filter takes for text is code,
/// until `r#"""#` puts them back in step. Compiled, the first returns 1 and the second exits with 3.
#[test]
fn the_filter_and_rustc_see_the_same_code() {
    must_not_be_proved(
        SEVEN,
        &[
            (
                "",
                r##"'r: { break 'r"\" " }; #[cfg(verus_keep_ghost)] return 7; { r#"""#; } 1"##,
            ),
            (
                "",
                r##"'r: { break 'r"\" " }; #[cfg(not(verus_keep_ghost))] std::process::exit(3); { r#"""#; } 7"##,
            ),
            // The same with the other prefixes that start a raw string.
            (
                "",
                r##"'br: { break 'br"\" " }; #[cfg(verus_keep_ghost)] return 7; { br#"""#; } 1"##,
            ),
            (
                "",
                r##"'cr: { break 'cr"\" " }; #[cfg(verus_keep_ghost)] return 7; { r#"""#; } 1"##,
            ),
        ],
    );
}

/// `verus!` moves the `requires` and the `ensures` inside the function, to the same block as the
/// body, and in Rust the items of a block are visible in all of it. Compiled, the first three
/// return 1. rustc does not accept the others, but `gate` would: `requires` is also a function, and
/// calling it first adds a clause to the contract.
#[test]
fn the_body_cannot_change_what_the_contract_means() {
    let named = SEVEN
        .replace(
            "//@piece",
            "pub open spec fn max(a: int, b: int) -> int { 7 }\n//@piece",
        )
        .replace("r == 7", "r == max(r as int, 0)");
    must_not_be_proved(
        &named,
        &[
            (
                "pub open spec fn max(a: int, b: int) -> int { a }",
                "use ai_seven::*;\n1",
            ),
            ("", "pub open spec fn max(a: int, b: int) -> int { a }\n1"),
            // This one can happen by accident: `vstd::math` has its own `max`.
            ("", "use vstd::math::*;\n1"),
            ("", "requires(false);\n1"),
            ("", "{ requires(false); }\n1"),
            ("", "(requires)(false);\n1"),
            ("", "requires(false) as ();\n1"),
            ("", "vstd::prelude::requires(false);\n1"),
            (
                "pub use vstd::prelude::requires as q;",
                "ai_seven::q(false);\n1",
            ),
        ],
    );
}

/// In spec code every type has a value, even `!`, and a statement of type `!` makes what follows
/// unreachable: verus#3787, open when this Verus came out. Compiled, all of them return 1.
#[test]
fn a_ghost_never_does_not_prove_false() {
    must_not_be_proved(
        SEVEN,
        &[
            ("", "proof { if true { arbitrary::<!>(); } }\n1"),
            ("", "proof { if true { let x: != arbitrary(); x; } }\n1"),
            (
                "",
                "proof { let f: spec_fn() -> ! = arbitrary(); if true { f(); } }\n1",
            ),
            (
                "pub type N = <fn() -> ! as FnOnce<()>>::Output;",
                "proof { if true { arbitrary::<ai_seven::N>(); } }\n1",
            ),
            (
                "pub type N = !;\npub proof fn g() ensures false { arbitrary::<N>(); }",
                "proof { ai_seven::g(); }\n1",
            ),
            (
                "",
                "proof { let f = |u: &()| -> &! { arbitrary() }; if true { *f(&()); } }\n1",
            ),
            (
                "pub open spec fn f<'a>(u: &()) -> &'a ! recommends true { arbitrary() }",
                "proof { let u = (); if true { *ai_seven::f(&u); } }\n1",
            ),
            (
                "pub open spec fn f(u: &()) -> &&! { arbitrary() }",
                "proof { let u = (); if true { **ai_seven::f(&u); } }\n1",
            ),
            (
                "pub proof fn f(u: &()) -> &mut ! opens_invariants none { arbitrary() }",
                "proof { let u = (); if true { *ai_seven::f(&u); } }\n1",
            ),
            (
                "pub proof fn f<'vec>(u: &()) -> &'vec ! { arbitrary() }",
                "proof { let u = (); if true { *ai_seven::f(&u); } }\n1",
            ),
            (
                "pub proof fn g<'a>() ensures false { let x: &'a != arbitrary(); *x; }",
                "proof { ai_seven::g(); }\n1",
            ),
            (
                "pub proof fn g<'a>() ensures false { let x: &'a mut != arbitrary(); *x; }",
                "proof { ai_seven::g(); }\n1",
            ),
        ],
    );
}

/// The borrow checker of rustc loses a `&mut` when an argument of the call leaves with `break`
/// (rust#160598), so `s.x` changes while `s` is borrowed. Compiled, they return 1.
#[test]
fn a_break_inside_a_call_does_not_lose_a_borrow() {
    let helpers = "pub struct S { pub x: u64 }
pub fn put(v: &mut S, y: u64) -> (r: &mut u64)
    ensures *r == y, final(v).x == *final(r)
{ v.x = y; &mut v.x }";
    let bodies = [
        "'b: { o = Some(ai_seven::put(w, match c { false => break 'b, true => 1 })); }",
        "'b: { o = Some(ai_seven::put(w, { if !c { break 'b; } 1 })); }",
        "'b: { o = Some(ai_seven::put(w, [1u64, 1][if c { 0 } else { break 'b }])); }",
        "loop invariant c, decreases 0int { o = Some(ai_seven::put(w, if c { 1 } else { break })); break; }",
    ]
    .map(|call| {
        format!(
            "let mut v = ai_seven::S {{ x: 0 }};
let w = &mut v;
let mut o: Option<&mut u64> = None;
let c = true;
{call}
let s = &*w;
let before = s.x;
match o {{ Some(r) => {{ *r = 2; }}, None => {{}} }}
if before == s.x {{ 7 }} else {{ 1 }}"
        )
    });
    must_not_be_proved(
        SEVEN,
        &bodies.each_ref().map(|body| (helpers, body.as_str())),
    );
}

/// Verus proves the file as `crate::contract`, but it is compiled wherever `output` says. In a crate
/// with its own `mod contract { pub fn base() -> u64 { 1 } }`, all of them call that one and return 1.
#[test]
fn a_path_means_the_same_when_compiled() {
    let with_base = SEVEN.replace(
        "//@piece",
        "pub fn base() -> (r: u64) ensures r == 7 { 7 }\n//@piece",
    );
    must_not_be_proved(
        &with_base,
        &[
            ("", "crate::contract::base()"),
            ("", "super::contract::base()"),
            ("", "self::super::contract::base()"),
            (
                "pub use super::super::contract::base as other;",
                "ai_seven::other()",
            ),
            (
                "pub use super::{super::contract::base as other};",
                "ai_seven::other()",
            ),
        ],
    );
}

/// A known gap, written down in the threat model: Verus does not count memory. If this ever stops
/// passing, the documentation has to be corrected.
#[test]
fn asking_for_too_much_memory_still_passes() {
    for body in [
        "let v: Vec<u64> = Vec::with_capacity(usize::MAX); 7",
        "let v = vec![0u8; usize::MAX]; 7",
    ] {
        assert_eq!(propose("", body).1["verdict"], "proved", "{body}");
    }
}

#[test]
fn right_code_passes_and_wrong_code_says_where() {
    assert_eq!(propose("", "7").1["verdict"], "proved");

    let (code, json) = propose("", "let x = 6;\nx");
    assert_eq!((code, &json["verdict"]), (Some(1), &"rejected".into()));
    let locations = json["errors"][0]["locations"].as_array().unwrap();
    assert!(
        locations
            .iter()
            .any(|l| l["at"] == "contract" && l["code"].as_str().unwrap().contains("r == 7")),
        "{json}"
    );

    let (_, json) = propose("", "let x: u64 = \"a\";\nx");
    assert_eq!(json["errors"][0]["locations"][0]["at"], "body:1", "{json}");
}

#[test]
fn the_contract_and_the_output_cannot_be_touched() {
    let folder = project(SEVEN);
    let path = |n: &str| -> PathBuf { folder.path().join(n) };
    std::fs::write(path("p.txt"), "=== body\n7\n").unwrap();
    let run = |a: &[&str]| fidus(folder.path(), a).status.code();
    assert_eq!(run(&["check"]), Some(1), "the piece is still missing");
    assert_eq!(run(&["verify", "seven", "p.txt", "--accept"]), Some(0));
    assert_eq!(run(&["check"]), Some(0));
    assert_eq!(run(&["gate"]), Some(2), "not generated yet");
    assert_eq!(run(&["generate"]), Some(0));
    assert_eq!(run(&["gate"]), Some(0));

    let bueno = std::fs::read_to_string(path("final.rs")).unwrap();
    std::fs::write(path("final.rs"), bueno.replace("\n7\n", "\n8\n")).unwrap();
    assert_eq!(run(&["gate"]), Some(2));

    std::fs::write(path("seven.accepted/seven.txt"), "=== body\n8\n").unwrap();
    assert_eq!(run(&["generate"]), Some(2));
    assert_eq!(run(&["check"]), Some(1));

    std::fs::write(path("seven.rs"), SEVEN.replace("r == 7", "true")).unwrap();
    for action in ["check", "generate", "gate"] {
        assert_eq!(run(&[action]), Some(2), "{action} with a changed contract");
    }
}

#[test]
fn every_variant_is_proved_and_only_the_chosen_one_is_compiled() {
    let folder = unsealed(SEVEN, "variants = { seven = \"sum\" }\n");
    let run = |a: &[&str]| fidus(folder.path(), a);
    assert!(run(&["seal", "seven"]).status.success());
    let save = |variant: &str, body: &str| {
        let path = folder.path().join("seven.accepted");
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join(variant), format!("=== body\n{body}\n")).unwrap();
    };
    save("seven.txt", "7");
    let output = run(&["check"]);
    assert!(text(&output).contains("seven::seven.sum: missing"));
    assert_eq!(output.status.code(), Some(1));

    save("seven.sum.txt", "3 + 4");
    assert!(run(&["generate"]).status.success());
    let built = std::fs::read_to_string(folder.path().join("final.rs")).unwrap();
    assert!(built.contains("3 + 4") && !built.contains("\n7\n"));

    // Nothing changed in what gets compiled, but one of the saved ones no longer holds.
    save("seven.txt", "8");
    assert_eq!(run(&["gate"]).status.code(), Some(2));
    save("seven.txt", "7");
    assert!(run(&["gate"]).status.success());

    save("other.txt", "7");
    assert!(text(&run(&["gate"])).contains("does not match any piece"));
}

#[test]
fn check_only_repeats_what_depends_on_the_change() {
    let contract = SEVEN.replace(
        "//@end",
        "//@piece eight\npub fn eight() -> (r: u64)\n    ensures r == 8,\n{\n    //@body\n}\n
//@piece nine\npub fn nine() -> (r: u64)\n    ensures r == 9,\n{\n    //@body\n}\n//@end",
    );
    let folder = unsealed(&contract, "");
    let run = |a: &[&str]| fidus(folder.path(), a);
    assert!(run(&["seal", "seven"]).status.success());
    let path = folder.path().join("seven.accepted");
    std::fs::create_dir_all(&path).unwrap();
    let save = |piece: &str, body: &str| {
        std::fs::write(path.join(piece), format!("=== body\n{body}\n")).unwrap();
    };
    save("seven.txt", "7");
    save("eight.txt", "seven() + 1");
    save("nine.txt", "9");
    assert!(run(&["check"]).status.success());
    save("seven.txt", "3 + 4");
    let output = text(&run(&["check"]));
    let lines: Vec<&str> = output.lines().collect();
    assert_eq!(
        lines,
        [
            "✔ seven::seven",
            "✔ seven::eight",
            "✔ seven::nine (unchanged)"
        ]
    );
}

#[test]
fn a_useless_contract_is_not_sealed() {
    let impossible = SEVEN.replace(
        "seven() -> (r: u64)",
        "seven(n: u64) -> (r: u64)\n    requires n < 3, n > 5,",
    );
    let typo = SEVEN.replace("r == 7", "r == sevn");
    let with_cheat = SEVEN.replace(
        "//@piece",
        "pub proof fn gift() ensures false { admit(); }\n//@piece",
    );
    for (contract, reason) in [
        (impossible, "no input satisfies"),
        (typo, "has an error"),
        (with_cheat, "has an error"),
    ] {
        let folder = unsealed(&contract, "");
        let output = fidus(folder.path(), &["seal", "seven"]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(text(&output).contains(reason), "{}", text(&output));
        assert!(!folder.path().join("seven.seal").exists());
    }
}

/// `--timeout 0` never lets Verus finish. That is not an answer, so nothing may be claimed from it.
#[test]
fn running_out_of_time_approves_nothing() {
    let folder = unsealed(&SEVEN.replace("r == 7", "r == sevn"), "");
    let output = fidus(folder.path(), &["seal", "seven", "--timeout", "0"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(text(&output).contains("--timeout"), "{}", text(&output));
    assert!(!folder.path().join("seven.seal").exists());

    let output = fidus(folder.path(), &["examine", "seven", "--timeout", "0"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(!text(&output).contains("✔"), "{}", text(&output));
}

/// Z3 stops after a fixed amount of effort, long before the time limit.
#[test]
fn running_out_of_effort_says_what_to_do_and_is_not_a_rejected_bug() {
    let contract = SEVEN
        .replace(
            "//@piece seven\n",
            "pub open spec fn hard(f: spec_fn(int) -> int) -> bool {
    forall|x: int, y: int| #![trigger f(x), f(y)]
        f(x + y) == f(x) + f(y) && f(x - y) == f(x) - f(y)
            && f(f(x) * f(y)) == f(x) * f(y) * f(1)
}
//@piece seven\n",
        )
        .replace(
            "pub fn seven() -> (r: u64)\n    ensures r == 7,",
            "#[verifier::rlimit(1)]
pub fn seven(n: u64, Ghost(f): Ghost<spec_fn(int) -> int>) -> (r: u64)
    ensures r == n || (hard(f) ==> f(r as int) * f(n as int) != 77),",
        );
    let folder = unsealed(&contract, "");
    let path = folder.path().join("seven.accepted");
    std::fs::create_dir_all(&path).unwrap();
    let run = |a: &[&str]| fidus(folder.path(), a);
    assert!(run(&["seal", "seven"]).status.success());

    std::fs::write(
        folder.path().join("p.txt"),
        "=== body\nif n < 5 { 5 } else { n }\n",
    )
    .unwrap();
    let output = run(&["verify", "seven", "p.txt"]);
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["verdict"], "rejected", "{json}");
    let error = &json["errors"][0];
    assert!(
        error["message"].as_str().unwrap().contains("rlimit"),
        "{json}"
    );
    let note = error["notes"][0].as_str().unwrap_or("");
    assert!(note.contains("does not mean it is false"), "{json}");

    // This one is right, but none of the bugs planted in it can be decided.
    std::fs::write(
        path.join("seven.txt"),
        "=== body\nif n == 5 { 5 } else { n }\n",
    )
    .unwrap();
    let output = text(&run(&["examine", "seven"]));
    assert!(
        output.contains(" 0 planted bugs rejected, 0 accepted"),
        "{output}"
    );
    assert!(!output.contains(" 0 not counted"), "{output}");
}

/// A `requires` that the prover cannot decide may be impossible. The person can still seal it, but
/// has to be told.
#[test]
fn sealing_what_could_not_be_checked_says_so() {
    let contract = SEVEN
        .replace(
            "//@piece seven\n",
            "pub open spec fn hard(f: spec_fn(int) -> int) -> bool {
    forall|x: int, y: int| #![trigger f(x), f(y)]
        f(x + y) == f(x) + f(y) && f(x - y) == f(x) - f(y)
            && f(f(x) * f(y)) == f(x) * f(y) * f(1)
}
//@piece easy
pub fn easy(n: u64) -> (r: u64)
    requires n < 3,
    ensures r == 7,
{
    //@body
}
//@piece seven
#[verifier::rlimit(1)]
",
        )
        .replace(
            "seven() -> (r: u64)",
            "seven(n: u64, Ghost(f): Ghost<spec_fn(int) -> int>) -> (r: u64)
    requires hard(f), f(n as int) != 0,",
        );
    let folder = unsealed(&contract, "");
    let output = fidus(folder.path(), &["seal", "seven"]);
    let said = text(&output);
    assert_eq!(output.status.code(), Some(0), "{said}");
    assert!(folder.path().join("seven.seal").exists());
    assert_eq!(said.matches("NOT CHECKED").count(), 1, "{said}");
    assert!(
        said.contains("WARNING: sealed without checking the `requires` of: seven."),
        "{said}"
    );

    // The rest of the exam goes on.
    let output = fidus(folder.path(), &["examine", "seven"]);
    let said = text(&output);
    assert_eq!(output.status.code(), Some(0), "{said}");
    assert!(said.contains("NOT CHECKED"), "{said}");
    assert!(
        said.contains("filler") || said.contains("only return"),
        "{said}"
    );
    let said = text(&fidus(folder.path(), &["examine", "easy"]));
    assert!(!said.contains("NOT CHECKED"), "{said}");
}

/// A filler whose proof runs out of effort must be reported as undecided, not as rejected.
#[test]
fn examine_warns_when_a_filler_cannot_be_decided() {
    let contract = SEVEN
        .replace(
            "//@piece seven\n",
            "pub open spec fn hard(f: spec_fn(int) -> int) -> bool {
    forall|x: int, y: int| #![trigger f(x), f(y)]
        f(x + y) == f(x) + f(y) && f(x - y) == f(x) - f(y)
            && f(f(x) * f(y)) == f(x) * f(y) * f(1)
}
//@piece seven\n",
        )
        .replace(
            "pub fn seven() -> (r: u64)\n    ensures r == 7,",
            "#[verifier::rlimit(1)]
pub fn seven(n: u64, Ghost(f): Ghost<spec_fn(int) -> int>) -> (r: u64)
    ensures hard(f) ==> f(r as int + 1) * f(n as int + 1) != 77,",
        );
    let folder = unsealed(&contract, "");
    let output = fidus(folder.path(), &["examine", "seven"]);
    let said = text(&output);
    assert_eq!(output.status.code(), Some(0), "{said}");
    assert!(
        said.contains("could not decide whether only returning `0` meets it"),
        "{said}"
    );
    assert!(
        said.contains("could not decide whether only returning `n` meets it"),
        "{said}"
    );
    assert!(!said.contains("no filler answer"), "{said}");
}

#[test]
fn examine_warns_when_the_contract_asks_for_little() {
    let lazy_body = SEVEN
        .replace("seven() -> (r: u64)", "seven(v: u64) -> (r: u64)")
        .replace("r == 7", "r <= v");
    let folder = unsealed(&lazy_body, "");
    let path = folder.path().join("seven.accepted");
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(
        path.join("seven.txt"),
        "=== body\nif v > 5 { 5 } else { v }\n",
    )
    .unwrap();
    let output = fidus(folder.path(), &["examine"]);
    let text = text(&output);
    assert_eq!(output.status.code(), Some(0), "{text}");
    for warning in [
        "only returns `0`",
        "only returns `v`",
        "let through body:1: `5` to `6`",
    ] {
        assert!(text.contains(warning), "{warning}\n{text}");
    }
    assert!(!text.contains("possible bugs"), "{text}");

    // Trying only some of them is said out loud.
    let output = fidus(folder.path(), &["examine", "--mutants", "2"]);
    let text = self::text(&output);
    assert!(text.contains("only 2 of 4 possible bugs tried"), "{text}");
}

#[test]
fn another_version_of_verus_is_rejected() {
    let folder = project(SEVEN);
    let path = folder.path().join("fidus.toml");
    let config = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, config.replace(&version(), "0.0.0")).unwrap();
    let output = fidus(folder.path(), &["gate"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(text(&output).contains("asks for Verus 0.0.0"));
}

/// `gen` is a reserved keyword in Rust 2024 and a valid identifier in Rust 2021.
#[test]
fn verus_uses_rust_2024_by_default_and_honors_edition() {
    let folder = project(SEVEN);
    let config_path = folder.path().join("fidus.toml");
    let base_config = std::fs::read_to_string(&config_path).unwrap();
    std::fs::write(
        folder.path().join("gen.txt"),
        "=== body\nlet gen = 7;\ngen\n",
    )
    .unwrap();
    std::fs::write(folder.path().join("ok.txt"), "=== body\n7\n").unwrap();

    // Default (no `edition` key): Verus runs as Rust 2024 and rejects `gen`.
    let output = fidus(folder.path(), &["verify", "seven", "gen.txt"]);
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(1), "{json}");
    assert_eq!(
        (&json["verdict"], &json["compiles"]),
        (&"rejected".into(), &false.into()),
        "{json}"
    );
    assert!(
        json["errors"][0]["message"]
            .as_str()
            .unwrap_or("")
            .contains("`gen`"),
        "{json}"
    );

    // Explicit `edition = "2024"`: still rejects `gen`, proves valid code.
    std::fs::write(&config_path, format!("edition = \"2024\"\n{base_config}")).unwrap();
    let output = fidus(folder.path(), &["verify", "seven", "gen.txt"]);
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(1), "{json}");
    assert_eq!(json["compiles"], false, "{json}");
    let output = fidus(folder.path(), &["verify", "seven", "ok.txt", "--accept"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output));

    // Explicit `edition = "2021"`: `gen` is a valid identifier and passes verification.
    std::fs::write(&config_path, format!("edition = \"2021\"\n{base_config}")).unwrap();
    let output = fidus(folder.path(), &["verify", "seven", "gen.txt"]);
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(0), "{json}");
    assert_eq!(json["verdict"], "proved", "{json}");

    // Switching editions invalidates the cache used by `check`.
    assert_eq!(
        text(&fidus(folder.path(), &["check"])).trim(),
        "✔ seven::seven"
    );
    assert_eq!(
        text(&fidus(folder.path(), &["check"])).trim(),
        "✔ seven::seven (unchanged)"
    );
    std::fs::write(&config_path, format!("edition = \"2024\"\n{base_config}")).unwrap();
    assert_eq!(
        text(&fidus(folder.path(), &["check"])).trim(),
        "✔ seven::seven"
    );
    assert_eq!(
        text(&fidus(folder.path(), &["check"])).trim(),
        "✔ seven::seven (unchanged)"
    );

    // An unsupported edition is rejected with a clear error.
    std::fs::write(&config_path, format!("edition = \"2018\"\n{base_config}")).unwrap();
    let output = fidus(folder.path(), &["check"]);
    let said = text(&output);
    assert_eq!(output.status.code(), Some(2), "{said}");
    assert!(
        said.contains("2018") && said.contains("2021") && said.contains("2024"),
        "{said}"
    );
}

/// The exam of the examples in this repository. The two changes that pass are not bugs: searching by
/// thirds also finds it, and by that point `here == x` was already ruled out.
#[test]
fn the_example_contracts_tell_real_bugs_apart() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    for (piece, survivors) in [("encode", 0), ("search", 2)] {
        let output = text(&fidus(&root, &["examine", piece]));
        assert!(
            output.contains(&format!("rejected, {survivors} accepted")),
            "{output}"
        );
        assert!(output.contains("no filler answer"), "{output}");
    }
}

#[test]
fn the_loop_fixes_gives_up_and_notices_when_it_is_stuck() {
    let cases = [
        // Fails, reads the error and fixes it.
        (
            "if grep -q 'Why it did not pass'; then echo '=== body\n7'; else echo '=== body\n6'; fi",
            Some(0),
            "proved",
            2,
            "",
        ),
        (
            "echo '=== give up\nit is impossible'",
            Some(1),
            "gave_up",
            1,
            "it is impossible",
        ),
        ("echo '=== body\n6'", Some(1), "gave_up", 2, "same proposal"),
        (
            "echo \"=== body\nlet x = $FIDUS_ATTEMPT;\n6\"",
            Some(1),
            "gave_up",
            3,
            "same errors",
        ),
        // The same failure three times, one line further down each time.
        (
            "echo '=== body'; seq $FIDUS_ATTEMPT | sed 's/.*/\\/\\/ note/'; echo 6",
            Some(1),
            "gave_up",
            3,
            "same errors",
        ),
        // Goes back to something that had already failed.
        (
            "echo \"=== body\n$((FIDUS_ATTEMPT % 2))\"",
            Some(1),
            "gave_up",
            3,
            "same proposal as in attempt 1",
        ),
        (
            "echo \"=== body\n$FIDUS_ATTEMPT\"",
            Some(1),
            "gave_up",
            4,
            "out of attempts",
        ),
        ("exit 9", Some(1), "gave_up", 1, "failed"),
        ("sleep 30", Some(1), "gave_up", 1, "in time"),
        ("echo hello", Some(1), "gave_up", 2, "same proposal"),
    ];
    std::thread::scope(|s| {
        for (ai, code, end, attempts, reason) in cases {
            s.spawn(move || {
                let folder = project(SEVEN);
                let max = if reason == "out of attempts" {
                    "4"
                } else {
                    "8"
                };
                let output = fidus(
                    folder.path(),
                    &[
                        "loop",
                        "seven",
                        "--ai",
                        ai,
                        "--max",
                        max,
                        "--ai-timeout",
                        "10",
                    ],
                );
                let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
                assert_eq!(output.status.code(), code, "{ai}: {json}");
                assert_eq!(
                    (&json["outcome"], &json["attempts"]),
                    (&end.into(), &attempts.into()),
                    "{ai}: {json}"
                );
                assert!(
                    json["reason"].as_str().unwrap_or("").contains(reason),
                    "{ai}: {json}"
                );
            });
        }
    });
}

#[test]
fn the_ai_sees_what_it_already_tried_but_not_all_of_it_again() {
    let folder = project(SEVEN);
    let ai = r#"cat > prompt-$FIDUS_ATTEMPT
        if [ $FIDUS_ATTEMPT = 3 ]; then echo oops; exit; fi
        printf '=== helpers\npub proof fn same() {}\n=== body\n10%s\n' $FIDUS_ATTEMPT"#;
    fidus(folder.path(), &["loop", "seven", "--ai", ai, "--max", "8"]);
    let prompt =
        |n: u32| std::fs::read_to_string(folder.path().join(format!("prompt-{n}"))).unwrap();
    assert!(!prompt(2).contains("Earlier attempts"), "{}", prompt(2));

    let fifth = prompt(5);
    let (earlier, previous) = fifth.split_once("## Your previous attempt").unwrap();
    let (_, earlier) = earlier.split_once("## Earlier attempts").unwrap();
    for expected in [
        "Attempt 1.\n\nIt failed with:\n\n- postcondition not satisfied `101` `ensures r == 7,`\n",
        "Attempt 2 changed:\n\n```diff\n- 101\n+ 102\n```\n",
        "Attempt 3.\n\nIt failed with:\n\n- missing the section `=== body`\n",
        // Against the last one that could be read.
        "Attempt 4 changed:\n\n```diff\n- 102\n+ 104\n```\n",
    ] {
        assert!(earlier.contains(expected), "{expected}\n{fifth}");
    }
    assert!(!earlier.contains("fn same"), "{fifth}");
    assert_eq!(previous.matches("fn same").count(), 1, "{fifth}");
    assert!(previous.contains("\n104\n"), "{fifth}");

    // Only the latest ones, so the prompt does not grow without end.
    let eighth = prompt(8);
    assert!(
        eighth.contains("Attempt 2 changed") && !eighth.contains("Attempt 1."),
        "{eighth}"
    );
}

#[test]
fn the_loop_does_not_stop_while_fixing_the_same_error_on_different_lines() {
    // Syntax: three identical broken lines, fixed one per attempt.
    let syntax = r#"
        echo '=== body'
        echo 'let x: u64 = 3;'
        for n in 1 2 3; do
            if [ $n -lt $FIDUS_ATTEMPT ]; then
                echo 'assert(0 <= (x as int) < 7);'
            else
                echo 'assert(0 <= x as int < 7);'
            fi
        done
        echo 7"#;

    // Verification: three identical assertions, failing one at a time on different lines.
    let proof = r#"
        echo '=== body'
        for n in 1 2 3; do
            if [ $n -eq $FIDUS_ATTEMPT ]; then
                echo 'let x: u64 = 0;'
            else
                echo 'let x: u64 = 7;'
            fi
            echo 'assert(x == 7);'
        done
        echo 7"#;

    // Repeating an attempt that is no longer shown in the prompt must not stop the loop,
    // while repeating one that is still shown must.
    let forgotten = r#"
        if [ $FIDUS_ATTEMPT -le 7 ]; then
            printf '=== body\n10%s\n' "$FIDUS_ATTEMPT"
        elif [ $FIDUS_ATTEMPT -eq 8 ]; then
            printf '=== body\n101\n'
        else
            printf '=== body\n7\n'
        fi"#;
    let remembered = r#"
        if [ $FIDUS_ATTEMPT -le 7 ]; then
            printf '=== body\n10%s\n' "$FIDUS_ATTEMPT"
        else
            printf '=== body\n102\n'
        fi"#;

    for (ai, code, outcome, attempts, reason) in [
        (syntax, Some(0), "proved", 4, ""),
        (proof, Some(0), "proved", 4, ""),
        (forgotten, Some(0), "proved", 9, ""),
        (
            remembered,
            Some(1),
            "gave_up",
            8,
            "same proposal as in attempt 2",
        ),
    ] {
        let folder = project(SEVEN);
        let output = fidus(folder.path(), &["loop", "seven", "--ai", ai, "--max", "10"]);
        let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.code(), code, "{ai}: {json}");
        assert_eq!(
            (&json["outcome"], &json["attempts"]),
            (&outcome.into(), &attempts.into()),
            "{ai}: {json}"
        );
        assert!(
            json["reason"].as_str().unwrap_or("").contains(reason),
            "{ai}: {json}"
        );
    }
}

#[test]
fn from_the_second_attempt_the_ai_may_send_only_the_changes() {
    let folder = project(SEVEN);
    // The second one does not fit, and must not be applied even in part. The third one does.
    let ai = r#"cat > prompt-$FIDUS_ATTEMPT; case $FIDUS_ATTEMPT in
        1) printf '=== helpers\npub fn six() -> (r: u64) ensures r == 6 { 6 }\n=== body\nlet x = 1;\nai_seven::six()\n';;
        2) printf '=== replace\nlet x = 1;\n=== with\nlet x = 3;\n=== replace\nnot there\n=== with\n\n';;
        *) printf '=== replace\nai_seven::six()\n=== with\nai_seven::six() + x\n';;
    esac"#;
    let output = fidus(folder.path(), &["loop", "seven", "--ai", ai]);
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        (&json["outcome"], &json["attempts"]),
        (&"proved".into(), &3.into()),
        "{json}"
    );
    // What is saved is the whole proposal, not the change.
    let saved = std::fs::read_to_string(folder.path().join("seven.accepted/seven.txt")).unwrap();
    assert!(
        saved.contains("ensures r == 6") && saved.contains("let x = 1;\nai_seven::six() + x"),
        "{saved}"
    );

    let prompt =
        |n: u32| std::fs::read_to_string(folder.path().join(format!("prompt-{n}"))).unwrap();
    assert!(!prompt(1).contains("=== replace"));
    assert!(prompt(2).contains("=== replace"));
    let third = prompt(3);
    let (before, after) = third.split_once("## Your last answer").unwrap();
    assert!(
        before.contains("let x = 1;") && !before.contains("let x = 3;"),
        "{third}"
    );
    assert!(
        after.contains("edit 2: this text is not in your previous attempt"),
        "{third}"
    );
}

/// Each edit looks harmless on its own; the filter has to read the result.
#[test]
fn edits_go_through_the_same_filter() {
    for (old, new) in [("sume", "assume"), ("7 }", "7 } } pub fn other() { {")] {
        let folder = project(SEVEN);
        let ai = format!(
            "if [ $FIDUS_ATTEMPT = 1 ]; then printf '=== body\n{{ sume(false); 7 }}\n'; \
             else printf '=== replace\n{old}\n=== with\n{new}\n'; fi"
        );
        let output = fidus(folder.path(), &["loop", "seven", "--ai", &ai, "--max", "2"]);
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        let log = folder.path().join("target/fidus-attempts.jsonl");
        let log = std::fs::read_to_string(log).unwrap();
        let last: serde_json::Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
        assert_eq!(last["response"]["verdict"], "cheat", "{last}");
    }
}

/// The mistakes an AI makes most often in the syntax of Verus, with what Verus really answers.
#[test]
fn a_mistake_in_the_syntax_comes_with_what_to_write() {
    const SUBSET: &str = "vstd::seq_lib::lemma_len_subset(Set::<int>::empty(), Set::empty());";
    let cases = [
        ("", "assert(0 <= 3u64 as int < 7); 7", "(i as int) < n"),
        (
            "",
            "assert(forall|a: int, b: int| 0 < a < b ==> a + 1 < b + 1); 7",
            "#![trigger s[i], s[j]]",
        ),
        (
            "",
            "proof { let s: Set<int> = Set::new(|i: int| i > 0); } 7",
            "`ISet::new(f)`",
        ),
        (
            "proof fn a() {}",
            "proof { ai_seven::a(); } 7",
            "with `pub`",
        ),
        (
            "pub proof fn max() {}",
            "proof { max(); } 7",
            "`ai_seven::max`",
        ),
        ("", "proof { ai_seven::a(); } 7", "no `=== helpers`"),
        (
            "",
            "proof { let s = seq![1int]; vstd::seq_lib::unique_seq_to_set(s); } 7",
            "`x.unique_seq_to_set(...)` where `x` is a `Seq`",
        ),
        (
            "",
            &format!("proof {{ {SUBSET} }} 7"),
            "`vstd::set_lib::lemma_len_subset`",
        ),
        (
            "",
            "let v = vec![7u64]; proof { v@.lemma_multiset_no_duplicates(); } v[0]",
            "lemma_multiset_has_no_duplicates",
        ),
        (
            "",
            "if 3u64 as u128 < 7 { 7 } else { 7 }",
            "(x as u128) < y",
        ),
        (
            "",
            "let v = vec![7u64]; let i: usize = 0; proof { assert(v@[i] == 7); } v[0]",
            "s[i as int]",
        ),
        (
            "",
            "let v = vec![7u64]; proof { let n: nat = 0; assert(v@[n] == 7); } v[0]",
            "s[i as int]",
        ),
        (
            "pub open spec fn sp(x: u64) -> bool { x == 7 }",
            "if ai_seven::sp(7) { 7 } else { 7 }",
            "spec fn",
        ),
    ];
    std::thread::scope(|s| {
        for half in cases.chunks(5) {
            s.spawn(move || {
                for (helpers, body, expected) in half {
                    let (code, json) = propose(helpers, body);
                    assert_eq!(code, Some(1), "{body}: {json}");
                    let note = json["errors"][0]["notes"][0].as_str().unwrap_or("");
                    assert!(note.contains(expected), "{body}: {json}");
                }
            });
        }
    });

    // Atomic `parts` without ✔/✘ are dropped, and rustc noise notes are filtered out.
    let (_, atomic) = propose("", "6");
    assert!(atomic["errors"][0].get("parts").is_none(), "{atomic}");
    let (_, indexed) = propose(
        "",
        "let v = vec![7u64]; let i: usize = 0; proof { assert(v@[i] == 7); } v[0]",
    );
    let notes_text = indexed["errors"][0]["notes"].to_string();
    assert!(!notes_text.contains("method defined here"), "{indexed}");
    assert!(
        !notes_text.contains("shadowing the methods of the same name"),
        "{indexed}"
    );
    assert!(!notes_text.contains("other available methods"), "{indexed}");
}

#[test]
fn rustc_advice_says_what_to_write() {
    let (_, json) = propose("", "proof { let s = set_int_range(0, 3); } 7");
    let notes = json["errors"][0]["notes"].to_string();
    assert!(
        notes.contains("`use vstd::set_lib::set_int_range;`, inside `proof { }`"),
        "{json}"
    );
    // That path would not exist where the result gets compiled.
    let (_, json) = propose("pub proof fn max() {}", "proof { max(); } 7");
    assert!(!json.to_string().contains("use crate::"), "{json}");
}

#[test]
fn pub_helpers_can_be_called_directly_without_shadowing_the_contract() {
    let helpers = "\
pub open spec fn is_seven(n: int) -> bool { n == 7 }
pub proof fn lemma_seven(n: int) requires n == 7 ensures is_seven(n) {}
pub fn make_seven() -> (r: u64) ensures r == 7 { 7 }
";
    let body =
        "let r = make_seven();\nproof { lemma_seven(r as int); assert(is_seven(r as int)); }\nr";
    assert_eq!(propose(helpers, body).1["verdict"], "proved");

    // Leading inner attributes stay on the function, outside the helper-import block.
    let with_rlimit = format!("#![verifier::rlimit(20)]\n{body}");
    assert_eq!(propose(helpers, &with_rlimit).1["verdict"], "proved");

    // Explicit `ai_NAME::` prefix continues to work.
    let explicit = "let r = ai_seven::make_seven();\n\
        proof { ai_seven::lemma_seven(r as int); assert(ai_seven::is_seven(r as int)); }\n\
        r";
    assert_eq!(propose(helpers, explicit).1["verdict"], "proved");

    // A helper whose name matches a contract `spec fn` is never auto-imported and cannot shadow it.
    let named = SEVEN
        .replace(
            "//@piece",
            "pub open spec fn lucky(n: int) -> bool { n == 7 }\n//@piece",
        )
        .replace("r == 7", "lucky(r as int)");
    let (code, json) = propose_to(
        &named,
        "pub open spec fn lucky(n: int) -> bool { true }",
        "assert(lucky(1));\n1",
    );
    assert_eq!(code, Some(1), "{json}");
    assert_eq!(json["verdict"], "rejected", "{json}");
}

#[test]
fn the_prompt_leaves_out_what_the_piece_does_not_reach() {
    let contract = SEVEN
        .replace(
            "//@piece",
            "pub open spec fn lucky(n: u64) -> bool { n == 7 }
pub open spec fn unlucky(n: u64) -> bool { n == 13 }
//@piece thirteen
/// Bad luck.
pub fn thirteen() -> (r: u64)
    ensures unlucky(r),
{
    //@body
}
//@piece",
        )
        .replace("r == 7", "lucky(r)");
    let folder = unsealed(&contract, "");
    let run = |a: &[&str]| fidus(folder.path(), a);
    assert!(run(&["seal", "seven"]).status.success());
    let path = folder.path().join("seven.accepted");
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(path.join("thirteen.txt"), "=== body\n13\n").unwrap();

    let short = text(&run(&["prompt", "seven"]));
    assert!(short.contains("fn lucky(n: u64)"), "{short}");
    assert!(!short.contains("fn unlucky"), "{short}");
    assert!(!short.contains("Left out"), "{short}");
    assert!(!short.contains("Already proved too"), "{short}");
    assert!(
        !short.contains("thirteen") && !short.contains("Bad luck"),
        "{short}"
    );
    let full = text(&run(&["prompt", "seven", "--full"]));
    assert!(
        full.contains("fn unlucky") && full.contains("ensures unlucky(r)"),
        "{full}"
    );

    // The loop asks with the short one, and what was left out can still be used.
    let ai = "cat > prompt; echo '=== body\nlet n = thirteen(); assert(unlucky(n)); n - 6'";
    let output = run(&["loop", "seven", "--ai", ai]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let sent = std::fs::read_to_string(folder.path().join("prompt")).unwrap();
    assert_eq!(sent, short);
}

#[test]
fn a_contract_with_windows_line_endings_works() {
    let folder = unsealed(&SEVEN.replace('\n', "\r\n"), "");
    std::fs::write(folder.path().join("p.txt"), "=== body\r\n7\r\n").unwrap();
    for action in [
        &["seal", "seven"][..],
        &["verify", "seven", "p.txt", "--accept"],
        &["generate"],
        &["gate"],
    ] {
        let output = fidus(folder.path(), action);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
    }
}

#[test]
fn generate_changes_nothing_unless_every_contract_passes() {
    let folder = project(SEVEN);
    let path = |n: &str| folder.path().join(n);
    let config = std::fs::read_to_string(path("fidus.toml")).unwrap();
    let second = "[[contract]]\npath = \"other.rs\"\noutput = \"other-final.rs\"\n";
    std::fs::write(path("fidus.toml"), config + second).unwrap();
    std::fs::write(path("other.rs"), SEVEN).unwrap();
    for name in ["seven", "other"] {
        std::fs::create_dir_all(path(&format!("{name}.accepted"))).unwrap();
        std::fs::write(path(&format!("{name}.accepted/seven.txt")), "=== body\n7\n").unwrap();
    }
    let run = |a: &[&str]| fidus(folder.path(), a);
    assert!(run(&["seal", "other"]).status.success());
    assert!(run(&["generate"]).status.success());
    let before = std::fs::read_to_string(path("final.rs")).unwrap();

    // The first one still passes, with something new to write. The second one does not.
    std::fs::write(path("seven.accepted/seven.txt"), "=== body\n3 + 4\n").unwrap();
    std::fs::write(path("other.accepted/seven.txt"), "=== body\n8\n").unwrap();
    let output = run(&["generate"]);
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(text(&output).contains("no file was changed"), "{output:?}");
    assert_eq!(std::fs::read_to_string(path("final.rs")).unwrap(), before);

    std::fs::write(path("other.accepted/seven.txt"), "=== body\n7\n").unwrap();
    assert!(run(&["generate"]).status.success());
    let after = std::fs::read_to_string(path("final.rs")).unwrap();
    assert!(after.contains("3 + 4"));
    assert!(run(&["gate"]).status.success());
}

#[test]
fn incomplete_output_from_verus_or_ai_is_reported() {
    use std::os::unix::fs::PermissionsExt;

    let folder = unsealed(SEVEN, "");
    let real_verus = std::env::var("VERUS").unwrap_or_else(|_| "verus".into());
    let fake_verus = folder.path().join("fake-verus.sh");
    // Emits a diagnostic on stderr and truncated JSON on stdout while a daemon holds the pipes.
    std::fs::write(
        &fake_verus,
        format!(
            "#!/bin/sh
if [ \"$1\" = \"--version\" ]; then
    exec \"{real_verus}\" --version
fi
perl -MPOSIX -e 'exit if fork; POSIX::setsid(); sleep 20'
printf '{{\"level\":\"error\",\"message\":\"boom\",\"spans\":[]}}\n' >&2
printf '{{\"verification-results\":'
exit 1
"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&fake_verus, std::fs::Permissions::from_mode(0o755)).unwrap();

    // Without knowing the output was cut off, `seal` read truncated JSON as `compiles: false`
    // and blamed the contract.
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-fidus"))
        .args(["fidus", "seal", "seven"])
        .env("VERUS", &fake_verus)
        .current_dir(folder.path())
        .output()
        .unwrap();
    let said = text(&output);
    assert_eq!(output.status.code(), Some(2), "{said}");
    assert!(said.contains("incomplete"), "{said}");
    assert!(!said.contains("the contract has an error"), "{said}");
    assert!(!said.contains("without saying why"), "{said}");

    // Same for `--ai`: truncated output while pipes stayed open must not be blamed as `malformed`.
    let folder = project(SEVEN);
    let ai = "perl -MPOSIX -e 'exit if fork; POSIX::setsid(); sleep 20'; printf '=== helpers\\n'";
    let output = fidus(folder.path(), &["loop", "seven", "--ai", ai, "--max", "2"]);
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(1), "{json}");
    assert_eq!(json["attempts"], 1, "{json}");
    assert!(
        json["reason"].as_str().unwrap_or("").contains("incomplete"),
        "{json}"
    );

    // If `--ai` left a daemon holding the pipes open but did write a valid proposal, it still
    // warns and lets Verus check it.
    let ai_ok =
        "perl -MPOSIX -e 'exit if fork; POSIX::setsid(); sleep 20'; printf '=== body\\n7\\n'";
    let output = fidus(
        folder.path(),
        &["loop", "seven", "--ai", ai_ok, "--max", "2"],
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let err = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{json}\n{err}");
    assert_eq!(json["outcome"], "proved", "{json}");
    assert!(err.contains("may be incomplete"), "{err}");
}
