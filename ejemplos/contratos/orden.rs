// Ordenar y buscar: qué deben cumplir, sin decir cómo.
use vstd::prelude::*;

verus! {

/// Cada número es menor o igual que todos los que le siguen.
pub open spec fn ordenado(s: Seq<u64>) -> bool {
    forall|i: int, j: int| 0 <= i < j < s.len() ==> s[i] <= s[j]
}

//@pieza ordenar
/// Los mismos números, cada uno las mismas veces, de menor a mayor.
pub fn ordenar(v: Vec<u64>) -> (r: Vec<u64>)
    ensures
        ordenado(r@),
        r@.to_multiset() == v@.to_multiset(),
{
    //@cuerpo
}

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

//@fin
} // verus!
