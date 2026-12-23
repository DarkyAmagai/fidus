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

Helpers get their own module, so all of them have to be `pub`. From the body you call them with
`ai_NAME::helper(...)`, where `NAME` is your function as it appears in its signature. Inside the
helpers you can already use everything the contract defines.

If you believe the contract is impossible to meet, do not look for a way around it:

```
=== give up
(the reason, concrete: which part is impossible and why)
```

## What gets rejected

- `assume`, `admit`, axioms and `external_body`.
- `cfg`, `trusted`, permissions not to terminate and almost any other attribute.
- `std`, `core`, `alloc`, `unsafe`, `impl`, `trait` and macros other than `vec!`, `seq!`, `set!`, `map!` and `calc!`.
- From `vstd`: locks, threads and pointers. Everything else needs its full path, such as
  `vstd::seq_lib::...` or `use vstd::arithmetic::div_mod::*;`, never `use vstd::{...};`.
- `use`, `fn`, `const` or a type directly in the body: they could change what the contract says.
  Put the `use` inside `proof { }`, and the rest in the helpers.
- `crate::` and, in the body, `super::`. What the contract defines is used by its name alone.
- `break` or `continue` inside the arguments of a call: put the value in a `let` first.

## What helps most

- Every loop needs `invariant` (what stays true on each pass) and `decreases`. Write the
  `invariant` like the `ensures`, but only for the part you have already covered.
- The contract has no `decreases`, so the function cannot call itself. If you need recursion, put
  it in a `pub fn` helper with its own `decreases`.
- Use `while` with `usize` indices. Compare `String` values with `==` between two `String`s; in
  proofs, compare their view, `s@`.
- Inside `proof { }` and `assert` there is only mathematics: `int`, `Seq`, `forall`, `exists`.
- Put a cast in parentheses before `<`: `0 <= (i as int) < n`. Without them it does not compile.
- A trigger is a call or an index, `f(i)` or `s[i]`, and together they mention every variable:
  `forall|i: int, j: int| #![trigger s[i], s[j]] ...`.
- When a proof fails, add `assert(...)` steps in between to see which one is missing.
- `v@.len()` has no limit. To keep `i + k` from overflowing, the `invariant` has to tie it to a
  `usize`: `let total = v.len();` and `total == v@.len()`.
- For `String`: `s.as_str().unicode_len()`, `s.as_str().get_char(i)`, `r.push(c)` and `r.push_str(x.as_str())`.
  For sets: `vstd::set_lib::lemma_len_subset`.
- For multisets: `to_multiset_build` (add at the end), `to_multiset_insert` (in the middle) and
  `lemma_multiset_commutative` (join two), all in `vstd::seq_lib`.
- To prove an `exists`, first assert the concrete case that satisfies it.
- `parts` holds the condition that failed, split up: ✔ what holds and ✘ what is missing.
- Read where it failed: `body:N` and `helpers:N` are your lines; `contract` cannot be touched.
