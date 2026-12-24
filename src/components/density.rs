//! How much air the layout leaves: normal, or compact for a small split.
//!
//! Like the theme, the choice is one global the whole screen reads, so the
//! config sheet can preview it live. Compact tightens the frame (header and
//! footer) and never the cases. The frame keeps a normal and a compact set of
//! values and [`pick`]s one, and nothing else asks which mode is on.
//!
//! This is the user's setting, not the terminal's size: a narrow card
//! shortening its verdict is a separate decision, made from its width.

use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(not(test))]
static COMPACT: AtomicBool = AtomicBool::new(false);

// Tests run in parallel; as with the theme, each keeps its own.
#[cfg(test)]
thread_local! {
    static COMPACT: AtomicBool = const { AtomicBool::new(false) };
}

fn with_compact<T>(f: impl FnOnce(&AtomicBool) -> T) -> T {
    #[cfg(not(test))]
    {
        f(&COMPACT)
    }
    #[cfg(test)]
    {
        COMPACT.with(|compact| f(compact))
    }
}

/// Lay the whole UI out compactly, or normally.
pub fn set_compact(on: bool) {
    with_compact(|compact| compact.store(on, Ordering::Relaxed));
}

/// Whichever of the two values the active density uses.
pub fn pick<T>(normal: T, compact: T) -> T {
    if with_compact(|compact| compact.load(Ordering::Relaxed)) {
        compact
    } else {
        normal
    }
}
