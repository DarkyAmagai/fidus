---
name: fidus
description: Write contracts and get proved Rust code with fidus and Verus. Use it in a repository with a fidus.toml, or when someone asks for AI-written code to be proved and not only tested.
license: MIT OR Apache-2.0
---

# Working with fidus

A person approves what a function must do. You write the code and the proof. Verus checks both, and fidus lets nothing through that is not proved.

## What you never do

- **Seal.** `cargo fidus seal` is the person's signature. If you changed a contract, show them the change and ask them to seal it.
- **Weaken it to pass.** Do not remove an `ensures`, add a `requires` or change the version of Verus to get something through. If you think the contract is impossible, say which part and why.
- **Edit the generated file.** It comes from `cargo fidus generate`. What you change is the proposal, in `CONTRACT.accepted/`.

## Writing the code of a piece

1. `cargo fidus prompt PIECE` gives you the guide, the format of the answer and the part of the contract that your piece uses. Read all of it. With `--full` it shows the whole contract.
2. Write the proposal to a file and run `cargo fidus verify PIECE file.txt`. It answers in JSON within a second or two, so verify after every change.
3. Read the errors in this order: `cheat` is a word that is not allowed; `"compiles": false` is a Rust error; anything else is a missing proof. In `parts`, ✘ marks exactly what could not be proved.
4. If the proof fails, first ask yourself whether what it asks for is true. Often the code is wrong and Verus is right. If it is true, something is almost always missing from an `invariant`.
5. Once it passes, run it again with `--accept`. Then run `cargo fidus generate`.

For another version of the same function, a faster one for example, use `PIECE.name`. It meets the same contract, and the person decides which one is compiled with `variants` in `fidus.toml`. Start with the simplest version: its lemmas will help you with the fast one.

## Proposing a contract

1. Write what the result must satisfy, without saying how. Cover every case: what `Some` means, what `None` means and what happens with bad input.
2. Ask yourself what a lazy program could return and still comply. `cargo fidus examine PIECE` tries that for you.
3. Get a proposal that passes and run `examine` again: it plants bugs in the code on purpose. Review each one that gets through. Either it is not really a bug, or the contract is missing something.
4. Hand the person the contract with one sentence per `ensures`, and tell them what it leaves open: order, speed, memory.

`(r->0).1` needs its parentheses: `r->0.1` is read as the number 0.1 and does not compile.

## Before you finish

`cargo fidus gate` has to exit with 0. It is what runs in CI: it proves everything from scratch, without a cache. `check` is for while you work and does not count as a verdict.
