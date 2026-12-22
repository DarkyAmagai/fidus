// Generado por fidus. No lo edites: cambia el contrato o la propuesta.
// Contrato: fa9e23000d1ca470c9adc03edc7f268566682905cacb0f82864bde10d9ac27d8
// Verus: 0.2026.12.20.7c69201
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


pub fn codificar(n: u64) -> (r: Vec<u8>)
    ensures
        r@ == leb128(n as nat),
{
    let mut r: Vec<u8> = Vec::new();
    let mut resto = n;
    while resto >= 128
        invariant
            r@ + leb128(resto as nat) == leb128(n as nat),
        decreases resto,
    {
        let byte = (resto % 128 + 128) as u8;
        let ghost antes = r@;
        r.push(byte);
        proof {
            assert(leb128(resto as nat) == seq![byte] + leb128((resto / 128) as nat));
            assert(r@ + leb128((resto / 128) as nat) =~= antes + leb128(resto as nat));
        }
        resto = resto / 128;
    }
    r.push(resto as u8);
    r
}

/// Lee el número con el que empieza `b` y dice cuántos bytes ocupa.
/// `None` solo si `b` no empieza con ningún `u64` bien escrito: está cortado, no cabe o le sobran ceros.
pub fn decodificar(b: &[u8]) -> (r: Option<(u64, usize)>)
    ensures
        r is Some ==> (r->0).1 <= b@.len() && b@.subrange(0, (r->0).1 as int) == leb128((r->0).0 as nat),
        r is None ==> forall|n: u64| !(#[trigger] leb128(n as nat)).is_prefix_of(b@),
{
    assert(b@.skip(0) =~= b@);
    ia_decodificar::leer(b, 0, u64::MAX)
}

mod ia_decodificar {
#[allow(unused_imports)]
use super::*;
/// Una secuencia no puede empezar con dos números distintos.
pub proof fn unico(s: Seq<u8>, n: nat, m: nat)
    requires
        leb128(n).is_prefix_of(s),
        leb128(m).is_prefix_of(s),
    ensures
        n == m,
    decreases n,
{
    assert(leb128(n)[0] == s[0]);
    assert(leb128(m)[0] == s[0]);
    if n >= 128 && m >= 128 {
        resto(s, n);
        resto(s, m);
        unico(s.skip(1), n / 128, m / 128);
    }
}

/// Si `s` empieza con un número de varios bytes, después del primero sigue el resto.
pub proof fn resto(s: Seq<u8>, n: nat)
    requires
        n >= 128,
        leb128(n).is_prefix_of(s),
    ensures
        s[0] == n % 128 + 128,
        leb128(n / 128).is_prefix_of(s.skip(1)),
{
    let cola = leb128(n / 128);
    assert(leb128(n) == seq![(n % 128 + 128) as u8] + cola);
    assert(s[0] == leb128(n)[0]);
    assert forall|i: int| 0 <= i < cola.len() implies cola[i] == s.skip(1)[i] by {
        assert(cola[i] == leb128(n)[i + 1]);
        assert(leb128(n)[i + 1] == s[i + 1]);
    }
    assert(cola =~= s.skip(1).subrange(0, cola.len() as int));
}

/// Lee desde `i` un número que no pase de `tope`.
pub fn leer(b: &[u8], i: usize, tope: u64) -> (r: Option<(u64, usize)>)
    requires
        i <= b@.len(),
    ensures
        r is Some ==> (r->0).0 <= tope && i + (r->0).1 <= b@.len() && b@.subrange(
            i as int,
            i + (r->0).1,
        ) == leb128((r->0).0 as nat),
        r is None ==> forall|n: u64|
            n <= tope ==> !(#[trigger] leb128(n as nat)).is_prefix_of(b@.skip(i as int)),
    decreases tope,
{
    let ghost s = b@.skip(i as int);
    if i == b.len() {
        proof {
            assert forall|n: u64| n <= tope implies !(#[trigger] leb128(n as nat)).is_prefix_of(s) by {
                assert(leb128(n as nat).len() > 0);
            }
        }
        return None;
    }
    let c = b[i];
    assert(s[0] == c);
    if c < 128 {
        proof {
            assert(b@.subrange(i as int, i + 1) =~= leb128(c as nat));
            assert(leb128(c as nat) =~= s.subrange(0, 1));
        }
        if c as u64 <= tope {
            return Some((c as u64, 1));
        }
        proof {
            assert forall|n: u64| n <= tope implies !(#[trigger] leb128(n as nat)).is_prefix_of(s) by {
                if leb128(n as nat).is_prefix_of(s) {
                    unico(s, n as nat, c as nat);
                }
            }
        }
        return None;
    }
    if tope < 128 {
        proof {
            assert forall|n: u64| n <= tope implies !(#[trigger] leb128(n as nat)).is_prefix_of(s) by {
                assert(leb128(n as nat)[0] == n);
            }
        }
        return None;
    }
    let sigue = leer(b, i + 1, tope / 128);
    assert(s.skip(1) =~= b@.skip(i + 1));
    if let Some((m, k)) = sigue {
        let bajos = c as u64 - 128;
        if m > 0 && (m < tope / 128 || bajos <= tope % 128) {
            let n = m * 128 + bajos;
            proof {
                assert(n / 128 == m && n % 128 == bajos);
                assert(b@.subrange(i as int, i + k + 1) =~= seq![c] + b@.subrange(i + 1, i + 1 + k));
            }
            return Some((n, k + 1));
        }
        proof {
            assert forall|n: u64| n <= tope implies !(#[trigger] leb128(n as nat)).is_prefix_of(s) by {
                if leb128(n as nat).is_prefix_of(s) {
                    if n < 128 {
                        assert(leb128(n as nat)[0] == n);
                    } else {
                        resto(s, n as nat);
                        assert(leb128(m as nat) =~= s.skip(1).subrange(0, k as int));
                        unico(s.skip(1), n as nat / 128, m as nat);
                    }
                }
            }
        }
        return None;
    }
    proof {
        assert forall|n: u64| n <= tope implies !(#[trigger] leb128(n as nat)).is_prefix_of(s) by {
            if leb128(n as nat).is_prefix_of(s) {
                if n < 128 {
                    assert(leb128(n as nat)[0] == n);
                } else {
                    resto(s, n as nat);
                    assert(leb128((n / 128) as nat).is_prefix_of(b@.skip(i + 1)));
                }
            }
        }
    }
    None
}
}

} // verus!
