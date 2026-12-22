// Sorting and searching: what they must do, without saying how.
use vstd::prelude::*;

verus! {

/// Every number is less than or equal to all the ones after it.
pub open spec fn sorted(s: Seq<u64>) -> bool {
    forall|i: int, j: int| 0 <= i < j < s.len() ==> s[i] <= s[j]
}

//@piece sort
/// The same numbers, each the same number of times, from smallest to largest.
pub fn sort(v: Vec<u64>) -> (r: Vec<u64>)
    ensures
        sorted(r@),
        r@.to_multiset() == v@.to_multiset(),
{
    //@body
}

//@piece search
/// Where `x` is, or `None` only if it really is not there.
pub fn search(v: &[u64], x: u64) -> (r: Option<usize>)
    requires
        sorted(v@),
    ensures
        r is Some ==> r->0 < v@.len() && v@[r->0 as int] == x,
        r is None ==> !v@.contains(x),
{
    //@body
}

//@end
} // verus!
