//! Everything zch draws.
//!
//! Full layout (default); `R E D` are a case's run, edit and delete icons:
//! ```text
//!   zch  v3.2.0                                      ● E_Prime_Destruction    ┐ header
//!                                                                             │ (surface)
//!   ~ › cp › round912                                                         ┘
//! ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━──────────────────────────────────────────────  progress
//!
//! ▎ 01  R  E  D               accepted                          4 ms · 3.1 MB +
//!
//! ▎ 02  R  E  D             wrong answer                        9 ms · 3.0 MB -
//! ▎     5
//! ▎     10                          │ 0
//!
//!                                    ⠹ E_Prime_Destruction  running on test 4   12 s
//!   [run all] [submit] [add]         ✓ D_Separate_Lily                  accepted     actions
//!
//!  NORMAL  1 of 3 failed · 1.24 s                                     [help]   console
//! ```
//!
//! Compact layout (`compact` on in the config sheet) puts the wordmark, folder
//! path and problem on one header row and drops the blank row above the
//! console; the cases keep the same spacing in both.
//! ```text
//!   zch   ~ › cp › round912                          ● E_Prime_Destruction     header
//! ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━──────────────────────────────────────────────  progress
//!   ...
//!
//!                                    ⠹ E_Prime_Destruction  running on test 4   12 s
//!   [run all] [submit] [add]         ✓ D_Separate_Lily                  accepted     actions
//!  NORMAL  1 of 3 failed · 1.24 s                                     [help]   console
//! ```
//!
//! In a narrow window the submissions have rows of their own above the
//! buttons. Before the first problem there is only the console.
//!
//! One column that only gets narrower. Each layout's minimum size is what
//! the splash needs inside its chrome, so nothing is ever drawn half-clipped;
//! below it a "too small" screen names the minimum of the layout in force.
//!
//! | module    | draws                                                 |
//! |-----------|-------------------------------------------------------|
//! | `chrome`  | header, progress rule, submissions, buttons, console  |
//! | `session` | the interactive transcript                            |
//! | `sheets`  | help, messages, the directory list, the pane viewer…  |
//! | `motion`  | transition state shared by all of them                |

use std::time::{Duration, Instant};

use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::Style,
    text::{Line, Span, Text},
    widgets::{Paragraph, ScrollbarOrientation, ScrollbarState},
};

use super::*;

mod chrome;
mod motion;
mod session;
mod sheets;

pub(super) use motion::{Motion, Sheet};

use crate::components::{
    dir_terminal::PATH_GLOW, motion as anim, scrollbar, splash, status::format_elapsed,
    tc_list::ListLook, testcase::CaseFocus, ui,
};

/// The row above the header's content. The one below it holds the rule too.
/// Both are an eighth short of a full row.
const HEADER_PAD: u16 = 1;
/// Blank rows above and below the body.
const BODY_GAP: u16 = 1;

/// The numbers that differ between the full and compact frame layouts.
/// Only the header and footer change; the body keeps the same spacing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FrameLayout {
    /// The app bar and the gap under it, above the folder row. At 0 the two
    /// share one row.
    pub(super) app_bar_rows: u16,
    /// Blank rows between the action row, when there is one, and the console.
    pub(super) footer_pad: u16,
}

pub(super) const FULL: FrameLayout = FrameLayout {
    app_bar_rows: 2,
    footer_pad: 1,
};

/// Compact keeps the slim one-line header and drops the blank row above the
/// console.
pub(super) const COMPACT: FrameLayout = FrameLayout {
    app_bar_rows: 0,
    footer_pad: 0,
};

pub(super) const fn frame_layout(compact: bool) -> FrameLayout {
    if compact { COMPACT } else { FULL }
}

impl FrameLayout {
    /// Rows of the header; the folder, or the command line, is the last one.
    pub(super) const fn header_rows(self) -> u16 {
        HEADER_PAD + self.app_bar_rows + 1
    }

    /// The header, rule and gap above the splash; a gap and the console below
    /// it. With a problem there is an action row too, but the cases need less
    /// than the splash.
    const fn chrome_rows(self) -> u16 {
        self.header_rows() + 1 + BODY_GAP + BODY_GAP + 1
    }

