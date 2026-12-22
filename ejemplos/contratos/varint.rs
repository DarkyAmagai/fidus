// Enteros de largo variable (LEB128 sin signo), como los guardan Protocol Buffers, DWARF y WebAssembly.
// Leerlos mal es una falla de seguridad conocida: datos cortados, desbordes y números escritos de más
// de una forma. Este contrato cubre las tres.
use vstd::prelude::*;

verus! {

/// La única forma válida de escribir `n`: 7 bits por byte, primero los más bajos. Todos los bytes
/// menos el último llevan prendido el bit alto.
pub open spec fn leb128(n: nat) -> Seq<u8>
    decreases n,
{
    if n < 128 {
        seq![n as u8]
    } else {
        seq![(n % 128 + 128) as u8] + leb128(n / 128)
    }
}

//@pieza codificar
pub fn codificar(n: u64) -> (r: Vec<u8>)
    ensures
        r@ == leb128(n as nat),
{
    //@cuerpo
}

//@pieza decodificar
/// Lee el número con el que empieza `b` y dice cuántos bytes ocupa.
/// `None` solo si `b` no empieza con ningún `u64` bien escrito: está cortado, no cabe o le sobran ceros.
pub fn decodificar(b: &[u8]) -> (r: Option<(u64, usize)>)
    ensures
        r is Some ==> (r->0).1 <= b@.len() && b@.subrange(0, (r->0).1 as int) == leb128((r->0).0 as nat),
        r is None ==> forall|n: u64| !(#[trigger] leb128(n as nat)).is_prefix_of(b@),
{
    //@cuerpo
}

//@fin
} // verus!
