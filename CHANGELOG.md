# Changelog

## Unreleased

**`seal` and `examine`**

- `seal` refuses a contract that Verus did not finish reading before `--timeout`. It used to approve it, even with a mistake in it.
- `examine` says when Verus could not decide about a filler answer, instead of saying that none meets the contract. A planted bug that ran into the `rlimit` counts as not counted, not as rejected.
- `examine` plants more bugs: in products, bit operations, ranges and numbers such as `5u8` or `0x7f`, whole conditions the other way around, and early exits removed. It no longer changes the number inside an attribute, or skips what follows a `let` without a value. The counts are not comparable with those of 0.2.0.
- `examine` says when it tried only some of the possible bugs.

**`verify` and `loop`**

- The error for an exceeded `rlimit` says what to do about it.
- `parts` no longer appears under an error it does not explain. If it could belong to several, it comes as an error of its own.
- `loop` stops after three failures in a row that differ only in the line number, and when the AI goes back to any earlier proposal, not only the last one.
- From the third attempt on, the AI also sees up to three attempts before the last one, each with its errors.
- `--ai-timeout` holds even if the command leaves a process running in the background that keeps its output open.

## 0.2.0, December 22, 2026

Everything is in English now, and there are more ways to install it. A project made with 0.1.0 needs these new names, and its contracts sealed again.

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

**New ways to install**: `install.sh`, Docker, a GitHub Action, and an overlay for Nix. ARM Linux and macOS are supported.

## 0.1.0, December 22, 2026

First version, in Spanish.
