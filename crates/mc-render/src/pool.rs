//! Vectors handed back by the lists a frame builds and drops ([`Tess`],
//! [`DrawList`]), so the next frame's lists start with the room the last
//! ones needed instead of growing from nothing, copy by copy, every frame.
//!
//! [`Tess`]: crate::tess::Tess
//! [`DrawList`]: crate::gui::DrawList

use std::cell::RefCell;
use std::thread::LocalKey;

/// Vectors kept per pool.
const KEPT: usize = 16;
/// Larger vectors are let go rather than kept.
const MAX_BYTES: usize = 8 << 20;

pub(crate) type Pool<T> = LocalKey<RefCell<Vec<Vec<T>>>>;

/// An empty vector, with room if the pool had one.
pub(crate) fn take<T>(pool: &'static Pool<T>) -> Vec<T> {
    pool.try_with(|p| p.borrow_mut().pop())
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// Keep `v`'s room for a later [`take`].
pub(crate) fn give<T>(pool: &'static Pool<T>, mut v: Vec<T>) {
    if v.capacity() == 0 || v.capacity() * size_of::<T>().max(1) > MAX_BYTES {
        return;
    }
    v.clear();
    let _ = pool.try_with(|p| {
        if let Ok(mut p) = p.try_borrow_mut()
            && p.len() < KEPT
        {
            p.push(v);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        static TEST_POOL: RefCell<Vec<Vec<u32>>> = const { RefCell::new(Vec::new()) };
    }

    #[test]
    fn a_vector_given_back_comes_out_empty_with_its_room() {
        let mut v = take(&TEST_POOL);
        assert_eq!(v.capacity(), 0);
        v.extend(0..1000);
        give(&TEST_POOL, v);
        let v = take(&TEST_POOL);
        assert!(v.is_empty());
        assert!(v.capacity() >= 1000);
        // Nothing left: a new one.
        assert_eq!(take(&TEST_POOL).capacity(), 0);
    }

    #[test]
    fn huge_vectors_are_not_kept() {
        give(&TEST_POOL, Vec::<u32>::with_capacity(MAX_BYTES));
        assert_eq!(take(&TEST_POOL).capacity(), 0);
    }
}
