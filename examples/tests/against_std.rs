//! The proof is about what Verus understands the code to be. This compares the compiled code with
//! other versions written separately.

use fidus_examples::sorting::{search, sort};
use fidus_examples::varint::{decode, encode};

/// xorshift: shuffled numbers, always the same ones.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn sort_and_search_match_std() {
    let mut rng = Rng(7);
    for len in 0..300 {
        let v: Vec<u64> = (0..len).map(|_| rng.next() % 100).collect();
        let mut expected = v.clone();
        expected.sort_unstable();
        let r = sort(v);
        assert_eq!(r, expected);
        for x in 0..100 {
            match search(&r, x) {
                Some(i) => assert_eq!(r[i], x),
                None => assert!(!r.contains(&x)),
            }
        }
    }
}

/// Another LEB128 reader: it reads first and then rejects what is extra or does not fit.
fn other_reader(b: &[u8]) -> Option<(u64, usize)> {
    let end = b.iter().position(|c| c & 0x80 == 0)?;
    let n = b[..=end].iter().enumerate().try_fold(0u128, |n, (i, c)| {
        (i < 10).then(|| n | u128::from(c & 0x7f) << (7 * i))
    })?;
    let extra = end > 0 && b[end] == 0;
    (!extra).then_some((u64::try_from(n).ok()?, end + 1))
}

#[test]
fn varint_matches_another_reader_and_accepts_no_second_form() {
    let mut rng = Rng(11);
    let edges = (0..64).flat_map(|b| [(1u64 << b) - 1, 1 << b, (1 << b) + 1]);
    for n in edges.chain([u64::MAX]).chain((0..10_000).map(|i| {
        let x = Rng(i + 1).next();
        x >> (i % 64)
    })) {
        let bytes = encode(n);
        assert_eq!(decode(&bytes), Some((n, bytes.len())));
        assert_eq!(decode(&bytes[..bytes.len() - 1]), None, "truncated");
    }
    let mut read_ok = 0;
    for _ in 0..200_000 {
        let bytes: Vec<u8> = (0..rng.next() % 13)
            .map(|_| {
                let x = rng.next();
                // Many continuation bytes and many zeros, to hit the edges often.
                [0x80, 0xff, 0x00, 0x01, x as u8, x as u8 | 0x80][(x >> 32) as usize % 6]
            })
            .collect();
        let r = decode(&bytes);
        assert_eq!(r, other_reader(&bytes), "{bytes:02x?}");
        read_ok += usize::from(r.is_some());
    }
    assert!(read_ok > 1000, "almost nothing was valid: {read_ok}");
    assert_eq!(
        decode(&[0x80, 0x00]),
        None,
        "zero written with an extra byte"
    );
}
