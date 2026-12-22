# Modelo de amenazas

fidus parte de una idea: puedes confiar en el código sin leerlo ni leer su prueba, aunque quien lo escribió se haya equivocado o haya buscado un atajo. A cambio tienes que leer el contrato, y confiar en lo que está en esta página.

## Contra quién protege

Contra una IA que entrega texto y quiere, por error o a propósito, que pase algo que no cumple. No protege contra alguien que ya puede escribir en tu repositorio o en tu máquina.

## Qué garantiza que `comprobar` salga con 0

Si lo de la siguiente sección es correcto, para cualquier dato que cumpla el `requires`:

- La función cumple cada `ensures`.
- Siempre termina.
- No entra en pánico por índices fuera de lugar, desbordes ni divisiones entre cero. La excepción es la memoria, que está en los huecos conocidos.
- No toca nada de afuera: ni archivos, ni red, ni hilos, ni estado global.
- El archivo que se compila es, byte por byte, el que se demostró.

## En qué se confía

- **Verus, Z3 y vstd**, en la versión exacta que fija `fidus.toml`. Verus tiene errores conocidos, como todo verificador, y vstd describe a mano lo que hacen `Vec` y `String`.
- **rustc y LLVM.** La prueba habla del código fuente. Nada demuestra que el ejecutable haga lo mismo.
- **fidus**: el filtro, el armado del archivo y la lectura de lo que responde Verus.
- **El contrato.** Verus demuestra lo que dice, no lo que querías decir.
- **Que compiles con la misma versión de vstd.** fidus no revisa tu `Cargo.toml`.

## Cómo se evitan las trampas

1. La IA solo entrega lo que va en el hueco. No puede tocar una firma, un `requires` ni un `ensures`.
2. Su texto se lee como tokens de Rust. Se rechaza si no cierra lo que abre, si usa una palabra prohibida o si trae un atributo, una macro o un módulo de vstd fuera de la lista permitida.
3. Verus corre con `--no-cheating` y con la raíz marcada como `untrusted`.
4. fidus revisa que Verus haya visto cada pieza y el archivo completo, no solo que haya salido bien.

Hay 24 trampas en [las pruebas](../crates/cargo-fidus/tests/con_verus.rs). `verus --no-cheating` por sí solo acepta 12: `cfg` para que se compile algo distinto de lo que se demostró, funciones que nunca terminan, declararse `trusted`, cerrar la función antes de tiempo, candados que se quedan esperando para siempre e hilos. Verus no promete detener esas: su trabajo es otro.

## Huecos conocidos

- **Quien pueda escribir en el repositorio puede cambiar el contrato y volver a sellarlo.** El sello avisa de un cambio; no lo impide. Pon `contratos/` en `CODEOWNERS` y exige que una persona lo apruebe.
- **La caché se puede falsificar.** Guarda en `target/fidus` lo que ya pasó. Solo la usan `revisar`, `sellar` y `examinar`. `generar` y `comprobar` nunca la leen.
- **`--ia` corre el comando que le des**, con tus permisos. Lo que responde la IA no se ejecuta: solo lo leen el filtro y Verus.
- **La pila y la memoria se pueden acabar.** Una función recursiva demostrada puede desbordar la pila, y `Vec::with_capacity(usize::MAX)` pasa aunque al correr entre en pánico. Verus no cuenta la memoria. Hay una prueba que lo deja por escrito.
- **No hay nada sobre tiempo.** Ni velocidad, ni que tarde lo mismo con cualquier secreto. No uses esto para comparar contraseñas y suponer que es seguro.
- **Un contrato puede decir menos de lo que parece.** `examinar` ayuda a verlo, pero que no encuentre nada no demuestra que esté completo.
- **El filtro y rustc leen el texto con programas distintos.** Una diferencia entre los dos podría abrir un hueco. No se conoce ninguna.

Nadie de fuera ha auditado fidus. Si encuentras una trampa que pase, abre un issue con la propuesta: se vuelve una prueba más.