    /// The smallest terminal height this layout draws without clipping.
    pub(super) const fn min_height(self) -> u16 {
        splash::MIN_HEIGHT + self.chrome_rows()
    }
}

const MIN_WIDTH: u16 = splash::MIN_WIDTH;

/// The fewest cells the submissions take beside the buttons; with less they
/// get rows of their own.
const SUBMISSIONS_MIN: u16 = 30;
/// Blank cells between the buttons and the submissions beside them.
const SUBMISSIONS_GAP: u16 = 2;
/// Rows the cases keep before any submission shows.
const BODY_MIN: u16 = 4;

/// Whether a screen `width` cells wide has the submissions above the buttons
/// instead of beside them. The widest buttons decide, so a mode never moves
/// them.
fn stacked(width: u16) -> bool {
    width < ui::GUTTER * 2 + chrome::widest_actions() + SUBMISSIONS_GAP + SUBMISSIONS_MIN
}

/// What the rows between the cases and the console have to hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Bottom {
    /// The cells the buttons take; `None` when there is no action row.
    actions: Option<u16>,
    submissions: u16,
}

/// Where each part of the screen goes this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Regions {
    header: Rect,
    rule: Rect,
    body: Rect,
    /// All the room the submissions have, beside or above the buttons.
    submissions: Rect,
    /// The row of the buttons, or no rows at all.
    actions: Rect,
    console: Rect,
}

/// The frame's geometry for `layout`: its header, the progress rule, the body
/// and a blank row, then the submissions and the buttons, `layout.footer_pad`,
/// and the console on the last row. Submissions grow upwards and give way
/// before the body does; the buttons never move.
fn regions(area: Rect, layout: FrameLayout, bottom: Bottom) -> Regions {
    let row = |y: u16, height: u16| Rect {
        x: area.x,
        y,
        width: area.width,
        height,
    };
    let page = |y: u16, height: u16| inset(row(y, height));
    let header = row(area.y, layout.header_rows());
    let rule = row(header.bottom(), 1);
    let body_top = rule.bottom() + BODY_GAP;
    let console = row(area.bottom() - 1, 1);

    let (submissions, actions) = match bottom.actions {
        None => (page(console.y, 0), page(console.y, 0)),
        Some(buttons) => {
            let actions = page(console.y.saturating_sub(layout.footer_pad + 1), 1);
            // Beside the buttons one row is there anyway.
            let shared = u16::from(!stacked(area.width));
            let spare = actions.y.saturating_sub(body_top + BODY_MIN + BODY_GAP);
            let rows = bottom.submissions.min(spare + shared);
            let mut room = page(actions.y + shared - rows, rows);
            if shared > 0 {
                let taken = buttons + SUBMISSIONS_GAP;
                room.x += taken;
                room.width = room.width.saturating_sub(taken);
            }
            (room, actions)
        }
    };
    let footer_top = match submissions.height {
        0 => actions.y,
        _ => submissions.y.min(actions.y),
    };
    let body = page(
        body_top,
        footer_top.saturating_sub(BODY_GAP).saturating_sub(body_top),
    );
    Regions {
        header,
        rule,
        body,
        submissions,
        actions,
        console,
    }
}

/// A row's text area: the 2-cell inset every row in the frame shares.
fn inset(row: Rect) -> Rect {
    Rect {
        x: row.x + ui::GUTTER,
        width: row.width.saturating_sub(ui::GUTTER * 2),
        ..row
    }
}

impl Helper {
    /// Any background work that deserves an animated loader.
    pub fn busy(&self) -> bool {
        self.running
            || self.session.as_ref().is_some_and(|session| session.alive)
            || self.submissions.iter().any(|s| !s.done())
    }

    /// How soon the screen needs another frame with no input, or `None`
    /// when nothing on it is moving.
    pub fn frame_interval(&self, now: Instant) -> Option<Duration> {
        let card = self.header_card.as_ref().map(|card| card.wakes_in(now));
        [self.motion_interval(now), card]
            .into_iter()
            .flatten()
            .min()
    }

