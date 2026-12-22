#!/bin/sh
# Installs fidus together with the exact Verus and Rust it needs.
#
#   sh install.sh                    download the binary, or build it if this version has none
#   sh install.sh --source           always build it from GitHub
#   sh install.sh --source FOLDER    build it from a local copy
#   sh install.sh --uninstall        remove what this script installed
#
# Everything goes in FIDUS_HOME (~/.local/share/fidus), plus one small launcher in Cargo's bin
# folder. The Rust toolchain is added through rustup, which has to be installed already.
set -eu

VERSION=0.2.0
VERUS=0.2026.12.20.7c69201
RUST=1.100.1
REPO=https://github.com/DarkyAmagai/fidus

HOME_DIR=${FIDUS_HOME:-$HOME/.local/share/fidus}
BIN_DIR=${CARGO_HOME:-$HOME/.cargo}/bin
LAUNCHER=$BIN_DIR/cargo-fidus
MARK="# fidus launcher, written by install.sh"

fail() { echo "fidus: $*" >&2; exit 1; }
need() { command -v "$1" >/dev/null 2>&1 || fail "this needs \`$1\`. $2"; }
get() { curl --proto '=https' --tlsv1.2 -sSL "$@"; }
fetch() { get -f -o "$2" "$1" || fail "could not download $1"; }

check_sum() { # FILE SHA256
    if command -v sha256sum >/dev/null 2>&1; then sum=$(sha256sum "$1"); else sum=$(shasum -a 256 "$1"); fi
    [ "${sum%% *}" = "$2" ] ||
        fail "$(basename "$1") does not have the expected checksum, so nothing was installed from it. Try again: the download may have been cut short"
}

platform() {
    case "$(uname -s)-$(uname -m)" in
        Linux-x86_64) verus=x86-linux target=x86_64-unknown-linux-musl
            verus_sum=eadaef1792343e7bb8c220d63411d228d898085f5a66bca79e15754cf443b365 ;;
        Linux-aarch64 | Linux-arm64) verus=arm64-linux target=aarch64-unknown-linux-musl
            verus_sum=56a7e8e065e86b8fb0532f5543c7290061f8c86b0788d15df8b6a8b1f22bb8aa ;;
        Darwin-arm64) verus=arm64-macos target=aarch64-apple-darwin
            verus_sum=2b4d17369c8e8e19d20455cda8ac057685c0f0735483ea964f99f4c7ba56627c ;;
        Darwin-x86_64) verus=x86-macos target=x86_64-apple-darwin
            verus_sum=0b9bceedafd35b5965216d9f4fa5e488e4e2fa2c9048e2c5293add2d9e68843a ;;
        *) fail "there is no Verus for $(uname -s) on $(uname -m)" ;;
    esac
}

ours() { [ -f "$LAUNCHER" ] && grep -qF "$MARK" "$LAUNCHER"; }

uninstall() {
    ours || fail "there is no fidus installed by this script in $BIN_DIR"
    grep -qF "'$HOME_DIR/bin/cargo-fidus'" "$LAUNCHER" || fail "fidus was installed in another folder; set FIDUS_HOME to it"
    rm -f "$LAUNCHER" "$HOME_DIR/bin/cargo-fidus"
    remove_verus
    rmdir "$HOME_DIR/bin" "$HOME_DIR" 2>/dev/null || true
    echo "fidus is gone. Rust $RUST is still there; to remove it: rustup toolchain uninstall $RUST"
}

# Never deletes a folder that this script did not make.
remove_verus() {
    [ ! -e "$HOME_DIR/verus" ] || [ -f "$HOME_DIR/verus/.fidus" ] || fail "$HOME_DIR/verus is not from this script"
    rm -rf "$HOME_DIR/verus"
}

install_verus() {
    if [ "$(cat "$HOME_DIR/verus/.fidus" 2>/dev/null)" = "$verus_sum" ]; then return; fi
    echo "Downloading Verus $VERUS"
    fetch "https://github.com/verus-lang/verus/releases/download/release%2F$VERUS/verus-$VERUS-$verus.zip" "$TMP/verus.zip"
    check_sum "$TMP/verus.zip" "$verus_sum"
    unzip -q "$TMP/verus.zip" -d "$TMP"
    echo "$verus_sum" > "$TMP/verus-$verus/.fidus"
    remove_verus
    mv "$TMP/verus-$verus" "$HOME_DIR/verus"
}

# Returns 1 if this version has no published binary.
install_binary() {
    name=cargo-fidus-v$VERSION-$target
    sums=$REPO/releases/download/v$VERSION/SHA256SUMS
    # Only a 404 means that. With no network, building it would fail too, and say less about why.
    status=$(get -o "$TMP/SHA256SUMS" -w '%{http_code}' "$sums") || fail "could not download $sums"
    case $status in
        200) ;;
        404) return 1 ;;
        *) fail "could not download $sums: GitHub answered $status" ;;
    esac
    echo "Downloading fidus $VERSION"
    fetch "$REPO/releases/download/v$VERSION/$name.tar.gz" "$TMP/$name.tar.gz"
    sum=$(grep -F "  $name.tar.gz" "$TMP/SHA256SUMS") || fail "SHA256SUMS does not list $name.tar.gz"
    check_sum "$TMP/$name.tar.gz" "${sum%% *}"
    tar -xzf "$TMP/$name.tar.gz" -C "$TMP"
    mkdir -p "$HOME_DIR/bin"
    mv "$TMP/$name/cargo-fidus" "$HOME_DIR/bin/cargo-fidus"
}

build_binary() { # [FOLDER]
    echo "Building fidus $VERSION"
    if [ -n "${1-}" ]; then
        set -- --path "$1/crates/cargo-fidus"
    else
        set -- --git "$REPO" cargo-fidus
    fi
    CARGO_TARGET_DIR=$TMP/target cargo "+$RUST" install --quiet --locked --force --no-track --root "$HOME_DIR" "$@"
}

main() {
    case "${1-}" in
        --uninstall) uninstall; return ;;
        "" | --source) ;;
        *) fail "unknown option $1; read the first lines of install.sh" ;;
    esac
    need curl "Install it with your package manager."
    need unzip "Install it with your package manager."
    need rustup "Get it at https://rustup.rs and run this again."
    platform
    if [ -e "$LAUNCHER" ] && ! ours; then
        fail "$LAUNCHER is already there and this script did not write it. Run \`cargo uninstall cargo-fidus\` first."
    fi

    mkdir -p "$HOME_DIR" "$BIN_DIR"
    TMP=$(mktemp -d "$HOME_DIR/.tmp-XXXXXX")
    trap 'rm -rf "$TMP"' EXIT
    rustup toolchain install "$RUST" --profile minimal --no-self-update
    install_verus
    if [ "${1-}" = --source ] || ! install_binary; then build_binary "${2-}"; fi
    cat > "$LAUNCHER" <<END
#!/bin/sh
$MARK
VERUS=\${VERUS:-'$HOME_DIR/verus/verus'} exec '$HOME_DIR/bin/cargo-fidus' "\$@"
END
    chmod +x "$LAUNCHER"
    [ "$("$LAUNCHER" --version)" = "cargo fidus $VERSION" ] || fail "what got installed is not fidus $VERSION"
    echo "Ready: fidus $VERSION. Try: cargo fidus --help"
}

main "$@"
