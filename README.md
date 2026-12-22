<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="logo/fidus-dark.svg">
    <img src="logo/fidus-light.svg" alt="fidus" width="320">
  </picture>
</h1>

You write what a function must do. An AI writes the code and the proof that it does it. If it is not proved, it does not get in.

*Fidus* is Latin for "trustworthy". The proof is checked by [Verus](https://github.com/verus-lang/verus), an existing verifier for Rust. fidus adds what it takes to use it with an AI: the AI cannot cheat, it gets its errors back so it can fix them, and nothing unproved reaches your branch.

> Why wait for a billion-dollar company to reinvent the wheel when we can change its style?

That is why there is no new language and no new compiler here. It is plain Rust with a tool on top.

## An example

You write the contract and leave a hole:

```rust
//@piece search
/// Where `x` is, or `None` only if it really is not there.
pub fn search(v: &[u64], x: u64) -> (r: Option<usize>)
    requires
        sorted(v@),
    ensures
        r is Some ==> r->0 < v@.len() && v@[r->0 as int] == x,
        r is None ==> !v@.contains(x),
{
    //@body
}
```

The AI fills the hole. If it gets it wrong and never looks at the last position, nobody has to think of that test. fidus answers with the line that fails and the condition that does not hold:

```json
"message": "invariant not satisfied before loop",
"at": "body:8",
"code": "forall|i: int| hi <= i < v@.len() ==> v@[i] > x,"
```

The code that did pass is in [`examples/`](examples), ready to use like any Rust module. There is also a reader for LEB128 integers, the format used by Protocol Buffers and WebAssembly. It rejects truncated data, numbers that do not fit and numbers written in more than one way, and all three are proved for every possible input.

## Install

fidus runs on Linux and macOS, on x86_64 and ARM. It needs one exact version of Verus and one of Rust, and the first three ways below bring both.

**Script.** You need [rustup](https://rustup.rs), `curl` and `unzip`.

```sh
curl -sSfL https://raw.githubusercontent.com/DarkyAmagai/fidus/main/install.sh | sh
```

It installs into `~/.local/share/fidus` and adds `cargo fidus`. To remove everything except the Rust toolchain, which other projects may be using, run [the script](install.sh) with `--uninstall`:

```sh
curl -sSfL https://raw.githubusercontent.com/DarkyAmagai/fidus/main/install.sh | sh -s -- --uninstall
```

**Nix.** Not available on Intel Macs.

```sh
nix run github:DarkyAmagai/fidus -- --help       # try it
nix profile install github:DarkyAmagai/fidus     # keep it
```

For NixOS or home-manager, use the package `default` or the overlay `overlays.default`, which adds `pkgs.cargo-fidus`.

**Docker.**

```sh
docker build -t fidus https://github.com/DarkyAmagai/fidus.git
docker run --rm -u "$(id -u):$(id -g)" -v "$PWD:/work" fidus gate
```

**Cargo.** Download Verus 0.2026.12.20.7c69201 from [its releases](https://github.com/verus-lang/verus/releases), put it in your `PATH` and run:

```sh
rustup toolchain install 1.100.1
cargo +1.100.1 install --git https://github.com/DarkyAmagai/fidus cargo-fidus
```

**In GitHub Actions**, this step proves everything again on each run. Replace `main` with a commit to pin it:

```yaml
- uses: DarkyAmagai/fidus@main
```

## Use it

`fidus.toml` says which contracts exist and where the result goes:

```toml
verus = "0.2026.12.20.7c69201"

[[contract]]
path = "contracts/sorting.rs"
output = "src/sorting.rs"
variants = { sort = "merge" }
```

| Command | What it does |
|---|---|
| `cargo fidus examine` | Looks for impossible or lazy contracts, and plants bugs to see whether they get caught. |
| `cargo fidus seal sorting` | You approve the contract. If it changes later, nothing passes until you seal it again. |
| `cargo fidus loop sort.merge --ai "COMMAND"` | Asks the AI for the code and sends its errors back until it passes or gives up. |
| `cargo fidus check` | Checks only what changed. For while you work. |
| `cargo fidus generate` | Proves everything and writes the files that get compiled. |
| `cargo fidus gate` | The gate for CI: proves everything from scratch and fails if someone touched the result. |

`COMMAND` is any program that reads the prompt from standard input and answers on standard output. If your agent works inside the repository, give it [the skill](skills/fidus/SKILL.md).

A function can have several versions for the same contract. In the examples `sort` has two: `insertion` is six times faster with 100 numbers, and `merge` is 43 times faster with 50,000. Both are proved, and switching from one to the other means changing one word.

## What it guarantees and what it does not

If `gate` exits with 0, then for any input that satisfies the `requires`, every function meets its contract, always terminates, never reads outside an array, never overflows a number and touches nothing outside.

What it does **not** guarantee:

- That the contract says what you wanted. You review that; `examine` helps.
- That the executable is correct. You trust rustc, LLVM, Verus and Z3.
- Anything about speed, or that memory and stack are enough. Asking for too much memory can still crash the program.
- Anything about files, network, threads or async code. fidus is for the logic that decides, not for the code that connects.

It also has a cost. The proof is usually much longer than the code: the LEB128 reader takes 129 lines, and an unproved one fits in 8. Use it where a mistake is expensive.

fidus stops every cheat in [the tests](crates/cargo-fidus/tests/with_verus.rs). Verus alone accepts many of them, because stopping them is not its job. How many, which ones and the known gaps are in [the threat model](docs/THREAT-MODEL.md), and the numbers about the examples in [the measurements](measurements/README.md).

## What comes from Rattle

[Rattle](https://github.com/anthropics/rattle) is a language from Anthropic, similar to Rust, where programs are proved all the way down to the executable. fidus takes several of its ideas to Rust. It uses none of its code, and Anthropic neither takes part in this project nor endorses it.

| Idea | In fidus |
|---|---|
| The contract next to the function | Yes, with Verus syntax |
| Always terminate and never panic | Yes, and it is required, except for running out of memory |
| Several implementations for one contract | Yes, with variants |
| Plant bugs to test the contract | Yes, automatically with `examine` |
| Recheck only what changed | Yes, per function |
| A skill for agents and a threat model | Yes |
| Prove down to the executable | No. It stops at the source code |
| Compile faster than Rust | No. rustc compiles it |
| Contracts on files, threads, `unsafe`, SIMD or assembly | No |

## Development

```sh
nix develop      # or Verus in your PATH
cargo test       # about a minute
```

fidus was written with the help of AI: Claude made the tool, the example contracts, their seals and their proofs, directed by Oscar Davis. The code in the examples went through the same gate it proposes.

Up to version 0.1.0, the commands, `fidus.toml` and the contract markers were in Spanish. [The changelog](CHANGELOG.md) lists every new name.

## License

[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), whichever you prefer. That is the custom in Rust: MIT is short and compatible with almost everything, and Apache 2.0 adds an explicit patent grant.
