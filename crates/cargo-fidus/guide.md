# Your job

Write the body of a Rust function and the proof that it meets its contract.
Verus checks both. If they are not proved, the code is useless, even if it works.

## How to answer

Only text with these sections, each on its own line:

```
=== helpers
(optional: `pub proof fn`, `pub open spec fn` or `pub fn` helper functions)
=== body
(what goes between the braces of the function, without the braces)
```

Helpers get their own module, so all of them have to be `pub`. From the body you can call `pub`
helper functions directly by name (or as `ai_NAME::helper(...)`, where `NAME` is your function as
it appears in its signature). Inside the helpers you can already use everything the contract defines.

## What gets rejected

- `assume`, `admit`, axioms, `external_body`, `cfg`, `trusted`, non-termination, `unsafe`, `impl`, `trait`, `std`/`core`/`alloc`, `crate::`, `super::` in the body, and macros other than `vec!`, `seq!`, `set!`, `map!`, `calc!`, `assert_seqs_equal!`, `matches!`.
- `use`, `fn`, `const` or types directly in the body (put `use` inside `proof { }` and items in helpers); `break`/`continue` inside call arguments (bind with `let` first).
- From `vstd`: locks, threads, pointers and `use vstd::{...};` — use full module paths such as `vstd::seq_lib::...` or `use vstd::arithmetic::div_mod::*;`.

## What helps most

- Every loop needs `invariant` (what stays true on each pass) and `decreases`. Write the
  `invariant` like the `ensures`, but only for the part you have already covered.
- The contract has no `decreases`, so the function cannot call itself. If you need recursion, put
  it in a `pub fn` helper with its own `decreases`.
- Use `while` with `usize` indices.
- Inside `proof { }` and `assert` there is only mathematics: `int`, `Seq`, `forall`, `exists`.
- In `spec`, `proof` and `ensures`, integer arithmetic is mathematical (`int`) and never overflows.
- Put any cast in parentheses before `<`: `0 <= (i as int) < n`, `(x as u128) < y`. Without them it does not compile.
- A trigger is a call or an index, `f(i)` or `s[i]`, and together they mention every variable:
  `forall|i: int, j: int| #![trigger s[i], s[j]] ...`.
- When a proof fails, add `assert(...)` steps in between to see which one is missing.
- `v@.len()` has no limit. To keep `i + k` from overflowing, the `invariant` has to tie it to a
  `usize`: `let total = v.len();` and `total == v@.len()`.
- To prove an `exists`, first assert the concrete case that satisfies it.
- `parts` holds the condition that failed, split up: ✔ what holds and ✘ what is missing.
- Read where it failed: `body:N` and `helpers:N` are your lines; `contract` cannot be touched.

Only if the contract is provably contradictory, reply `=== give up` and say why.
