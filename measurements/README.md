# Measurements, December 22, 2026

These attempt counts and runtime numbers were taken with version 0.1.0, which was in Spanish; in 0.2.0 the examples were translated, sealed and proved again. The `examine` counts below were re-run on 0.2.0 after expanding the set of planted bugs.

## How many attempts

Claude wrote the code without an API: it answered by hand through [`by-hand.sh`](by-hand.sh). The "blind" column is a separate agent that never saw the solutions and could not run Verus on its own. It did read the source of vstd. Its answers, in Spanish, are in [the log from 0.1.0](https://github.com/DarkyAmagai/fidus/blob/f984f6e/medicion/intentos-ciego.jsonl).

| Function | Blind | Lines with their proof | The one in the repository |
|---|---|---|---|
| `encode` | 1 | 32 | from the session that built the tool, 18 |
| `decode` | 1, with a contract bug along the way | 222 | from the session that built the tool, 129 |
| `search` | 1 | 48 | from the session that built the tool, 21 |
| `sort.insertion` | 1 | 72 | blind |
| `sort.merge` | 1 | 179 | blind |

In `decode`, the contract had a syntax error (`r->0.1` instead of `(r->0).1`) that had been sealed without anyone noticing. The agent gave up and explained why. The contract was fixed, and its first answer passed unchanged. That is why `seal` now refuses a contract that does not compile.

The same trial showed that the filter mistook `implies !(...)` for a macro, and what the guide was missing. All of that was fixed afterwards, and `search` went from taking `&Vec<u64>` to `&[u64]`, so a new measurement would not be comparable with this one.

## How seriously to take this

- These are five small functions, and three of them are in every textbook. Getting them right the first time says little about larger code.
- The same model wrote the contract, the tool and the solutions.
- Attempts count answers, not effort: the agent spent about 214 thousand tokens and four minutes on the five.
- The cost is real. `decode` takes 129 lines; the unproved reader it is compared with in the tests takes 8.
- No real AI API was connected through `--ai`.

## Do the contracts ask for enough?

`cargo fidus examine` planted 95 bugs and Verus rejected 89. One was not counted, because it was not valid Rust or was not decided in time. The five that passed were reviewed by hand, and none is a bug:

- In `sort.merge`, taking from the other list first on a tie. With equal numbers you cannot tell.
- In `search`, splitting by thirds instead of halves. It still finds the number, only slower.
- In `search`, `<=` instead of `<` where equality was already ruled out.
- In `decode`, removing two early `return None;` statements whose fallthrough branches still return `None`.

## One contract, two speeds

Median time of `sort` on shuffled numbers, on a 2.1 GHz Xeon:

| Numbers | `insertion` | `merge` |
|---|---|---|
| 100 | 2.0 µs | 12.6 µs |
| 1,000 | 162 µs | 126 µs |
| 10,000 | 15.5 ms | 1.8 ms |
| 50,000 | 432 ms | 10.0 ms |

## How long fidus takes

On the examples, with 4 cores: `check` takes 2.8 s the first time and 0.2 s if nothing changed; `gate`, always from scratch, takes 3.6 s.
