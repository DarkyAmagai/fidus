//! Runs `install.sh` in a temporary folder, with a fake network, rustup and Cargo. The release
//! workflow installs the real thing on every platform.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

const SCRIPT: &str = include_str!("../../../install.sh");

/// Serves the files in `$RELEASE` by their name, answers 404 to the rest, and has no network at all
/// if that folder does not exist.
const CURL: &str = r#"
while [ $# -gt 1 ]; do
    case $1 in
        -o) out=$2; shift ;;
        -w) status=1; shift ;;
        --*) ;;
        -*f*) fail=1 ;;
    esac
    shift
done
[ -d "$RELEASE" ] || { echo "curl: (6) Could not resolve host" >&2; exit 6; }
if [ -f "$RELEASE/${1##*/}" ]; then
    cp "$RELEASE/${1##*/}" "$out"; code=200
else
    [ -z "${fail-}" ] || exit 22
    echo "Not Found" > "$out"; code=404
fi
[ -z "${status-}" ] || printf %s "$code"
"#;

/// Pretends to build fidus: puts the binary in the folder that follows `--root`.
const CARGO: &str = r#"
until [ "$1" = --root ]; do shift; done
mkdir -p "$2/bin"
cp "$BINARY" "$2/bin/cargo-fidus"
"#;

struct Machine(tempfile::TempDir);

impl Machine {
    /// With Verus already installed, because its checksum is real and cannot be faked.
    fn new() -> Self {
        let machine = Self(tempfile::tempdir().unwrap());
        let version = env!("CARGO_PKG_VERSION");
        machine.program("tools/curl", CURL);
        machine.program("tools/cargo", CARGO);
        machine.program("tools/rustup", "");
        machine.program("tools/unzip", "");
        machine.program("binary", &format!("echo cargo fidus {version}"));
        fs::create_dir_all(machine.path("home/verus")).unwrap();
        fs::write(machine.path("home/verus/.fidus"), verus_sum()).unwrap();
        machine
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn program(&self, name: &str, code: &str) {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("#!/bin/sh\n{code}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Publishes this version, packaged like the release workflow does.
    fn publish(&self) {
        let code = r#"
            name=cargo-fidus-v$VERSION-$TARGET
            mkdir -p "$RELEASE" "$name"
            cp "$BINARY" "$name/cargo-fidus"
            tar -czf "$RELEASE/$name.tar.gz" "$name"
            cd "$RELEASE"
            if command -v sha256sum >/dev/null; then sha256sum -- *.tar.gz; else shasum -a 256 -- *.tar.gz; fi > SHA256SUMS
        "#;
        let done = self.sh().args(["-euc", code]).status().unwrap();
        assert!(done.success());
    }

    fn sh(&self) -> Command {
        let path = std::env::var("PATH").unwrap();
        let mut sh = Command::new("sh");
        sh.current_dir(self.0.path())
            .env("PATH", format!("{}:{path}", self.path("tools").display()))
            .env("FIDUS_HOME", self.path("home"))
            .env("CARGO_HOME", self.path("cargo"))
            .env("RELEASE", self.path("release"))
            .env("BINARY", self.path("binary"))
            .env("VERSION", env!("CARGO_PKG_VERSION"))
            .env("TARGET", target());
        sh
    }

    /// Whether it ended well, and everything it said.
    fn install(&self, arguments: &[&str]) -> (bool, String) {
        let output = self
            .sh()
            .args(["-c", SCRIPT, "install.sh"])
            .args(arguments)
            .output()
            .unwrap();
        let said = [output.stdout, output.stderr].concat();
        (output.status.success(), String::from_utf8(said).unwrap())
    }

    fn installed(&self) -> bool {
        self.path("cargo/bin/cargo-fidus").exists()
    }
}

fn target() -> String {
    let system = match std::env::consts::OS {
        "linux" => "unknown-linux-musl",
        _ => "apple-darwin",
    };
    format!("{}-{system}", std::env::consts::ARCH)
}

/// The checksum of Verus that the script expects on this machine.
fn verus_sum() -> &'static str {
    let here = SCRIPT
        .split_once(&format!("target={}", target()))
        .unwrap()
        .1;
    let sum = here.split_once("verus_sum=").unwrap().1;
    sum.split_once(' ').unwrap().0
}

fn is_empty(folder: &Path) -> bool {
    !folder.exists() || fs::read_dir(folder).unwrap().next().is_none()
}

#[test]
fn installs_what_was_published_and_removes_it() {
    let machine = Machine::new();
    machine.publish();
    for _ in 0..2 {
        let (ok, said) = machine.install(&[]);
        assert!(ok && machine.installed(), "{said}");
        assert!(said.contains("Downloading fidus"), "{said}");
    }
    let (ok, said) = machine.install(&["--uninstall"]);
    assert!(ok, "{said}");
    assert!(is_empty(&machine.path("home")) && is_empty(&machine.path("cargo/bin")));
}

#[test]
fn builds_it_only_if_this_version_was_not_published() {
    let machine = Machine::new();
    fs::create_dir(machine.path("release")).unwrap();
    let (ok, said) = machine.install(&[]);
    assert!(ok && machine.installed(), "{said}");
    assert!(said.contains("Building fidus"), "{said}");
}

/// Without a network it used to say "Building fidus" and then fail with an error about Git.
#[test]
fn without_a_network_it_says_so() {
    let machine = Machine::new();
    let (ok, said) = machine.install(&[]);
    assert!(!ok && !machine.installed(), "{said}");
    assert!(said.contains("Could not resolve host"), "{said}");
    assert!(said.contains("could not download https://"), "{said}");
    assert!(!said.contains("Building"), "{said}");
}

#[test]
fn a_changed_download_is_not_installed() {
    let machine = Machine::new();
    machine.publish();
    let name = format!(
        "cargo-fidus-v{}-{}.tar.gz",
        env!("CARGO_PKG_VERSION"),
        target()
    );
    fs::write(machine.path("release").join(&name), "something else").unwrap();
    let (ok, said) = machine.install(&[]);
    assert!(!ok && !machine.installed(), "{said}");
    assert!(
        said.contains(&format!("{name} does not have the expected checksum")),
        "{said}"
    );
    assert!(said.contains("nothing was installed from it"), "{said}");
}
