# Medición, 22 de diciembre de 2026

## Cuántos intentos

El código lo escribió Claude, sin API: respondía a mano por medio de [`turnos.sh`](turnos.sh). En la columna "a ciegas" es otro agente, que no vio las soluciones ni pudo correr Verus por su cuenta. Sí leyó el código fuente de vstd. Sus respuestas están en [`intentos-ciego.jsonl`](intentos-ciego.jsonl).

| Función | A ciegas | Líneas con su prueba | La que quedó en el repositorio |
|---|---|---|---|
| `codificar` | 1 | 32 | de la sesión que hizo la herramienta, 18 |
| `decodificar` | 1, con una falla del contrato en medio | 222 | de la sesión que hizo la herramienta, 129 |
| `buscar` | 1 | 48 | de la sesión que hizo la herramienta, 21 |
| `ordenar.insercion` | 1 | 72 | a ciegas |
| `ordenar.mezcla` | 1 | 179 | a ciegas |

En `decodificar`, el contrato tenía un error de sintaxis (`r->0.1` en vez de `(r->0).1`) que se había sellado sin que nadie lo notara. El agente se rindió y explicó por qué. Se corrigió el contrato y su primera respuesta pasó sin cambios. Por eso ahora `sellar` se niega si el contrato no compila.

Esa prueba también mostró que el filtro confundía `implies !(...)` con una macro, y qué le faltaba a la guía. Todo se corrigió después, y `buscar` pasó de recibir `&Vec<u64>` a `&[u64]`, así que una medición nueva no sería comparable con esta.

## Qué tan en serio tomar esto

- Son cinco funciones chicas, y tres de ellas están en cualquier libro. Que salgan a la primera no dice mucho de código más grande.
- El contrato, la herramienta y las soluciones los hizo el mismo modelo.
- Los intentos cuentan respuestas, no esfuerzo: el agente gastó unos 214 mil tokens y cuatro minutos en las cinco.
- El costo es real. `decodificar` ocupa 129 líneas; el lector sin demostrar con el que se compara en las pruebas ocupa 8.
- No se conectó ninguna API de IA de verdad con `--ia`.

## ¿Los contratos piden lo suficiente?

`cargo fidus examinar` metió 79 errores a propósito y Verus rechazó 75. Uno no se contó, porque no dejaba Rust válido o no se decidió a tiempo. Los tres que pasaron se revisaron a mano, y ninguno es un error:

- En `ordenar.mezcla`, tomar primero de la otra lista cuando hay empate. Con números iguales no se nota.
- En `buscar`, partir en tercios en lugar de mitades. También encuentra, solo que más lento.
- En `buscar`, `<=` en lugar de `<` donde ya se descartó que sean iguales.

## El mismo contrato, dos velocidades

Mediana de `ordenar` con números revueltos, en un Xeon de 2.1 GHz:

| Números | `insercion` | `mezcla` |
|---|---|---|
| 100 | 2.0 µs | 12.6 µs |
| 1,000 | 162 µs | 126 µs |
| 10,000 | 15.5 ms | 1.8 ms |
| 50,000 | 432 ms | 10.0 ms |

## Cuánto tarda fidus

Con los ejemplos, en 4 núcleos: `revisar` 2.8 s la primera vez y 0.2 s si nada cambió; `comprobar`, siempre desde cero, 3.6 s.
