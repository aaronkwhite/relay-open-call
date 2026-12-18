//! What the interactive view knows and how keys change it. No terminal here,
//! so every behavior can be tested.

use crate::actions;
use crate::data::{Business, Records};
use crate::detect::{scan, Connected};
use crate::draft::Draft;
use crate::ledger::{ledger, Ledger};
use crate::model::Leak;
use crate::state::State;
use ratatui::crossterm::event::KeyCode;
use std::cell::Cell;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    List,
    Detail,
}

pub enum Mode {
    Normal,
    ConfirmApprove,
    DismissReason(String),
    /// Waiting for the draft. The loop draws once, then makes the draft.
    Drafting,
    Draft(Draft),
    Brief,
}

pub struct App {
    pub business: Business,
    pub leaks: Vec<Leak>,
    pub st: State,
    /// What the approvals have brought back. Recounted whenever the state changes.
    pub books: Ledger,
    pub selected: usize,
    pub focus: Focus,
    pub mode: Mode,
    pub quit: bool,
    /// Lines scrolled in the detail pane.
    pub scroll: u16,
    /// Set by the view after each draw, so scrolling stops at the end.
    pub scroll_max: Cell<u16>,
    /// Lines scrolled in the draft body, and how far it can go (set by the view).
    pub draft_scroll: u16,
    pub draft_scroll_max: Cell<u16>,
    /// A short note after an action, with when it was shown.
    pub toast: Option<(String, Instant)>,
}

impl App {
    pub fn new(records: &Records, st: State) -> Self {
        let leaks = scan(records, &Connected { processor: st.is_connected("processor") });
        App {
            business: records.business.clone(),
            books: ledger(records, &leaks, &st),
            leaks,
            st,
            selected: 0,
            focus: Focus::List,
            mode: Mode::Normal,
            quit: false,
            scroll: 0,
            scroll_max: Cell::new(u16::MAX),
            draft_scroll: 0,
            draft_scroll_max: Cell::new(u16::MAX),
            toast: None,
        }
    }

    /// The selected leak. None only when the records have no leaks.
    pub fn leak(&self) -> Option<&Leak> {
        self.leaks.get(self.selected)
    }

    /// Shows a finished draft. Called by the loop after `Mode::Drafting` is drawn.
    pub fn show_draft(&mut self, d: Draft) {
        self.draft_scroll = 0;
        self.mode = Mode::Draft(d);
    }

    /// Handles one key. Returns true when the state changed and must be saved.
    pub fn on_key(&mut self, records: &Records, key: KeyCode) -> bool {
        let changed = self.handle(records, key);
        if changed {
            self.books = ledger(records, &self.leaks, &self.st);
        }
        changed
    }

    fn handle(&mut self, records: &Records, key: KeyCode) -> bool {
        match std::mem::replace(&mut self.mode, Mode::Normal) {
            Mode::Normal => self.normal(records, key),
            Mode::ConfirmApprove => match key {
                KeyCode::Char('y') | KeyCode::Char('Y') => {
                    let Some(l) = self.leak().cloned() else { return false };
                    actions::approve(&mut self.st, &l);
                    self.say("Approved. Nothing was sent.");
                    true
                }
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('q') => false,
                _ => {
                    self.mode = Mode::ConfirmApprove;
                    false
                }
            },
            Mode::DismissReason(mut reason) => match key {
                KeyCode::Esc => false,
                KeyCode::Enter if !reason.trim().is_empty() => {
                    let Some(l) = self.leak().cloned() else { return false };
                    actions::dismiss(&mut self.st, &l, reason.trim());
                    self.say("Dismissed. Logged with your reason.");
                    true
                }
                KeyCode::Char(c) => {
                    reason.push(c);
                    self.mode = Mode::DismissReason(reason);
                    false
                }
                KeyCode::Backspace => {
                    reason.pop();
                    self.mode = Mode::DismissReason(reason);
                    false
                }
                _ => {
                    self.mode = Mode::DismissReason(reason);
                    false
                }
            },
            Mode::Draft(d) => match key {
                KeyCode::Char('a') => {
                    self.mode = Mode::ConfirmApprove;
                    false
                }
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('d') => false,
                _ => {
                    let max = self.draft_scroll_max.get() as i32;
                    let step = match key {
                        KeyCode::Up | KeyCode::Char('k') => -1,
                        KeyCode::Down | KeyCode::Char('j') => 1,
                        KeyCode::PageUp => -10,
                        KeyCode::PageDown => 10,
                        _ => 0,
                    };
                    self.draft_scroll = (self.draft_scroll as i32 + step).clamp(0, max) as u16;
                    self.mode = Mode::Draft(d);
                    false
                }
            },
            Mode::Drafting => {
                self.mode = Mode::Drafting;
                false
            }
            Mode::Brief => match key {
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('b') => false,
                _ => {
                    self.mode = Mode::Brief;
                    false
                }
            },
        }
    }

