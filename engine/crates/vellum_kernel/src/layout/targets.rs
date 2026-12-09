//! Rows indexed by a stack target's place.
//!
//! Implements: none. Defines storage for per-target data.

use super::Item;

/// A row of target data. Unwritten places have their default value.
pub trait TargetRow<T: Item + Copy + Default>: Item {
    fn empty() -> Self;

    fn as_slice(&self) -> &[T];

    /// Opens the place at `index`, filling any new places with defaults. A fixed
    /// row has room for every target the entry can hold.
    fn at_mut(&mut self, index: usize) -> &mut T;
}

impl<T: Item + Copy + Default, const N: usize> TargetRow<T> for [T; N] {
    #[inline]
    fn empty() -> Self {
        [T::default(); N]
    }

    #[inline]
    fn as_slice(&self) -> &[T] {
        self
    }

    #[inline]
    fn at_mut(&mut self, index: usize) -> &mut T {
        &mut self[index]
    }
}

impl<T: Item + Copy + Default> TargetRow<T> for Vec<T> {
    #[inline]
    fn empty() -> Self {
        Vec::new()
    }

    #[inline]
    fn as_slice(&self) -> &[T] {
        self
    }

    fn at_mut(&mut self, index: usize) -> &mut T {
        if index >= self.len() {
            self.resize(index + 1, T::default());
        }
        &mut self[index]
    }
}
