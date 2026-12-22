<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="logo/fidus-oscuro.svg">
    <img src="logo/fidus-claro.svg" alt="fidus" width="320">
  </picture>
</h1>

Tú escribes qué debe cumplir una función. Una IA escribe el código y la prueba de que lo cumple. Si no queda demostrado, no entra.

*Fidus* es "confiable" en latín. La prueba la revisa [Verus](https://github.com/verus-lang/verus), un verificador para Rust que ya existía. fidus pone lo que falta para usarlo con una IA: que no pueda hacer trampa, que reciba sus errores para corregir y que nada sin demostrar llegue a tu rama.

> ¿Por qué esperar a que una empresa multimillonaria rehaga la rueda cuando podemos cambiar su estilo?

Por eso no hay un lenguaje nuevo ni un compilador nuevo. Es Rust de siempre, con una herramienta encima.

## Un ejemplo

Tú escribes el contrato y dejas un hueco:

```rust
//@pieza buscar
/// Dónde está `x`, o `None` solo si de verdad no está.
pub fn buscar(v: &[u64], x: u64) -> (r: Option<usize>)
    requires
        ordenado(v@),
    ensures
        r is Some ==> r->0 < v@.len() && v@[r->0 as int] == x,
        r is None ==> !v@.contains(x),
{
    //@cuerpo
}
```

La IA llena el hueco. Si se equivoca y nunca revisa la última posición, no hace falta que a alguien se le ocurra esa prueba. fidus le responde qué línea falla y qué es lo que no se cumple:

```json
"mensaje": "invariant not satisfied before loop",
"donde": "cuerpo:8",
"codigo": "forall|i: int| hasta <= i < v@.len() ==> v@[i] > x,"
```

El código que sí pasó está en [`ejemplos/`](ejemplos), listo para usarse como cualquier módulo de Rust. Ahí también hay un lector de enteros LEB128, el formato de Protocol Buffers y WebAssembly, que rechaza datos cortados, números que no caben y números escritos de más de una forma. Las tres cosas están demostradas para cualquier entrada.

## Instalar

Necesitas Linux en x86_64.

**Con Nix**, trae Verus y el Rust que pide:

```sh
nix run github:DarkyAmagai/fidus -- --help
```

**Sin Nix**, baja Verus 0.2026.12.20.7c69201 de [sus publicaciones](https://github.com/verus-lang/verus/releases), ponlo en el `PATH` y corre:

```sh
rustup toolchain install 1.100.1
cargo +1.100.1 install --git https://github.com/DarkyAmagai/fidus cargo-fidus
```

## Usarlo

En `fidus.toml` dices qué contratos hay y a dónde va el resultado:

```toml
verus = "0.2026.12.20.7c69201"

[[contrato]]
ruta = "contratos/orden.rs"
salida = "src/orden.rs"
elige = { ordenar = "mezcla" }
```

| Orden | Qué hace |
|---|---|
| `cargo fidus examinar` | Busca contratos imposibles o flojos, y mete errores a propósito para ver si los nota. |
| `cargo fidus sellar orden` | Apruebas el contrato. Si cambia después, nada pasa hasta que lo vuelvas a sellar. |
| `cargo fidus bucle ordenar.mezcla --ia "COMANDO"` | Le pide el código a la IA y le devuelve sus errores hasta que pase o se rinda. |
| `cargo fidus revisar` | Revisa solo lo que cambió. Es para mientras trabajas. |
| `cargo fidus generar` | Demuestra todo y escribe los archivos que se compilan. |
| `cargo fidus comprobar` | La compuerta para CI: demuestra todo desde cero y falla si alguien tocó el resultado. |

`COMANDO` es cualquier programa que lea el pedido por la entrada y responda por la salida. Si tu agente trabaja dentro del repositorio, dale [la skill](skills/fidus/SKILL.md).

Una función puede tener varias versiones contra el mismo contrato. En los ejemplos, `ordenar` tiene dos: `insercion` es seis veces más rápida con 100 números y `mezcla` es 43 veces más rápida con 50,000. Las dos están demostradas, y cambiar de una a otra es cambiar una palabra.

## Qué garantiza y qué no

Si `comprobar` sale con 0, para cualquier dato que cumpla el `requires`, cada función cumple su contrato, siempre termina, no se sale de un arreglo, no desborda un número y no toca nada de afuera.

Lo que **no** garantiza:

- Que el contrato diga lo que querías. Eso lo revisas tú; `examinar` ayuda.
- Que el ejecutable sea correcto. Se confía en rustc, LLVM, Verus y Z3.
- Nada sobre velocidad, ni que alcancen la memoria o la pila. Pedir demasiada memoria todavía puede tirar el programa.
- Nada sobre archivos, red, hilos o código async. fidus es para la lógica que decide, no para la que conecta.

También cuesta. La prueba suele ocupar mucho más que el código: el lector de LEB128 son 129 líneas, y uno sin demostrar cabe en 8. Úsalo donde un error sale caro.

Se probaron 24 formas de hacer trampa y ninguna pasó. Verus por sí solo acepta la mitad, porque detenerlas no es su trabajo. Los detalles y los huecos conocidos están en [el modelo de amenazas](docs/MODELO-DE-AMENAZAS.md), y los números, en [la medición](medicion/MEDICION.md).

## Qué viene de Rattle

[Rattle](https://github.com/anthropics/rattle) es un lenguaje de Anthropic, parecido a Rust, en el que los programas se demuestran hasta el ejecutable. fidus toma varias de sus ideas y las lleva a Rust. No usa su código, y Anthropic no participa en este proyecto ni lo respalda.

| Idea | En fidus |
|---|---|
| El contrato junto a la función | Sí, con la sintaxis de Verus |
| Terminar siempre y no entrar en pánico | Sí, y es obligatorio, salvo por falta de memoria |
| Varias implementaciones contra un mismo contrato | Sí, con variantes |
| Meter errores a propósito para probar el contrato | Sí, y automático con `examinar` |
| Revisar solo lo que cambió | Sí, por función |
| Skill para agentes y modelo de amenazas | Sí |
| Demostrar hasta el ejecutable | No. Llega hasta el código fuente |
| Compilar más rápido que Rust | No. Se compila con rustc |
| Contratos sobre archivos, hilos, `unsafe`, SIMD o ensamblador | No |

## Desarrollo

```sh
nix develop      # o Verus en el PATH
cargo test       # alrededor de un minuto
```

fidus se escribió con ayuda de IA: la herramienta, los contratos de ejemplo, sus sellos y sus pruebas los hizo Claude, dirigido por Oscar Davis. El código de los ejemplos pasó por la misma compuerta que propone.

## Licencia

[MIT](LICENSE-MIT) o [Apache 2.0](LICENSE-APACHE), la que prefieras. Es la costumbre en Rust: MIT es corta y compatible con casi todo, y Apache 2.0 agrega un permiso explícito sobre patentes.