    fn normal(&mut self, records: &Records, key: KeyCode) -> bool {
        let detail = self.focus == Focus::Detail;
        match key {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Esc if detail => self.focus_list(),
            KeyCode::Esc => self.quit = true,
            KeyCode::Enter | KeyCode::Tab | KeyCode::BackTab if detail => self.focus_list(),
            KeyCode::Enter | KeyCode::Tab | KeyCode::BackTab => self.focus = Focus::Detail,
            KeyCode::Up | KeyCode::Char('k') if detail => self.scroll_by(-1),
            KeyCode::Down | KeyCode::Char('j') if detail => self.scroll_by(1),
            KeyCode::PageUp => self.scroll_by(-10),
            KeyCode::PageDown => self.scroll_by(10),
            KeyCode::Up | KeyCode::Char('k') => self.select(self.selected.saturating_sub(1)),
            KeyCode::Down | KeyCode::Char('j') => self.select(self.selected + 1),
            KeyCode::Char('d' | 'a' | 'x') if self.leak().is_none() => {}
            KeyCode::Char('d') => self.mode = Mode::Drafting,
            KeyCode::Char('a') => self.mode = Mode::ConfirmApprove,
            KeyCode::Char('x') => self.mode = Mode::DismissReason(String::new()),
            KeyCode::Char('b') => self.mode = Mode::Brief,
            KeyCode::Char('c') => return self.connect(records),
            _ => {}
        }
        false
    }

    fn connect(&mut self, records: &Records) -> bool {
        if !actions::connect(&mut self.st, "processor") {
            self.say("Processor already connected.");
            return false;
        }
        let id = self.leak().map(|l| l.id.clone());
        self.leaks = scan(records, &Connected { processor: true });
        self.selected = self.leaks.iter().position(|l| Some(&l.id) == id.as_ref()).unwrap_or(0);
        self.say("Processor connected. Card rate is now confirmed.");
        true
    }

    /// Back to the list, with the detail showing its top again.
    fn focus_list(&mut self) {
        self.focus = Focus::List;
        self.scroll = 0;
    }

    fn select(&mut self, i: usize) {
        let i = i.min(self.leaks.len().saturating_sub(1));
        if i != self.selected {
            self.selected = i;
            self.scroll = 0;
        }
    }

    fn scroll_by(&mut self, n: i32) {
        let v = (self.scroll as i32 + n).clamp(0, self.scroll_max.get() as i32);
        self.scroll = v as u16;
    }

    fn say(&mut self, msg: &str) {
        self.toast = Some((msg.to_string(), Instant::now()));
    }

