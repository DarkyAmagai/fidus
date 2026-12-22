---
name: fidus
description: Escribir contratos y conseguir código de Rust demostrado con fidus y Verus. Úsala en un repositorio con fidus.toml, o cuando pidan que el código de una IA quede demostrado y no solo probado.
license: MIT OR Apache-2.0
---

# Trabajar con fidus

Una persona aprueba qué debe cumplir una función. Tú escribes el código y la prueba. Verus revisa las dos cosas y fidus no deja pasar nada que no quede demostrado.

## Lo que nunca haces

- **Sellar.** `cargo fidus sellar` es la firma de la persona. Si cambiaste un contrato, enséñale el cambio y pídele que lo selle.
- **Aflojar para pasar.** No quites un `ensures`, no agregues un `requires` y no cambies de versión de Verus para que algo pase. Si crees que el contrato es imposible, di qué parte y por qué.
- **Editar el archivo generado.** Sale de `cargo fidus generar`. Lo que se cambia es la propuesta, en `CONTRATO.aceptadas/`.

## Escribir el código de una pieza

1. `cargo fidus pedido PIEZA` te da la guía, el contrato y el formato de la respuesta. Léelo completo.
2. Escribe la propuesta en un archivo y corre `cargo fidus verificar PIEZA archivo.txt`. Responde en JSON en uno o dos segundos, así que verifica después de cada cambio.
3. Lee los errores en este orden: `trampa` es una palabra que no se permite; `"compila": false` es un error de Rust; lo demás es una prueba que falta. En `partes`, ✘ marca justo lo que no se pudo demostrar.
4. Si falla la prueba, pregúntate primero si lo que pide es cierto. Muchas veces el código está mal y Verus tiene razón. Si es cierto, casi siempre falta algo en un `invariant`.
5. Cuando pase, repite con `--aceptar`. Después corre `cargo fidus generar`.

Para otra versión de la misma función, más rápida por ejemplo, usa `PIEZA.nombre`. Cumple el mismo contrato, y en `elige`, dentro de `fidus.toml`, la persona decide cuál se compila. Empieza por la versión más simple: sus lemas te sirven para la rápida.

## Proponer un contrato

1. Escribe qué debe cumplir el resultado, sin decir cómo. Cubre cada caso: qué significa `Some`, qué significa `None` y qué pasa con los datos malos.
2. Pregúntate qué podría devolver un programa flojo y aun así cumplir. `cargo fidus examinar PIEZA` lo intenta por ti.
3. Consigue una propuesta que pase y vuelve a correr `examinar`: mete errores a propósito en el código. Revisa cada uno que pase. O no es un error de verdad, o al contrato le falta algo.
4. Entrégale a la persona el contrato con una frase por cada `ensures`, y dile qué deja sin decidir: orden, velocidad, memoria.

`(r->0).1` lleva paréntesis: `r->0.1` se lee como el número 0.1 y no compila.

## Antes de terminar

`cargo fidus comprobar` tiene que salir con 0. Es lo mismo que corre en CI: demuestra todo desde cero, sin caché. `revisar` es para mientras trabajas y no cuenta como veredicto.