    fn motion_interval(&self, now: Instant) -> Option<Duration> {
        if !anim::enabled() {
            // Elapsed counters still tick, just without the motion.
            return self.busy().then_some(Duration::from_millis(500));
        }
        let m = &self.motion;
        let transitioning = m
            .sheet
            .is_some_and(|(_, since)| anim::active(since, anim::SETTLE, now))
            || m.flash
                .is_some_and(|(_, since)| anim::active(since, anim::FLASH, now))
            || m.problem_at
                .is_some_and(|since| anim::active(since, anim::REVEAL, now))
            || self
                .dir_terminal
                .changed_at
                .is_some_and(|since| anim::active(since, PATH_GLOW, now))
            || (self.running && (m.progress - self.progress_target()).abs() > 0.001)
            || self.tc_list.testcases.iter().any(|tc| tc.revealing(now))
            || self.status.animating(now);
        if transitioning || self.running {
            Some(anim::FRAME)
        } else if self.busy() {
            Some(anim::SPINNER_FRAME)
        } else if self.active_problem.is_none() && self.tc_list.testcases.is_empty() {
            Some(anim::AMBIENT_FRAME)
        } else {
            None
        }
    }

    fn progress_target(&self) -> f32 {
        let p = self.run_progress;
        if p.total == 0 {
            return 0.0;
        }
        let running = if p.current.is_some_and(|current| current >= p.done) {
            0.5
        } else {
            0.0
        };
        ((p.done as f32 + running) / p.total as f32).clamp(0.0, 1.0)
    }

    pub(in crate::helper) fn open_sheet(&self) -> Option<Sheet> {
        if self.show_help {
            Some(Sheet::Help)
        } else if self.pane_dialog.is_some() {
            Some(Sheet::Pane)
        } else if self.show_changelog {
            Some(Sheet::Changelog)
        } else if self.show_log {
            Some(Sheet::Log)
        } else {
            match self.input_mode {
                InputMode::Config => Some(Sheet::Config),
                InputMode::ConfirmSubmit => Some(Sheet::Submit),
                InputMode::ConfirmDelete => Some(Sheet::Delete),
                InputMode::ConfirmRevert => Some(Sheet::Revert),
                InputMode::Directory if self.dir_terminal.removal().is_some() => {
                    Some(Sheet::Remove)
                }
                InputMode::Directory if self.dir_terminal.listing.is_some() => Some(Sheet::List),
                InputMode::ConfirmQuit => Some(Sheet::Quit),
                _ => None,
            }
        }
    }

