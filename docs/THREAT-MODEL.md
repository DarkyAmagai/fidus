# Threat model

fidus starts from one idea: you can trust the code without reading it or its proof, even if whoever wrote it made a mistake or looked for a shortcut. In exchange you have to read the contract, and trust what is on this page.

## Who it protects against

An AI that delivers text and wants, by mistake or on purpose, to get something through that does not meet its contract. It does not protect against someone who can already write to your repository or your machine.

## What it means when `gate` exits with 0

If everything in the next section is correct, and leaving out the [open holes](#open-holes), then for any input that satisfies the `requires`:

- The function satisfies every `ensures`.
- It always terminates.
- It does not panic from an index out of bounds, an overflow or a division by zero. Memory is the exception, listed under the known gaps.
- It touches nothing outside: no files, no network, no threads, no global state.
- The file that gets compiled is, byte for byte, the one that was proved.

## What you trust

- **Verus, Z3 and vstd**, at the exact version pinned in `fidus.toml`. Verus has known bugs, like every verifier, and vstd describes by hand what `Vec` and `String` do.
- **rustc and LLVM.** The proof is about the source code. Nothing proves that the executable does the same.
- **fidus**: the filter, how the file is put together and how the answer from Verus is read.
- **The contract.** Verus proves what it says, not what you meant.
- **That you compile with the same version of vstd.** fidus does not check your `Cargo.toml`.
- **Where you install from.** `install.sh` checks Verus against a checksum written in the script. When there is a published binary of fidus, its checksum comes from the same release, so it catches a broken download, not a stolen account. If that matters to you, build it with `--source`; Docker, Nix and the GitHub Action always do.

## How cheats are stopped

1. The AI only delivers what goes in the hole. It cannot touch a signature, a `requires` or an `ensures`.
2. Its text is read as Rust tokens. It is rejected if it leaves something open, uses a forbidden word, or brings an attribute, a macro or a vstd module that is not on the allowed list.
3. Verus runs with `--no-cheating` and with the root marked `untrusted`.
4. fidus checks that Verus saw every piece and the whole file, not only that it ended well.

There are 28 cheats in [the tests](../crates/cargo-fidus/tests/with_verus.rs). `verus --no-cheating` alone accepts 16 of them: `cfg` to compile something other than what was proved, functions that never terminate, declaring itself `trusted`, closing the function early, locks that wait forever, threads, reading a file of the machine while compiling, and three open bugs of Verus that prove `false`. Verus does not promise to stop most of those: its job is a different one.

## Open holes

Each of these lets a proposal that breaks its contract come out as `proved` and pass `gate`. They are written as ignored tests in the same file; `cargo test -- --ignored` shows them.

- **A label glued to a string hides code from the filter.** In `'r"\""` the filter reads a raw string and rustc reads the label `'r` and a normal string. What comes after can be `cfg`, `std::process::exit` or `unsafe`, so this one also breaks the promise of touching nothing outside.
- **The body can replace the names the contract uses.** The `ensures` ends up in the same block as the body, so a `use` or a `spec fn` in the body can change what it says. It can happen by accident, with `use vstd::math::*` and a contract that has its own `max`.
- **A ghost value of type `!` proves `false`** (verus#3787). With `false` anything passes, also code that panics or never ends.
- **A `break` inside the arguments of a call loses a borrow** (rust#160598), and Verus trusts the borrow checker.
- **`crate::` and `super::` can point somewhere else when compiled.** Verus sees the file as `crate::contract`; your crate can have another `contract`.

## Known gaps

- **Whoever can write to the repository can change the contract and seal it again.** The seal reveals a change; it does not prevent it. Put `contracts/` in `CODEOWNERS` and require a person to approve it.
- **The cache can be forged.** It remembers in `target/fidus` what already passed. Only `check`, `seal` and `examine` use it. `generate` and `gate` never read it.
- **`--ai` runs the command you give it**, with your permissions. What the AI answers is never executed: only the filter and Verus read it.
- **The stack and the memory can run out.** A proved recursive function can overflow the stack, and `Vec::with_capacity(usize::MAX)` passes even though it panics when it runs. Verus does not count memory. A test keeps this on record.
- **There is nothing about time.** Not speed, and not taking equally long for every secret. Do not use this to compare passwords and assume it is safe.
- **A contract can say less than it seems to.** `examine` helps you see it, but finding nothing does not prove the contract is complete.
- **The filter and rustc read the text with different programs.** A difference between the two can open a gap. One is known, the first of the open holes.

Nobody outside the project has audited fidus. If you find a cheat that passes, open an issue with the proposal: it becomes one more test.