    /// Clears the toast once it has been up long enough.
    pub fn tick(&mut self, now: Instant) {
        if self.toast.as_ref().is_some_and(|(_, at)| now.duration_since(*at).as_secs() >= 4) {
            self.toast = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Confidence;
    use crate::state::Status;
    use std::path::Path;

    fn records() -> Records {
        Records::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline"), 1).unwrap()
    }

    fn select(app: &mut App, id: &str) {
        app.selected = app.leaks.iter().position(|l| l.id == id).unwrap();
    }

    #[test]
    fn approve_needs_confirm() {
        let r = records();
        let mut app = App::new(&r, State::default());
        select(&mut app, "supplier-creep");
        assert!(!app.on_key(&r, KeyCode::Char('a')));
        assert!(matches!(app.mode, Mode::ConfirmApprove));
        assert_eq!(app.st.status("supplier-creep"), None);
        assert!(app.on_key(&r, KeyCode::Char('y')));
        assert!(matches!(app.mode, Mode::Normal));
        assert_eq!(app.st.status("supplier-creep"), Some(&Status::Approved));
        assert_eq!(app.toast.as_ref().unwrap().0, "Approved. Nothing was sent.");
        assert!((app.books.in_progress - 4_089.08).abs() < 0.005, "the footer recounts: {:?}", app.books);
    }

    #[test]
    fn approve_can_be_cancelled() {
        let r = records();
        let mut app = App::new(&r, State::default());
        app.on_key(&r, KeyCode::Char('a'));
        assert!(!app.on_key(&r, KeyCode::Esc));
        assert!(matches!(app.mode, Mode::Normal));
        assert!(app.st.actions.is_empty());
        assert!(!app.quit);
    }

    #[test]
    fn dismiss_needs_a_reason() {
        let r = records();
        let mut app = App::new(&r, State::default());
        select(&mut app, "duplicate-scheduling");
        app.on_key(&r, KeyCode::Char('x'));
        assert!(!app.on_key(&r, KeyCode::Enter));
        assert!(matches!(&app.mode, Mode::DismissReason(s) if s.is_empty()));
        for c in "dupq".chars() {
            app.on_key(&r, KeyCode::Char(c));
        }
        app.on_key(&r, KeyCode::Backspace);
        assert!(app.on_key(&r, KeyCode::Enter));
        assert!(matches!(app.mode, Mode::Normal));
        assert_eq!(app.st.status("duplicate-scheduling"), Some(&Status::Dismissed));
        assert_eq!(app.st.actions["duplicate-scheduling"].note, "dup");
    }

    #[test]
    fn connect_turns_card_rate_confirmed_and_keeps_selection() {
        let r = records();
        let mut app = App::new(&r, State::default());
        select(&mut app, "card-rate");
        assert_eq!(app.leak().unwrap().confidence, Confidence::WorthALook);
        assert!(app.on_key(&r, KeyCode::Char('c')));
        assert_eq!(app.leak().unwrap().id, "card-rate");
        assert_eq!(app.leak().unwrap().confidence, Confidence::Confirmed);
        assert!(app.st.is_connected("processor"));
        assert!(!app.on_key(&r, KeyCode::Char('c')), "connecting twice changes nothing");
    }

    #[test]
    fn quit_closes_overlay_before_app() {
        let r = records();
        let mut app = App::new(&r, State::default());
        app.on_key(&r, KeyCode::Char('b'));
        assert!(matches!(app.mode, Mode::Brief));
        app.on_key(&r, KeyCode::Char('q'));
        assert!(matches!(app.mode, Mode::Normal));
        assert!(!app.quit);
        app.on_key(&r, KeyCode::Char('q'));
        assert!(app.quit);
    }

    #[test]
    fn arrows_move_the_list_or_scroll_the_detail() {
        let r = records();
        let mut app = App::new(&r, State::default());
        app.on_key(&r, KeyCode::Up);
        assert_eq!(app.selected, 0);
        app.on_key(&r, KeyCode::Down);
        assert_eq!(app.selected, 1);
        app.on_key(&r, KeyCode::Enter);
        assert_eq!(app.focus, Focus::Detail);
        app.scroll_max.set(5);
        app.on_key(&r, KeyCode::Down);
        app.on_key(&r, KeyCode::PageDown);
        assert_eq!((app.selected, app.scroll), (1, 5));
        app.on_key(&r, KeyCode::Esc);
        assert_eq!((app.focus, app.scroll), (Focus::List, 0));
        assert!(!app.quit);
        app.on_key(&r, KeyCode::Down);
        assert_eq!((app.selected, app.scroll), (2, 0));
    }

    #[test]
    fn typing_q_in_a_reason_is_text() {
        let r = records();
        let mut app = App::new(&r, State::default());
        app.on_key(&r, KeyCode::Char('x'));
        app.on_key(&r, KeyCode::Char('q'));
        assert!(matches!(&app.mode, Mode::DismissReason(s) if s == "q"));
        app.on_key(&r, KeyCode::Esc);
        assert!(matches!(app.mode, Mode::Normal));
        assert!(app.st.actions.is_empty());
    }

    #[test]
    fn draft_shows_drafting_first_then_scrolls() {
        let r = records();
        let mut app = App::new(&r, State::default());
        select(&mut app, "supplier-creep");
        assert!(!app.on_key(&r, KeyCode::Char('d')));
        assert!(matches!(app.mode, Mode::Drafting), "d asks for a draft, the loop makes it");
        app.on_key(&r, KeyCode::Char('q'));
        assert!(matches!(app.mode, Mode::Drafting), "keys wait while drafting");
        app.show_draft(crate::draft::template(&r, app.leak().unwrap()));
        assert!(matches!(app.mode, Mode::Draft(_)));
        app.draft_scroll_max.set(3);
        app.on_key(&r, KeyCode::Down);
        app.on_key(&r, KeyCode::PageDown);
        assert_eq!(app.draft_scroll, 3);
        app.on_key(&r, KeyCode::Up);
        assert_eq!(app.draft_scroll, 2);
        app.on_key(&r, KeyCode::Char('a'));
        assert!(matches!(app.mode, Mode::ConfirmApprove));
    }

    #[test]
    fn no_leaks_means_leak_keys_do_nothing() {
        let r = records();
        let mut app = App::new(&r, State::default());
        app.leaks.clear();
        assert!(app.leak().is_none());
        for k in [KeyCode::Down, KeyCode::Up, KeyCode::Enter, KeyCode::Down, KeyCode::Esc] {
            assert!(!app.on_key(&r, k));
        }
        for c in ['d', 'a', 'x'] {
            assert!(!app.on_key(&r, KeyCode::Char(c)));
            assert!(matches!(app.mode, Mode::Normal), "{c}");
        }
        assert!(app.st.actions.is_empty());
    }
}
