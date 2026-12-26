//! The folder list the directory console opens for `ls` and for `Tab` with
//! several matches: what is in it, how it is laid out in columns, and which
//! part of it shows. It is drawn as a sheet.

use unicode_width::UnicodeWidthStr;

use crate::components::dir_args::PathArg;

/// Rows of entries at most, so that some of the cases stay in view.
const MAX_ROWS: usize = 8;
/// A column is as wide as its longest name needs, up to this.
const MAX_COLUMN: usize = 36;
/// Blank cells between two columns.
pub const COLUMN_GAP: usize = 3;
/// The icon and the space after it.
pub const ICON_CELLS: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Entry {
    pub is_dir: bool,
    pub name: String,
}

impl Entry {
    /// Whether the name can stand in the one-line input and be read back.
    pub fn typeable(&self) -> bool {
        !self
            .name
            .chars()
            .any(|c| c.is_control() || c == char::REPLACEMENT_CHARACTER)
    }
}

/// Folders first, then files, each alphabetically.
pub fn sort(entries: &mut [Entry]) {
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
}

/// The grid a list was last laid out in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Grid {
    pub columns: usize,
    pub rows: usize,
    /// Cells of one column, without the gap after it.
    pub cell: usize,
}

pub struct Listing {
    /// The listed folder, home-relative.
    pub folder: String,
    pub entries: Vec<Entry>,
    /// What to type before a name to reach it from the current folder.
    base: PathArg,
    /// The entry `Tab` chose.
    pub pick: Option<usize>,
    /// While `Tab` cycles, the line before the path it fills in.
    pub cycling: Option<String>,
    /// The first entry on screen; always the first of its row.
    first: usize,
    grid: Grid,
    /// Bring the pick into view at the next layout.
    follow: bool,
}

impl Listing {
    pub fn new(folder: String, base: PathArg, entries: Vec<Entry>) -> Self {
        Self {
            folder,
            entries,
            base,
            pick: None,
            cycling: None,
            first: 0,
            grid: Grid {
                columns: 1,
                rows: 1,
                cell: 1,
            },
            follow: false,
        }
    }

    /// The path of an entry as it goes into the command line.
    pub fn typed_path(&self, index: usize) -> String {
        let Entry { is_dir, name } = &self.entries[index];
        let slash = if *is_dir { "/" } else { "" };
        self.base.with(&format!("{name}{slash}")).typed()
    }

    /// Moves the pick on, round to the start again after the last one.
    pub fn pick_next(&mut self) -> usize {
        let next = self.pick.map_or(0, |pick| (pick + 1) % self.entries.len());
        self.pick = Some(next);
        self.follow = true;
        next
    }

    pub fn stop_cycling(&mut self) {
        self.pick = None;
        self.cycling = None;
    }

    /// Arranges the entries for `width` cells and at most `room` rows.
    pub fn lay_out(&mut self, width: usize, room: usize) -> Grid {
        let needed = self
            .entries
            .iter()
            .map(|entry| ICON_CELLS + entry.name.width() + usize::from(entry.is_dir))
            .max()
            .unwrap_or(1);
        let column = needed.min(MAX_COLUMN).min(width.max(1));
        let columns =
            ((width + COLUMN_GAP) / (column + COLUMN_GAP)).clamp(1, self.entries.len().max(1));
        // The room that is left goes to names that were too long.
        let share = ((width + COLUMN_GAP) / columns).saturating_sub(COLUMN_GAP);
        let grid = Grid {
            columns,
            rows: self.entries.len().div_ceil(columns).min(MAX_ROWS).min(room),
            cell: needed.min(share),
        };
        let resized = grid != self.grid;
        self.grid = grid;
        self.first -= self.first % columns;
        if let Some(pick) = self.pick.filter(|_| self.follow || resized) {
            let row = pick / columns;
            let top = self.first / columns;
            self.first = top.clamp((row + 1).saturating_sub(grid.rows), row) * columns;
        }
        self.follow = false;
        self.first = self.first.min(self.last_first());
        grid
    }

    /// `first` when scrolled to the end.
    fn last_first(&self) -> usize {
        let rows = self.entries.len().div_ceil(self.grid.columns);
        rows.saturating_sub(self.grid.rows) * self.grid.columns
    }

    /// The entries on screen, as indexes.
    pub fn shown(&self) -> std::ops::Range<usize> {
        let end = self.first + self.grid.columns * self.grid.rows;
        self.first..end.min(self.entries.len())
    }

    pub fn scroll(&mut self, down: bool, rows: usize) {
        let step = rows * self.grid.columns;
        self.first = if down {
            (self.first + step).min(self.last_first())
        } else {
            self.first.saturating_sub(step)
        };
    }

    pub fn page(&mut self, down: bool) {
        self.scroll(down, self.grid.rows.max(1));
    }

    /// `40 items`, or `1-18 of 40 items` when they don't all fit.
    pub fn count(&self) -> String {
        let total = self.entries.len();
        let items = if total == 1 { "item" } else { "items" };
        let shown = self.shown();
        if shown.len() == total || shown.is_empty() {
            format!("{total} {items}")
        } else {
            format!("{}-{} of {total} {items}", shown.start + 1, shown.end)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(count: usize, name_width: usize) -> Listing {
        let entries = (0..count)
            .map(|index| Entry {
                is_dir: false,
                name: format!("{index:0name_width$}"),
            })
            .collect();
        Listing::new("~/cp".to_string(), PathArg::default(), entries)
    }

    #[test]
    fn columns_follow_the_width_and_the_longest_name() {
        let mut list = listing(40, 10);
        let grid = list.lay_out(76, 20);
        assert_eq!((grid.columns, grid.rows, grid.cell), (5, 8, 12));
        assert_eq!(list.count(), "40 items");
        let grid = list.lay_out(44, 6);
        assert_eq!((grid.columns, grid.rows), (3, 6), "no more than the room");
        assert_eq!(list.count(), "1-18 of 40 items");
        assert_eq!(list.lay_out(12, 20).columns, 1);
        assert_eq!(list.lay_out(5, 20).cell, 5, "cut to the width");

        // Very long names get no column of their own width, unless there
        // is nothing else to put there.
        assert_eq!(listing(9, 70).lay_out(76, 20).columns, 2);
        assert_eq!(listing(1, 70).lay_out(76, 20).cell, 72);
    }

    #[test]
    fn scrolling_stops_at_both_ends_and_follows_the_pick() {
        let mut list = listing(40, 10);
        list.lay_out(44, 6);
        list.scroll(false, 1);
        assert_eq!(list.shown(), 0..18);
        list.scroll(true, 1);
        assert_eq!(list.shown(), 3..21);
        for _ in 0..5 {
            list.page(true);
        }
        assert_eq!(list.shown(), 24..40);
        list.page(false);
        assert_eq!(list.shown(), 6..24);

        for wanted in (0..40).chain(0..3) {
            assert_eq!(list.pick_next(), wanted);
            list.lay_out(44, 6);
            assert!(list.shown().contains(&wanted), "{wanted}");
        }
        // The wheel may leave the pick behind; a new width finds it again.
        list.page(true);
        list.lay_out(44, 6);
        assert!(!list.shown().contains(&2));
        list.lay_out(12, 6);
        assert!(list.shown().contains(&2));
    }
}
