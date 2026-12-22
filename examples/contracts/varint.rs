// Variable-length integers (unsigned LEB128), as stored by Protocol Buffers, DWARF and WebAssembly.
// Reading them wrong is a known kind of security bug: truncated data, overflows and numbers written
// in more than one way. This contract covers all three.
use vstd::prelude::*;

verus! {

/// The only valid way to write `n`: 7 bits per byte, lowest first. Every byte except the last has
/// its high bit set.
pub open spec fn leb128(n: nat) -> Seq<u8>
    decreases n,
{
    if n < 128 {
        seq![n as u8]
    } else {
        seq![(n % 128 + 128) as u8] + leb128(n / 128)
    }
}

//@piece encode
pub fn encode(n: u64) -> (r: Vec<u8>)
    ensures
        r@ == leb128(n as nat),
{
    //@body
}

//@piece decode
/// Reads the number at the start of `b` and says how many bytes it takes.
/// `None` only if `b` does not start with a well-written `u64`: it is truncated, does not fit or has
/// extra zeros.
pub fn decode(b: &[u8]) -> (r: Option<(u64, usize)>)
    ensures
        r is Some ==> (r->0).1 <= b@.len() && b@.subrange(0, (r->0).1 as int) == leb128((r->0).0 as nat),
        r is None ==> forall|n: u64| !(#[trigger] leb128(n as nat)).is_prefix_of(b@),
{
    //@body
}

//@end
} // verus!
