//! La prueba habla de lo que Verus entiende por el código. Esto lo compara, ya compilado, con otras
//! versiones escritas aparte.

use fidus_ejemplos::orden::{buscar, ordenar};
use fidus_ejemplos::varint::{codificar, decodificar};

/// xorshift: números revueltos, siempre los mismos.
struct Azar(u64);

impl Azar {
    fn siguiente(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn ordenar_y_buscar_dan_lo_mismo_que_std() {
    let mut azar = Azar(7);
    for largo in 0..300 {
        let v: Vec<u64> = (0..largo).map(|_| azar.siguiente() % 100).collect();
        let mut esperado = v.clone();
        esperado.sort_unstable();
        let r = ordenar(v);
        assert_eq!(r, esperado);
        for x in 0..100 {
            match buscar(&r, x) {
                Some(i) => assert_eq!(r[i], x),
                None => assert!(!r.contains(&x)),
            }
        }
    }
}

/// Otra lectura de LEB128: lee primero y rechaza después lo que sobra o no cabe.
fn otro_lector(b: &[u8]) -> Option<(u64, usize)> {
    let fin = b.iter().position(|c| c & 0x80 == 0)?;
    let n = b[..=fin].iter().enumerate().try_fold(0u128, |n, (i, c)| {
        (i < 10).then(|| n | u128::from(c & 0x7f) << (7 * i))
    })?;
    let sobra = fin > 0 && b[fin] == 0;
    (!sobra).then_some((u64::try_from(n).ok()?, fin + 1))
}

#[test]
fn varint_coincide_con_otro_lector_y_no_acepta_formas_repetidas() {
    let mut azar = Azar(11);
    let orillas = (0..64).flat_map(|b| [(1u64 << b) - 1, 1 << b, (1 << b) + 1]);
    for n in orillas.chain([u64::MAX]).chain((0..10_000).map(|i| {
        let x = Azar(i + 1).siguiente();
        x >> (i % 64)
    })) {
        let bytes = codificar(n);
        assert_eq!(decodificar(&bytes), Some((n, bytes.len())));
        assert_eq!(decodificar(&bytes[..bytes.len() - 1]), None, "cortado");
    }
    let mut leidos = 0;
    for _ in 0..200_000 {
        let bytes: Vec<u8> = (0..azar.siguiente() % 13)
            .map(|_| {
                let x = azar.siguiente();
                // Muchos bytes que siguen y muchos ceros, para llegar seguido a las orillas.
                [0x80, 0xff, 0x00, 0x01, x as u8, x as u8 | 0x80][(x >> 32) as usize % 6]
            })
            .collect();
        let r = decodificar(&bytes);
        assert_eq!(r, otro_lector(&bytes), "{bytes:02x?}");
        leidos += usize::from(r.is_some());
    }
    assert!(leidos > 1000, "casi nada era válido: {leidos}");
    assert_eq!(decodificar(&[0x80, 0x00]), None, "el cero escrito de más");
}