    pub fn draw(&mut self, frame: &mut Frame) {
        let now = Instant::now();
        let area = frame.area();
        ui::canvas(frame, area);
        ui::clear_reveals();
        ui::clear_press_areas();
        self.text_regions.clear();

        let frame_layout = frame_layout(self.config_menu.compact);
        let min_height = frame_layout.min_height();
        if area.width < MIN_WIDTH || area.height < min_height {
            let hint = if self.input_mode == InputMode::Config {
                if self.config_menu.on_compact_field() {
                    "←→ switches · Esc closes"
                } else {
                    "Esc closes config"
                }
            } else {
                "q quits"
            };
            draw_too_small(frame, area, min_height, hint);
            self.header_area = Rect::default();
            self.header_text.clear();
            self.header_card = None;
            self.submissions_area = Rect::default();
            self.submissions_scrollbar_area = Rect::default();
            self.submissions_scrollbar_drag = None;
            self.config_menu.clear_clicks();
            self.paint_selection(frame);
            return;
        }

        // Glide the progress rule towards where the run really is.
        if self.running {
            let elapsed = now.saturating_duration_since(self.motion.progress_at);
            self.motion.progress =
                anim::approach(self.motion.progress, self.progress_target(), elapsed);
        }
        self.motion.progress_at = now;

        let submissions = self.submissions.len().min(SUBMISSION_VIEWPORT) as u16;
        let bottom = Bottom {
            actions: (self.active_problem.is_some() || submissions > 0)
                .then(|| self.actions_width()),
            submissions,
        };
        let layout = regions(area, frame_layout, bottom);

        self.draw_header(frame, layout.header, now);
        self.draw_rule(frame, layout.rule, now);
        self.draw_submissions(frame, layout.submissions, stacked(area.width), now);
        self.draw_actions(frame, layout.actions);
        self.draw_body(frame, layout.body, now);

        // Sheets go on top of everything, one at a time.
        let sheet = self.open_sheet();
        if sheet.is_none() {
            self.draw_header_card(frame, now);
        } else {
            self.header_card = None;
        }
        let opened = self.motion.sheet(sheet, now);
        if sheet.is_some() {
            // Only the sheet's own cut text and buttons answer the mouse.
            ui::clear_reveals();
            ui::clear_press_areas();
        }
        // A sheet rises from the console, up to the header at most.
        let stage = Rect {
            y: layout.rule.bottom(),
            height: layout.console.y - layout.rule.bottom(),
            ..area
        };
        let sheet_text = match sheet {
            Some(Sheet::Pane) => self.draw_pane_dialog(frame, stage, opened),
            Some(Sheet::Help) => self.draw_help(frame, stage, opened),
            Some(Sheet::Changelog) => self.draw_changelog(frame, stage, opened),
            Some(Sheet::Log) => self.draw_log(frame, stage, opened, now),
            Some(Sheet::Config) => {
                self.config_menu.draw(frame, stage, opened);
                Rect::default()
            }
            Some(Sheet::Submit) => self.draw_submit_sheet(frame, stage, opened),
            Some(Sheet::Delete) => self.draw_delete_sheet(frame, stage, opened),
            Some(Sheet::Revert) => self.draw_revert_sheet(frame, stage, opened),
            Some(Sheet::Remove) => self.draw_remove_sheet(frame, stage, opened),
            Some(Sheet::List) => self.draw_list_sheet(frame, stage, opened),
            Some(Sheet::Quit) => self.draw_quit_sheet(frame, stage, opened),
            None => Rect::default(),
        };
        self.text_regions.push(sheet_text);

        // The console is drawn last, so the keys that leave a sheet stay
        // readable above its dimmed backdrop.
        frame.render_widget(ratatui::widgets::Clear, layout.console);
        self.draw_console(frame, layout.console, now);

        // A text selection made with the mouse sits on top of everything.
        self.paint_selection(frame);
    }

    fn draw_body(&mut self, frame: &mut Frame, body: Rect, now: Instant) {
        if body.height == 0 {
            return;
        }
        if self.tc_list.testcases.is_empty() && self.active_problem.is_some() {
            // The transcript, under its title row and gap.
            self.text_regions.push(Rect {
                y: body.y + 2,
                height: body.height.saturating_sub(2),
                ..body
            });
            self.draw_session(frame, body, now);
        } else if self.tc_list.testcases.is_empty() {
            self.text_regions.push(body);
            splash::render(frame, body, self.motion.epoch, now, &self.listener);
        } else {
            let focus = match self.input_mode {
                InputMode::Editing => CaseFocus::Edit,
                InputMode::DeleteSelect | InputMode::ConfirmDelete => CaseFocus::Delete,
                _ => CaseFocus::None,
            };
            let look = ListLook {
                running: self.running.then_some(self.run_progress.current),
                only: self.run_progress.only,
                icons: self.input_mode == InputMode::Normal && self.open_sheet().is_none(),
                epoch: self.motion.epoch,
                now,
            };
            // The list runs edge to edge: the focus rail sits in the left
            // gutter, the cards pad themselves on the right, and the
            // scrollbar (when needed) takes the last column of the screen.
            let list = Rect {
                x: body.x.saturating_sub(ui::GUTTER),
                width: body.width + ui::GUTTER * 2,
                ..body
            };
            self.tc_list.draw(frame, list, focus, &look);
        }
    }
}

