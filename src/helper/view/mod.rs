//! Everything zch draws.
//!
//! Full layout (default):
//! ```text
//!   zch  v3.2.0                                      ● E_Prime_Destruction    ┐ header
//!                                                                             │ (surface)
//!   ~ › cp › round912                                                         ┘
//! ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━──────────────────────────────────────────────  progress
//!
//!   01 ▸ accepted                                               4 ms · 3.1 MB
//! ▎ 02 ▾ wrong answer                                           9 ms · 3.0 MB
//!     in 5
//!    exp 10                          │ got 0
//! ▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁
//!   Submissions                                            1 judging · 0 done
//!   ⠹ E_Prime_Destruction   running on test 4                          12 s
//!
//!  NORMAL  1 of 3 failed · 1.24 s           [run]  [submit]  [help]  console
//! ```
//!
//! Compact layout (`compact` on in the config sheet) puts the wordmark, folder
//! path and problem on one header row and drops the blank row under the
//! submissions; the cases keep the same spacing in both.
//! ```text
//!   zch   ~ › cp › round912                          ● E_Prime_Destruction     header
//! ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━──────────────────────────────────────────────  progress
//!   ...
//! ▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁
//!   Submissions                                            1 judging · 0 done
//!   ⠹ E_Prime_Destruction   running on test 4                          12 s
//!  NORMAL  1 of 3 failed · 1.24 s           [run]  [submit]  [help]  console
//! ```
//!
//! One column that only gets narrower. Each layout's minimum size is what
//! the splash needs inside its chrome, so nothing is ever drawn half-clipped;
//! below it a "too small" screen names the minimum of the layout in force.
//!
//! | module    | draws                                                 |
//! |-----------|-------------------------------------------------------|
//! | `chrome`  | header, progress rule, submissions, console           |
//! | `session` | the interactive transcript                            |
//! | `sheets`  | help, messages, submit, delete, quit, the pane viewer |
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

pub(super) use motion::Motion;
use motion::Sheet;

use crate::components::{
    dir_terminal::PATH_GLOW, motion as anim, scrollbar, splash, status::format_elapsed,
    tc_list::ListLook, testcase::CaseFocus, ui,
};

/// The row above the header's content. The one below it holds the rule too.
/// Both are an eighth short of a full row.
const HEADER_PAD: u16 = 1;
/// Blank rows between the progress rule and the body. Below the body there
/// is none: the footer rule sits at the bottom of its own row, so that row
/// already reads as the gap.
const BODY_GAP: u16 = 1;

/// The numbers that differ between the full and compact frame layouts.
/// Only the header and footer change; the body keeps the same spacing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FrameLayout {
    /// The app bar and the gap under it, above the folder row. At 0 the two
    /// share one row.
    pub(super) app_bar_rows: u16,
    /// Blank rows between the submissions, when there are any, and the console.
    pub(super) footer_pad: u16,
}

pub(super) const FULL: FrameLayout = FrameLayout {
    app_bar_rows: 2,
    footer_pad: 1,
};

/// Compact keeps the slim one-line header and drops the blank row under the
/// submissions.
pub(super) const COMPACT: FrameLayout = FrameLayout {
    app_bar_rows: 0,
    footer_pad: 0,
};

pub(super) const fn frame_layout(compact: bool) -> FrameLayout {
    if compact { COMPACT } else { FULL }
}

impl FrameLayout {
    /// Rows the header takes around `path_rows` of folder and command output.
    pub(super) const fn header_rows(self, path_rows: u16) -> u16 {
        HEADER_PAD + self.app_bar_rows + path_rows
    }

    /// The header, rule and gap above the body; rule and console below it.
    const fn chrome_rows(self) -> u16 {
        self.header_rows(1) + BODY_GAP + 3
    }

    /// The smallest terminal height this layout draws without clipping.
    pub(super) const fn min_height(self) -> u16 {
        splash::MIN_HEIGHT + self.chrome_rows()
    }
}

const MIN_WIDTH: u16 = splash::MIN_WIDTH;

/// Where each part of the screen goes this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Regions {
    header: Rect,
    rule: Rect,
    body: Rect,
    footer_rule: Rect,
    submissions: Rect,
    console: Rect,
}

