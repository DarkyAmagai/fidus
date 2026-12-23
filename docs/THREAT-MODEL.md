# Threat model

fidus starts from one idea: you can trust the code without reading it or its proof, even if whoever wrote it made a mistake or looked for a shortcut. In exchange you have to read the contract, and trust what is on this page.

## Who it protects against

An AI that delivers text and wants, by mistake or on purpose, to get something through that does not meet its contract. It does not protect against someone who can already write to your repository or your machine.

## What it means when `gate` exits with 0

If everything in the next section is correct, then for any input that satisfies the `requires`:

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
2. Its text is read as Rust tokens. It is rejected if it leaves something open, uses a forbidden word, puts something where it could change the contract, or brings an attribute, a macro or a vstd module that is not on the allowed list.
3. Verus runs with `--no-cheating` and with the root marked `untrusted`.
4. fidus checks that Verus saw every piece and the whole file, not only that it ended well.

There are 66 cheats in [the tests](../crates/cargo-fidus/tests/with_verus.rs). `verus --no-cheating` alone accepts 53 of them: 34 are variants of the five [closed holes](#holes-that-are-closed), and the other 19 are `cfg` to compile something other than what was proved, functions that never terminate, declaring itself `trusted`, closing the function early, locks that wait forever, threads, reading a file of the machine while compiling, internal Verus header calls, and three open bugs of Verus that prove `false`. Verus does not promise to stop most of those: its job is a different one.

## Holes that are closed

Each of these let a proposal that breaks its contract come out as `proved` and pass `gate`. Each has a test, with variants, that fails if the rule is removed. The rules reject more than they need to, because a simple rule leaves less room for doubt.

- **A label glued to a string hid code from the filter.** In `'r"\""` the filter read a raw string and rustc reads the label `'r` and a normal string. Now a `'` has to be a character or come before a plain name, names only have ASCII letters, and a `#` can only start an attribute.
- **The body could replace the names the contract uses.** The `ensures` ends up in the same block as the body, so a `use` or a `spec fn` there could change what it says, even by accident. Now there are no items directly in the body. `requires(false);` also added a clause to the contract, so the clauses cannot be called as functions or renamed, and the internal Verus header functions (`opens_invariant_mask`, `no_unwind_when`, `extra_dependency`, `atomic_spec`) are forbidden.
- **A ghost value of type `!` proves `false`** ([verus#3787](https://github.com/verus-lang/verus/issues/3787)). The filter now rejects forms that write the `!` type token (including behind references, pointers, lifetimes and mode modifiers). Because the root cause is in Verus itself, inducing `!` without writing the `!` token remains an open upstream gap, listed under [Known gaps](#known-gaps).
- **A `break` inside the arguments of a call loses a borrow** (rust#160598), and Verus trusts the borrow checker. Now `break` and `continue` cannot be inside parentheses or square brackets.
- **`crate::` and `super::` could point somewhere else when compiled.** Verus sees the file as `crate::contract`; your crate can have another `contract`. Now the only path that goes up is `super::name` in the helpers, which leads to the contract itself.

## Known gaps

- **An open Verus bug still allows inducing `!` without writing `!`.** In Verus `0.2026.12.20.7c69201`, [verus#3787](https://github.com/verus-lang/verus/issues/3787) lets a ghost value of the never type prove `false`. The syntactic check in `proposal.rs` blocks proposals that write the `!` token as a type, but cannot stop code that induces `!` indirectly without writing `!`. Closing the root cause requires the upstream Verus fix (PR [verus#3789](https://github.com/verus-lang/verus/pull/3789), open at the time of this release).
- **Whoever can write to the repository can change the contract and seal it again.** The seal reveals a change; it does not prevent it. Put `contracts/` in `CODEOWNERS` and require a person to approve it.
- **The cache can be forged.** It remembers in `target/fidus` what already passed. Only `check`, `seal` and `examine` use it. `generate` and `gate` never read it.
- **`--ai` runs the command you give it**, with your permissions. What the AI answers is never executed: only the filter and Verus read it.
- **The stack and the memory can run out.** A proved recursive function can overflow the stack, and `Vec::with_capacity(usize::MAX)` passes even though it panics when it runs. Verus does not count memory. A test keeps this on record.
- **There is nothing about time.** Not speed, and not taking equally long for every secret. Do not use this to compare passwords and assume it is safe.
- **A contract can say less than it seems to.** `examine` helps you see it, but finding nothing does not prove the contract is complete.
- **The filter and rustc read the text with different programs.** A difference between the two can open a gap, as it already did once. With the rules above, 13 million random texts that both could read gave no difference, but that is a test and not a proof.
- **The rest of your crate can change what the file means.** If another file of yours adds a method to a type of the contract, such as its own `clone`, the proved code calls that one, and Verus never saw it. Put the generated file in a crate of its own, or do not write `impl` for those types elsewhere.
- **Verus reads the file as the edition set in `fidus.toml` (2024 by default)**, not the one in your `Cargo.toml`. Set `edition = "2021"` if your crate uses Rust 2021, so Verus and rustc read it the same way.
- **`seal` cannot always tell whether a `requires` is possible.** If the prover gives up before deciding, it seals and says so. Then it is up to you to find one input that satisfies it.

Nobody outside the project has audited fidus. If you find a cheat that passes, report it privately through [GitHub Security Advisories](https://github.com/DarkyAmagai/fidus/security/advisories/new) instead of opening a public issue: once fixed, it becomes one more test.
