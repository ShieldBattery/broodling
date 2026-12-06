//! Whether one unit is in a border query's result (spec 4.1), for callers that test a known
//! candidate list instead of querying.

use super::{Finder, Rect, Y, lower_bound};
use crate::list::Slot;

impl Finder {
    /// Whether [`border_query`](Self::border_query) of `rect` would return `unit`, once the
    /// generation window is closed (spec 4.6) and no mark can change a result: the unit has an
    /// x edge in `rect.left..rect.right`, its `T` is below `rect.bottom` and its `B` at least
    /// `rect.top`, and some unit has a y edge in `rect.top..rect.bottom`.
    pub fn border_query_holds(&self, rect: Rect, unit: Slot) -> bool {
        debug_assert!(!self.generation_window_open());
        let Some(b) = self.stored_box(unit) else {
            return false;
        };
        let (l, t, r, bo) = (
            i32::from(rect.left),
            i32::from(rect.top),
            i32::from(rect.right),
            i32::from(rect.bottom),
        );
        let x_in = |c: i32| c >= l && c < r;
        if !(x_in(b.left) || x_in(b.right)) || b.top >= bo || b.bottom < t {
            return false;
        }
        let ys = &self.axes[Y];
        let y_begin = lower_bound(ys, t);
        ys.get(y_begin).is_some_and(|e| e.coord < bo)
    }
}