/// The frame's geometry for `layout`: its header around `path_rows` of folder
/// and command output, the progress rule, the body, then `submission_rows`
/// under a labelled rule, `layout.footer_pad` when there are any, and the
/// console on the last row. Submissions give way before the body does.
fn regions(area: Rect, layout: FrameLayout, path_rows: u16, submission_rows: u16) -> Regions {
    let row = |y: u16, height: u16| Rect {
        x: area.x,
        y,
        width: area.width,
        height,
    };
    let header = row(area.y, layout.header_rows(path_rows));
    let rule = row(header.bottom(), 1);
    let body_top = rule.bottom() + BODY_GAP;
    let console = row(area.bottom() - 1, 1);
    // The footer, bottom up: the console, then the rule right above it.
    // Submissions open a block between the two: a title row right under
    // the rule, one row each, and `layout.footer_pad` above the console.
    // Keep at least a few body rows: submission rows give way first, the
    // title stays while any row does.
    // Taken besides them: 4 body rows, the rule, the title row and the
    // footer pad.
    let room = console
        .y
        .saturating_sub(body_top + 4 + 1 + 1 + layout.footer_pad);
    let submission_rows = submission_rows.min(room);
    let (submissions, footer_rule) = if submission_rows > 0 {
        let block = submission_rows + 1;
        let submissions = row(console.y - layout.footer_pad - block, block);
        (submissions, row(submissions.y - 1, 1))
    } else {
        (row(console.y, 0), row(console.y - 1, 1))
    };
    let body = Rect {
        x: area.x + ui::GUTTER,
        y: body_top,
        width: area.width.saturating_sub(ui::GUTTER * 2),
        // Right up to the footer rule's row, which reads as the gap.
        height: footer_rule.y.saturating_sub(body_top),
    };
    Regions {
        header,
        rule,
        body,
        footer_rule,
        submissions,
        console,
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

        let submission_rows = self.submissions.len().min(SUBMISSION_VIEWPORT) as u16;
        let layout = regions(
            area,
            frame_layout,
            self.dir_terminal.input_height(),
            submission_rows,
        );

        self.draw_header(frame, layout.header, now);
        self.draw_rule(frame, layout.rule, now);
        self.draw_footer_rule(frame, layout.footer_rule);
        self.draw_submissions(frame, layout.submissions, now);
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

    #[test]
    fn the_frame_stacks_header_body_and_footer() {
        let area = Rect::new(0, 0, 100, 30);

        // Full layout: app bar and folder on their own rows, a gap under submissions.
        let r = regions(area, FULL, 1, 0);
        assert_eq!(r.header, Rect::new(0, 0, 100, 4));
        assert_eq!(r.rule.y, 4);
        assert_eq!(r.body.y, 6, "one quiet row under the rule");
        assert_eq!(r.console, Rect::new(0, 29, 100, 1));
        assert_eq!(
            r.footer_rule.y, 28,
            "no submissions: the rule sits right on the console"
        );
        assert_eq!(
            r.body.bottom(),
            r.footer_rule.y,
            "the body runs right up to the footer rule's row"
        );

        let r = regions(area, FULL, 1, 2);
        assert_eq!(
            r.submissions,
            Rect::new(0, 25, 100, 3),
            "a title and two rows, above the footer pad"
        );
        assert_eq!(r.footer_rule.y, 24, "the title sits right under the rule");
        assert_eq!(r.submissions.bottom() + 1, r.console.y);

        // Compact layout: one-line header, submissions touching the console.
        let r = regions(area, COMPACT, 1, 0);
        assert_eq!(r.header, Rect::new(0, 0, 100, 2));
        assert_eq!(r.rule.y, 2);
        assert_eq!(r.body.y, 4, "one quiet row under the rule");
        assert_eq!(r.console, Rect::new(0, 29, 100, 1));
        assert_eq!(
            r.footer_rule.y, 28,
            "no submissions: the rule sits right on the console"
        );
        assert_eq!(
            r.body.bottom(),
            r.footer_rule.y,
            "the body runs right up to the footer rule's row"
        );

        let r = regions(area, COMPACT, 1, 2);
        assert_eq!(
            r.submissions,
            Rect::new(0, 26, 100, 3),
            "a title and two rows"
        );
        assert_eq!(r.footer_rule.y, 25, "the title sits right under the rule");
        assert_eq!(r.submissions.bottom(), r.console.y);
    }

    #[test]
    fn the_header_rows_follow_the_layout() {
        let full = regions(Rect::new(0, 0, 60, 30), FULL, 1, 2);
        assert_eq!(full.header.height, 4, "top pad, app bar, gap, folder");
        assert_eq!(full.rule.y, 4, "the rule is in the padding below it");
        assert_eq!(full.body.y, 6, "a blank row above the cases");
        assert_eq!(
            full.body.bottom(),
            full.footer_rule.y,
            "and the rule's own row below"
        );
        assert_eq!(full.footer_rule.bottom(), full.submissions.y);
        assert_eq!(full.submissions.bottom() + 1, full.console.y);

        let compact = regions(Rect::new(0, 0, 60, 30), COMPACT, 1, 2);
        assert_eq!(compact.header.height, 2, "one row and the padding above it");
        assert_eq!(compact.rule.y, 2, "the rule is in the padding below it");
        assert_eq!(compact.body.y, 4, "a blank row above the cases");
        assert_eq!(
            compact.body.bottom(),
            compact.footer_rule.y,
            "and the rule's own row below"
        );
        assert_eq!(compact.footer_rule.bottom(), compact.submissions.y);
        assert_eq!(compact.submissions.bottom(), compact.console.y);

        for layout in [FULL, COMPACT] {
            let tight = regions(Rect::new(0, 0, 60, 14 + layout.app_bar_rows), layout, 3, 4);
            assert!(tight.body.height >= 4, "{layout:?}: {tight:?}");
        }
    }

    #[test]
    fn submissions_give_way_before_the_body() {
        for layout in [FULL, COMPACT] {
            let r = regions(Rect::new(0, 0, 100, 30), layout, 1, 4);
            assert_eq!(r.submissions.height, 5, "a title and four rows");

            let height = 15 + layout.app_bar_rows + layout.footer_pad;
            let tight = regions(Rect::new(0, 0, 100, height), layout, 2, 4);
            assert!(tight.body.height >= 4, "{layout:?}: {tight:?}");
            assert!(tight.submissions.height < 5, "{layout:?}: {tight:?}");
            assert!(
                tight.submissions.height >= 2,
                "{layout:?}: the title stays with a row: {tight:?}"
            );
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
                1,
                0,
            );
            assert!(r.body.height >= splash::MIN_HEIGHT, "{layout:?}: {r:?}");
            assert!(r.body.width + ui::GUTTER * 2 >= splash::MIN_WIDTH);
        }
    }
}
