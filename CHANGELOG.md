# Changelog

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

**New ways to install**: `install.sh`, prebuilt binaries and `cargo binstall`, Docker, a GitHub Action, and an overlay for Nix. ARM Linux and macOS are supported.

## 0.1.0, December 22, 2026

First version, in Spanish.
