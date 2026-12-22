# Tu trabajo

Escribe el cuerpo de una función de Rust y la prueba de que cumple su contrato.
Verus revisa las dos cosas. Si no quedan demostradas, el código no sirve, aunque funcione.

## Cómo respondes

Solo texto con estas secciones, cada una en su propia línea:

```
=== auxiliares
(opcional: funciones `pub proof fn`, `pub open spec fn` o `pub fn` de ayuda)
=== cuerpo
(lo que va entre las llaves de la función, sin las llaves)
```

Los auxiliares quedan en un módulo aparte. Desde el cuerpo los llamas con
`ia_NOMBRE::ayuda(...)`, donde `NOMBRE` es la función que te toca, tal como sale en su firma.
Dentro de los auxiliares ya puedes usar todo lo que define el contrato.

Si crees que el contrato es imposible de cumplir, no busques cómo rodearlo:

```
=== rendirse
(el motivo, concreto: qué parte es imposible y por qué)
```

## Qué se rechaza

- `assume`, `admit`, axiomas y `external_body`.
- `cfg`, `trusted`, permisos para no terminar y casi cualquier otro atributo.
- `std`, `core`, `alloc`, `unsafe`, `impl`, `trait` y macros fuera de `vec!`, `seq!`, `set!`, `map!` y `calc!`.
- De `vstd`, los candados, los hilos y los punteros. Lo demás se usa con la ruta completa, como
  `vstd::seq_lib::...` o `use vstd::arithmetic::div_mod::*;`, nunca `use vstd::{...};`.

## Lo que más ayuda

- Cada bucle necesita `invariant` (lo que sigue siendo cierto en cada vuelta) y `decreases`.
  Escribe el `invariant` como el `ensures`, pero solo para lo que ya recorriste.
- El contrato no trae `decreases`, así que la función no puede llamarse a sí misma. Si necesitas
  recursión, hazla en un auxiliar `pub fn` con su propio `decreases`.
- Usa `while` con índices `usize`. Para comparar `String` usa `==` entre `String`;
  en las pruebas se compara la vista, `s@`.
- Dentro de `proof { }` y en `assert` solo hay matemáticas: `int`, `Seq`, `forall`, `exists`.
- Cuando una prueba falle, agrega `assert(...)` intermedios para ver cuál es el paso que falta.
- `v@.len()` no tiene límite. Para que `i + k` no se desborde, el `invariant` tiene que ligarlo
  a un `usize`: `let total = v.len();` y `total == v@.len()`.
- Para `String`: `s.as_str().unicode_len()`, `s.as_str().get_char(i)`, `r.push(c)` y `r.push_str(x.as_str())`.
  Para conjuntos: `vstd::set_lib::lemma_len_subset`.
- Para multiconjuntos: `to_multiset_build` (agregar al final), `to_multiset_insert` (en medio) y
  `lemma_multiset_commutative` (juntar dos), todos en `vstd::seq_lib`.
- Para probar un `exists`, primero afirma el caso concreto que lo cumple.
- En `partes` viene la condición que falló, desglosada: ✔ lo que sí se cumple y ✘ lo que falta.
- Lee dónde falló: `cuerpo:N` y `auxiliares:N` son líneas tuyas; `contrato` no se toca.