fn draw_too_small(frame: &mut Frame, area: Rect, min_height: u16, hint: &str) {
    let lines = vec![
        Line::from(Span::styled(
            "terminal too small",
            Style::new().fg(theme::text()).bold(),
        )),
        Line::from(Span::styled(
            format!(
                "zch needs {MIN_WIDTH} × {min_height} · now {} × {}",
                area.width, area.height
            ),
            Style::new().fg(theme::muted()),
        )),
        Line::from(Span::styled(hint, Style::new().fg(theme::faint()))),
    ];
    let height = (lines.len() as u16).min(area.height);
    frame.render_widget(
        Paragraph::new(lines).alignment(Alignment::Center),
        Rect {
            y: area.y + area.height.saturating_sub(height) / 2,
            height,
            ..area
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bottom(submissions: u16) -> Bottom {
        Bottom {
            actions: Some(24),
            submissions,
        }
    }

    const START: Bottom = Bottom {
        actions: None,
        submissions: 0,
    };

    #[test]
    fn the_frame_stacks_header_body_and_footer() {
        let area = Rect::new(0, 0, 100, 30);

        // Full layout: app bar and folder on their own rows, a gap above the
        // console.
        let r = regions(area, FULL, bottom(0));
        assert_eq!(r.header, Rect::new(0, 0, 100, 4));
        assert_eq!(r.rule.y, 4);
        assert_eq!(r.body.y, 6, "one quiet row under the rule");
        assert_eq!(r.console, Rect::new(0, 29, 100, 1));
        assert_eq!(r.actions, Rect::new(2, 27, 96, 1));
        assert_eq!(r.body.bottom(), 26, "one quiet row above the buttons");

        let r = regions(area, FULL, bottom(3));
        assert_eq!(r.actions.y, 27, "the buttons stay");
        assert_eq!(
            r.submissions,
            Rect::new(28, 25, 70, 3),
            "beside the buttons, growing upwards"
        );
        assert_eq!(r.body.bottom(), 24);

        // Compact layout: one-line header, the buttons touch the console.
        let r = regions(area, COMPACT, bottom(0));
        assert_eq!(r.header, Rect::new(0, 0, 100, 2));
        assert_eq!(r.rule.y, 2);
        assert_eq!(r.body.y, 4, "one quiet row under the rule");
        assert_eq!(r.actions.y, 28);
        assert_eq!(r.body.bottom(), 27);

        // Before the first problem there is only the console.
        for layout in [FULL, COMPACT] {
            let r = regions(area, layout, START);
            assert!(r.actions.is_empty() && r.submissions.is_empty());
            assert_eq!(r.body.bottom() + 1, r.console.y, "{layout:?}");
        }
    }

    #[test]
    fn narrow_screens_stack_the_submissions_on_the_buttons() {
        let at = 4 + 29 + 2 + 30;
        assert!(!stacked(at) && stacked(at - 1));
        for layout in [FULL, COMPACT] {
            let r = regions(Rect::new(0, 0, at - 1, 30), layout, bottom(2));
            assert_eq!(r.submissions.bottom(), r.actions.y, "{layout:?}");
            assert_eq!(r.submissions.height, 2);
            assert_eq!(r.submissions.x, r.actions.x);
            assert_eq!(r.submissions.width, r.actions.width);
            assert_eq!(r.body.bottom() + 1, r.submissions.y);
        }
    }

    #[test]
    fn submissions_give_way_before_the_body() {
        for layout in [FULL, COMPACT] {
            for (width, least) in [(100, 1), (60, 0)] {
                let mut last = 4;
                for height in (0..30).rev() {
                    // Header, rule, gap, 4 rows of cases, gap, buttons, pad
                    // and console.
                    if height < layout.header_rows() + 9 + layout.footer_pad {
                        break;
                    }
                    let r = regions(Rect::new(0, 0, width, height), layout, bottom(4));
                    assert!(r.body.height >= 4, "{layout:?}: {r:?}");
                    assert!(r.submissions.height <= last);
                    assert!(
                        r.submissions.height == 4 || r.body.height == 4,
                        "only as many go as have to: {r:?}"
                    );
                    last = r.submissions.height;
                }
                assert_eq!(last, least, "down to the button row");
            }
        }
    }

    #[test]
    fn the_minimum_is_what_the_splash_needs() {
        assert_eq!(FULL.min_height(), 21);
        assert_eq!(COMPACT.min_height(), 19);
        for layout in [FULL, COMPACT] {
            let r = regions(
                Rect::new(0, 0, MIN_WIDTH, layout.min_height()),
                layout,
                START,
            );
            assert!(r.body.height >= splash::MIN_HEIGHT, "{layout:?}: {r:?}");
            assert!(r.body.width + ui::GUTTER * 2 >= splash::MIN_WIDTH);
        }
    }
}
