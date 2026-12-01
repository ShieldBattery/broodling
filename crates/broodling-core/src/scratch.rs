//! Buffers for unit-finder query results, reserved when a game starts so that no query allocates
//! while stepping.
//!
//! A query's results are often walked while code runs that makes another query: a splash or an
//! Irradiate tick damages each unit it found, and the hit reaction then looks for the victim's
//! neighbours. So there is a small stack of buffers rather than one: each query takes one and
//! gives it back when its walk is done.

use crate::list::Slot;

/// How deep queries nest while their results are walked. Three levels are seen (a damage tick's
/// search, the hit reaction's, and one inside that); the rest is margin. Running out still works,
/// but allocates, which the no-allocation test reports.
const DEPTH: usize = 6;

/// The stack of query buffers.
#[derive(Clone, Debug)]
pub(crate) struct QueryScratch {
    free: Vec<Vec<Slot>>,
}

impl QueryScratch {
    /// Buffers that each hold `capacity` slots: every unit, so none ever grows.
    pub(crate) fn new(capacity: usize) -> Self {
        let mut free = Vec::with_capacity(DEPTH);
        free.extend((0..DEPTH).map(|_| Vec::with_capacity(capacity)));
        Self { free }
    }

    /// An empty buffer to fill.
    pub(crate) fn take(&mut self) -> Vec<Slot> {
        self.free.pop().unwrap_or_default()
    }

    /// Return a buffer taken with [`Self::take`].
    pub(crate) fn give(&mut self, mut buffer: Vec<Slot>) {
        buffer.clear();
        if self.free.len() < self.free.capacity() {
            self.free.push(buffer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::QueryScratch;
    use crate::list::Slot;

    #[test]
    fn nested_takes_get_reserved_buffers() {
        let mut s = QueryScratch::new(8);
        let mut outer = s.take();
        let mut inner = s.take();
        assert!(outer.capacity() >= 8 && inner.capacity() >= 8);
        outer.push(Slot::new(1));
        inner.push(Slot::new(2));
        s.give(inner);
        s.give(outer);
        assert!(s.take().is_empty());
    }
}
