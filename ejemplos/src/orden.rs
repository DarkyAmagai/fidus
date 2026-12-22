// Generado por fidus. No lo edites: cambia el contrato o la propuesta.
// Contrato: 80e6688a957d83fb79edaf916b9a072903511dcfb4874072cf061edd4d477071
// Verus: 0.2026.12.20.7c69201
// Variante de ordenar: mezcla
// Ordenar y buscar: qué deben cumplir, sin decir cómo.
use vstd::prelude::*;

verus! {

/// Cada número es menor o igual que todos los que le siguen.
pub open spec fn ordenado(s: Seq<u64>) -> bool {
    forall|i: int, j: int| 0 <= i < j < s.len() ==> s[i] <= s[j]
}


/// Los mismos números, cada uno las mismas veces, de menor a mayor.
pub fn ordenar(v: Vec<u64>) -> (r: Vec<u64>)
    ensures
        ordenado(r@),
        r@.to_multiset() == v@.to_multiset(),
{
    let r = ia_ordenar::ordenar_tramo(&v, 0, v.len());
    proof {
        assert(v@.subrange(0, v@.len() as int) =~= v@);
    }
    r
}

mod ia_ordenar {
#[allow(unused_imports)]
use super::*;
/// Agregar al final algo que no es menor que nada conserva el orden.
pub proof fn agregar_conserva_orden(r: Seq<u64>, x: u64)
    requires
        ordenado(r),
        forall|s: int| 0 <= s < r.len() ==> r[s] <= x,
    ensures
        ordenado(r.push(x)),
{
    let a = r.push(x);
    assert forall|s: int, t: int| 0 <= s < t < a.len() implies a[s] <= a[t] by {
        assert(a[s] == r[s]);
        if t < r.len() {
            assert(r[s] <= r[t]);
        } else {
            assert(a[t] == x);
        }
    }
}

/// Junta dos listas ordenadas en una.
pub fn mezclar(a: &Vec<u64>, b: &Vec<u64>) -> (r: Vec<u64>)
    requires
        ordenado(a@),
        ordenado(b@),
    ensures
        ordenado(r@),
        r@.to_multiset() == a@.to_multiset().add(b@.to_multiset()),
{
    let na = a.len();
    let nb = b.len();
    let mut r: Vec<u64> = Vec::new();
    let mut i: usize = 0;
    let mut j: usize = 0;
    proof {
        let ea = a@.subrange(0, 0);
        let eb = b@.subrange(0, 0);
        vstd::seq_lib::lemma_multiset_commutative(ea, eb);
        assert(r@ =~= ea + eb);
    }
    while i < na || j < nb
        invariant
            na == a@.len(),
            nb == b@.len(),
            i <= na,
            j <= nb,
            ordenado(a@),
            ordenado(b@),
            ordenado(r@),
            forall|s: int, t: int| 0 <= s < r@.len() && i <= t < na ==> r@[s] <= a@[t],
            forall|s: int, t: int| 0 <= s < r@.len() && j <= t < nb ==> r@[s] <= b@[t],
            r@.to_multiset() == a@.subrange(0, i as int).to_multiset().add(
                b@.subrange(0, j as int).to_multiset(),
            ),
        decreases (na - i) + (nb - j),
    {
        let ghost viejo = r@;
        let ghost pa = a@.subrange(0, i as int);
        let ghost pb = b@.subrange(0, j as int);
        if j == nb || (i < na && a[i] <= b[j]) {
            let x = a[i];
            proof {
                assert forall|s: int| 0 <= s < viejo.len() implies viejo[s] <= x by {
                    assert(viejo[s] <= a@[i as int]);
                }
                agregar_conserva_orden(viejo, x);
                vstd::seq_lib::to_multiset_build(viejo, x);
                vstd::seq_lib::to_multiset_build(pa, x);
                assert(a@.subrange(0, i as int + 1) =~= pa.push(x));
                assert(pa.to_multiset().add(pb.to_multiset()).insert(x) =~= pa.to_multiset().insert(
                    x,
                ).add(pb.to_multiset()));
            }
            r.push(x);
            proof {
                assert forall|s: int, t: int| 0 <= s < r@.len() && i + 1 <= t < na implies r@[s]
                    <= a@[t] by {
                    assert(a@[i as int] <= a@[t]);
                    if s < viejo.len() {
                        assert(r@[s] == viejo[s]);
                        assert(viejo[s] <= a@[t]);
                    }
                }
                assert forall|s: int, t: int| 0 <= s < r@.len() && j <= t < nb implies r@[s]
                    <= b@[t] by {
                    if s < viejo.len() {
                        assert(r@[s] == viejo[s]);
                        assert(viejo[s] <= b@[t]);
                    } else {
                        assert(x <= b@[j as int]);
                        if t > j {
                            assert(b@[j as int] <= b@[t]);
                        }
                    }
                }
            }
            i = i + 1;
        } else {
            let x = b[j];
            proof {
                assert forall|s: int| 0 <= s < viejo.len() implies viejo[s] <= x by {
                    assert(viejo[s] <= b@[j as int]);
                }
                agregar_conserva_orden(viejo, x);
                vstd::seq_lib::to_multiset_build(viejo, x);
                vstd::seq_lib::to_multiset_build(pb, x);
                assert(b@.subrange(0, j as int + 1) =~= pb.push(x));
                assert(pa.to_multiset().add(pb.to_multiset()).insert(x) =~= pa.to_multiset().add(
                    pb.to_multiset().insert(x),
                ));
            }
            r.push(x);
            proof {
                assert forall|s: int, t: int| 0 <= s < r@.len() && j + 1 <= t < nb implies r@[s]
                    <= b@[t] by {
                    assert(b@[j as int] <= b@[t]);
                    if s < viejo.len() {
                        assert(r@[s] == viejo[s]);
                        assert(viejo[s] <= b@[t]);
                    }
                }
                assert forall|s: int, t: int| 0 <= s < r@.len() && i <= t < na implies r@[s]
                    <= a@[t] by {
                    if s < viejo.len() {
                        assert(r@[s] == viejo[s]);
                        assert(viejo[s] <= a@[t]);
                    } else {
                        assert(x <= a@[i as int]);
                        if t > i {
                            assert(a@[i as int] <= a@[t]);
                        }
                    }
                }
            }
            j = j + 1;
        }
    }
    proof {
        assert(a@.subrange(0, i as int) =~= a@);
        assert(b@.subrange(0, j as int) =~= b@);
    }
    r
}

/// Ordena `v[desde..hasta]`: parte a la mitad, ordena cada parte y las mezcla.
pub fn ordenar_tramo(v: &Vec<u64>, desde: usize, hasta: usize) -> (r: Vec<u64>)
    requires
        desde <= hasta <= v@.len(),
    ensures
        ordenado(r@),
        r@.to_multiset() == v@.subrange(desde as int, hasta as int).to_multiset(),
    decreases hasta - desde,
{
    if hasta - desde <= 1 {
        let mut r: Vec<u64> = Vec::new();
        if desde < hasta {
            r.push(v[desde]);
        }
        proof {
            assert(r@ =~= v@.subrange(desde as int, hasta as int));
        }
        r
    } else {
        let medio = desde + (hasta - desde) / 2;
        let a = ordenar_tramo(v, desde, medio);
        let b = ordenar_tramo(v, medio, hasta);
        proof {
            let sa = v@.subrange(desde as int, medio as int);
            let sb = v@.subrange(medio as int, hasta as int);
            vstd::seq_lib::lemma_multiset_commutative(sa, sb);
            assert(v@.subrange(desde as int, hasta as int) =~= sa + sb);
        }
        mezclar(&a, &b)
    }
}
}

/// Dónde está `x`, o `None` solo si de verdad no está.
pub fn buscar(v: &[u64], x: u64) -> (r: Option<usize>)
    requires
        ordenado(v@),
    ensures
        r is Some ==> r->0 < v@.len() && v@[r->0 as int] == x,
        r is None ==> !v@.contains(x),
{
    let mut desde: usize = 0;
    let mut hasta: usize = v.len();
    while desde < hasta
        invariant
            ordenado(v@),
            desde <= hasta <= v@.len(),
            forall|i: int| 0 <= i < desde ==> v@[i] < x,
            forall|i: int| hasta <= i < v@.len() ==> v@[i] > x,
        decreases hasta - desde,
    {
        let medio = desde + (hasta - desde) / 2;
        let aqui = v[medio];
        if aqui == x {
            return Some(medio);
        } else if aqui < x {
            desde = medio + 1;
        } else {
            hasta = medio;
        }
    }
    None
}

} // verus!
