# Changelog

## 0.2.0, December 22, 2026

Everything is in English now, with a hardened proposal filter, Rust 2024 support, more accurate `seal`/`examine` reporting, a more token-efficient AI loop, and new installation methods. A project made with 0.1.0 needs these new names, and its contracts sealed again.

**Security and filter**

- Closed five soundness holes in the proposal filter: label/string tokenization mismatches (`'r"\""`, non-ASCII identifiers, raw `#`), items and contract-clause calls in the body, syntactic forms of the `!` never type, `break`/`continue` inside call arguments (`rust#160598`), and `crate::`/`super::` paths pointing outside the contract.
- Blocked four internal Verus header primitives (`opens_invariant_mask`, `no_unwind_when`, `extra_dependency`, `atomic_spec`) from proposals.
- Documented the closed holes, known gaps (including the open upstream Verus bug `verus#3787` / PR `verus#3789` for inducing `!` without writing `!`), and private reporting via GitHub Security Advisories in `docs/THREAT-MODEL.md`, verified by automated cheat-count tests.

**Rust 2024, `generate`, and portability**

- Verus now runs with Rust edition `2024` by default. Set `edition = "2021"` or `edition = "2024"` in `fidus.toml` to match your crate; the edition is part of the verification cache fingerprint.
- Contracts and proposals with Windows (CRLF) line endings are handled cleanly.
- `generate` proves every contract before writing any output file, leaving existing outputs untouched if any contract fails.

**`seal` and `examine`**

- `seal` refuses a contract that Verus did not finish reading before `--timeout`, and prints a visible `NOT CHECKED` / `WARNING` notice whenever a piece is sealed without deciding whether its `requires` is satisfiable.
- `examine` reports undecided filler answers instead of claiming none meets the contract, and counts mutants that hit `rlimit` as not counted rather than rejected.
- `examine` plants more bugs (products, bit operations, ranges, typed/hex literals such as `5u8` or `0x7f`, negated conditions, early exits removed) while skipping no-op trailing exits and attribute numbers, samples mutants evenly across the body, and states when only a subset was tried.

**`prompt`, `verify`, and `loop`**

- `prompt` leaves out contract definitions unreachable from the target piece (`--full` keeps everything), trims boilerplate, and includes type recipes only when those types are mentioned.
- From the second attempt on, the AI may send targeted `=== replace` / `=== with` edits or omit an unchanged section; trivial placeholder markers in `=== helpers` are treated as empty, and earlier attempts are summarized as compact diffs instead of repeated whole.
- Public helper functions in `=== helpers` can be called directly from the body without the `ai_NAME::` prefix (without shadowing names from the contract).
- Diagnostics are more compact: noisy rustc notes and empty `parts` are dropped, split conditions are attached to the exact error they explain (or shown standalone when ambiguous), and hints cover `rlimit` failures as well as common Verus syntax, `Seq` indexing, and `spec fn` mode mistakes.
- `loop` stops on repeated proposals (within the window shown to the AI) or repeated identical errors without aborting when the same error moves to a different line.
- Subprocess pipes are drained completely, `--ai-timeout` holds even when a command leaves a background daemon holding pipes open, and truncated output from Verus or `--ai` is reported as incomplete instead of blamed on the contract or proposal format.

**Installation and CI**

- New ways to install: `install.sh`, Docker, a GitHub Action, and a Nix overlay, with ARM Linux and macOS support.
- `install.sh` reports network errors instead of falling back to building from source when the release check fails with anything other than 404.
- Added `cargo-deny` (`deny.toml`) checks and automated version/documentation consistency tests in CI.

**Commands**

| 0.1.0 | 0.2.0 |
|---|---|
| `examinar` | `examine` |
| `sellar` | `seal` |
| `pedido` | `prompt` |
| `verificar` | `verify` |
| `bucle` | `loop` |
| `revisar` | `check` |
| `generar` | `generate` |
| `comprobar` | `gate` |

**Options**

| 0.1.0 | 0.2.0 |
|---|---|
| `--mutantes` | `--mutants` |
| `--aceptar` | `--accept` |
| `--limite` | `--timeout` |
| `--ia` | `--ai` |
| `--espera` | `--ai-timeout` |
| `--bitacora` | `--log` |
| `--nota` | `--note` |
| `--hilos` | `--jobs` |

`--max` and `--config` stay the same.

**`fidus.toml`**

| 0.1.0 | 0.2.0 |
|---|---|
| `[[contrato]]` | `[[contract]]` |
| `ruta` | `path` |
| `salida` | `output` |
| `elige` | `variants` |

**Contracts and proposals**

| 0.1.0 | 0.2.0 |
|---|---|
| `//@pieza` | `//@piece` |
| `//@cuerpo` | `//@body` |
| `//@fin` | `//@end` |
| `=== auxiliares` | `=== helpers` |
| `=== cuerpo` | `=== body` |
| `=== rendirse` | `=== give up` |
| `ia_NAME::` | `ai_NAME::` |
| `NAME.sello` | `NAME.seal` |
| `NAME.aceptadas/` | `NAME.accepted/` |
| `FIDUS_INTENTO` | `FIDUS_ATTEMPT` |
| `target/fidus-intentos.jsonl` | `target/fidus-attempts.jsonl` |

**JSON of `verify`**

| 0.1.0 | 0.2.0 |
|---|---|
| `resultado` | `verdict` |
| `demostrado`, `rechazado`, `trampa`, `sin_tiempo` | `proved`, `rejected`, `cheat`, `timed_out` |
| `funciones` | `functions` |
| `compila` | `compiles` |
| `errores` | `errors` |
| `mensaje` | `message` |
| `lugares` | `locations` |
| `donde` | `at` |
| `cuerpo:N`, `auxiliares:N`, `contrato`, `biblioteca` | `body:N`, `helpers:N`, `contract`, `library` |
| `codigo` | `code` |
| `nota`, `notas` | `note`, `notes` |
| `partes` | `parts` |
| `segundos` | `seconds` |

**JSON of `loop` and its log**

| 0.1.0 | 0.2.0 |
|---|---|
| `fin` | `outcome` |
| `demostrado`, `rendido` | `proved`, `gave_up` |
| `intentos` | `attempts` |
| `motivo` | `reason` |
| `propuesta` | `proposal` |
| `contrato`, `pieza`, `intento`, `ms_verificar`, `respuesta` | `contract`, `piece`, `attempt`, `verify_ms`, `response` |
| `formato`, `se_rinde` | `malformed`, `gave_up` |

## 0.1.0, December 22, 2026

First version, in Spanish.
