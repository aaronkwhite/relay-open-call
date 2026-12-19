//! What the interactive view knows and how keys change it. No terminal here,
//! so every behavior can be tested.

use crate::actions;
use crate::cards::{self, Alert, Email};
use crate::data::{Business, Records};
use crate::detect::{scan, Connected};
use crate::draft::Draft;
use crate::ledger::{arrivals, ledger, Ledger};
use crate::model::Leak;
use crate::state::{AlertAction, State, Status};
use ratatui::crossterm::event::KeyCode;
use std::cell::Cell;
use std::time::{Duration, Instant};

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
    /// The Monday email, as it read when it was opened.
    Email(Box<Email>),
    /// Every action on record, as a timeline.
    Log,
}

/// Frames the alert waits after launch, so the screen is seen before it arrives.
pub const ALERT_WAIT: usize = 12;
/// Columns of the alert still past its resting place, frame by frame: quick, then settling.
pub const SLIDE: [u16; 7] = [40, 26, 16, 9, 4, 1, 0];
/// How long each frame of the slide stays on screen.
pub const FRAME: Duration = Duration::from_millis(40);
/// The frame the alert rests on.
const RESTED: usize = ALERT_WAIT + SLIDE.len() - 1;

pub struct App {
    pub business: Business,
    pub leaks: Vec<Leak>,
    pub st: State,
    /// What the approvals have brought back. Recounted whenever the state changes.
    pub books: Ledger,
    /// The bill alert, when one is live. Recounted with the books.
    pub alert: Option<Alert>,
    /// Closed with esc. Only for this session: it comes back next launch if still live.
    pub alert_closed: bool,
    /// Frames since the view opened, for the alert's slide. See `alert_offset`.
    pub slide: usize,
    next_frame: Instant,
    /// Set by `n`. The loop loads the next week's records and calls `next_week`.
    pub wants_next_week: bool,
    pub selected: usize,
    pub focus: Focus,
    pub mode: Mode,
    pub quit: bool,
    /// Lines scrolled in the detail pane.
    pub scroll: u16,
    /// Set by the view after each draw, so scrolling stops at the end.
    pub scroll_max: Cell<u16>,
    /// Lines scrolled in the open overlay (draft, email or log), and how far it can go
    /// (set by the view).
    pub overlay_scroll: u16,
    pub overlay_scroll_max: Cell<u16>,
    /// A short note after an action, with when it was shown.
    pub toast: Option<(String, Instant)>,
    /// How long a toast stays up. The story scales it with its pace.
    pub toast_life: Duration,
    /// Only `leeks demo` sets this: what the story draws on top of the view.
    pub show: Option<super::story::Show>,
}

impl App {
    /// The alert, if live, starts at rest. Call `start_slide(true)` to slide it in.
    pub fn new(records: &Records, st: State) -> Self {
        let leaks = scan(records, &Connected { processor: st.is_connected("processor") });
        App {
            business: records.business.clone(),
            books: ledger(records, &leaks, &st),
            alert: cards::alert(records, &leaks, &st),
            alert_closed: false,
            slide: RESTED,
            next_frame: Instant::now(),
            wants_next_week: false,
            leaks,
            st,
            selected: 0,
            focus: Focus::List,
            mode: Mode::Normal,
            quit: false,
            scroll: 0,
            scroll_max: Cell::new(u16::MAX),
            overlay_scroll: 0,
            overlay_scroll_max: Cell::new(u16::MAX),
            toast: None,
            toast_life: Duration::from_secs(4),
            show: None,
        }
    }

    /// The selected leak. None only when the records have no leaks.
    pub fn leak(&self) -> Option<&Leak> {
        self.leaks.get(self.selected)
    }

    /// Shows a finished draft. Called by the loop after `Mode::Drafting` is drawn.
    pub fn show_draft(&mut self, d: Draft) {
        self.overlay_scroll = 0;
        self.mode = Mode::Draft(d);
    }

    /// With `motion`, the alert waits a moment, then slides in over a few frames.
    /// Without it (LEAKS_FAST, or no terminal), it is simply there.
    pub fn start_slide(&mut self, motion: bool) {
        self.slide = if motion { 0 } else { RESTED };
    }

    /// True while the alert is still on its way in.
    pub fn sliding(&self) -> bool {
        self.alert.is_some() && !self.alert_closed && self.slide < RESTED
    }

    /// One frame of the slide.
    pub fn step_slide(&mut self) {
        if self.sliding() {
            self.slide += 1;
        }
    }

    /// Columns the alert sits right of its resting place: 0 once it has arrived.
    /// None when there's no alert to draw: none live, closed, or not arrived yet.
    pub fn alert_offset(&self) -> Option<u16> {
        if self.alert.is_none() || self.alert_closed || self.slide < ALERT_WAIT {
            return None;
        }
        Some(SLIDE[(self.slide - ALERT_WAIT).min(SLIDE.len() - 1)])
    }

    /// The alert is on screen and answers its keys. Never over another overlay.
    pub fn alert_showing(&self) -> bool {
        matches!(self.mode, Mode::Normal) && self.alert_offset().is_some()
    }

    /// Handles one key. Returns true when the state changed and must be saved.
    pub fn on_key(&mut self, records: &Records, key: KeyCode) -> bool {
        let changed = self.handle(records, key);
        if changed {
            self.recount(records);
        }
        changed
    }

    fn recount(&mut self, records: &Records) {
        self.books = ledger(records, &self.leaks, &self.st);
        self.alert = cards::alert(records, &self.leaks, &self.st);
    }

    /// Moves to the second week. `before` is the week on screen, `after` the next one's
    /// records. Keeps the selected leak when it's still there and says what came in.
    /// Returns true when the state changed and must be saved.
    pub fn next_week(&mut self, before: &Records, after: &Records) -> bool {
        if !actions::next_week(&mut self.st) {
            self.say("It's already week two.");
            return false;
        }
        let id = self.leak().map(|l| l.id.clone());
        self.leaks = scan(after, &Connected { processor: self.st.is_connected("processor") });
        self.keep_order();
        self.selected = self.leaks.iter().position(|l| Some(&l.id) == id.as_ref()).unwrap_or(0);
        self.scroll = 0;
        self.business = after.business.clone();
        self.recount(after);
        let arrived = arrivals(after, before.business.as_of);
        if arrived.is_empty() {
            self.say("Nothing new came in.");
        } else {
            self.say(&arrived.join(" "));
        }
        true
    }

    fn handle(&mut self, records: &Records, key: KeyCode) -> bool {
        match std::mem::replace(&mut self.mode, Mode::Normal) {
            Mode::Normal => self.normal(records, key),
            Mode::ConfirmApprove => match key {
                KeyCode::Char('y') | KeyCode::Char('Y') => {
                    let Some(l) = self.leak().cloned() else { return false };
                    actions::approve(&mut self.st, &l, &records.business);
                    self.say(&actions::sent_line(&records.business, &l));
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
                    self.ask_to_approve();
                    false
                }
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('d') => false,
                _ => {
                    self.scroll_overlay(key);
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
            Mode::Email(e) => match key {
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('e') => false,
                _ => {
                    self.scroll_overlay(key);
                    self.mode = Mode::Email(e);
                    false
                }
            },
            Mode::Log => match key {
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('l') => false,
                _ => {
                    self.scroll_overlay(key);
                    self.mode = Mode::Log;
                    false
                }
            },
        }
    }

    fn normal(&mut self, records: &Records, key: KeyCode) -> bool {
        if self.alert_showing() {
            match key {
                KeyCode::Char('h') => return self.answer_alert(AlertAction::Held),
                KeyCode::Char('p') => return self.answer_alert(AlertAction::Paid),
                KeyCode::Char('w') => {
                    self.why();
                    return false;
                }
                KeyCode::Esc => {
                    self.alert_closed = true;
                    return false;
                }
                _ => {}
            }
        }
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
            KeyCode::Char('a') => self.ask_to_approve(),
            KeyCode::Char('x') => self.mode = Mode::DismissReason(String::new()),
            KeyCode::Char('b') => self.mode = Mode::Brief,
            KeyCode::Char('e') => {
                self.overlay_scroll = 0;
                self.mode = Mode::Email(Box::new(Email::build(records, &self.leaks, &self.st)));
            }
            KeyCode::Char('l') => {
                // Opens at the newest events; the view stops it at the end.
                self.overlay_scroll = u16::MAX;
                self.mode = Mode::Log;
            }
            KeyCode::Char('n') if self.st.week >= 2 => self.say("It's already week two."),
            KeyCode::Char('n') => self.wants_next_week = true,
            KeyCode::Char('c') => return self.connect(records),
            _ => {}
        }
        false
    }

    /// Asks to confirm the approval. An approved leak says when it was approved instead,
    /// since approving again would change nothing.
    fn ask_to_approve(&mut self) {
        let Some(l) = self.leak() else { return };
        match self.st.actions.get(&l.id) {
            Some(a) if a.status == Status::Approved => {
                let said = crate::ui::already_approved(l, self.st.week_date(self.business.as_of, a.week));
                self.say(&said);
            }
            _ => self.mode = Mode::ConfirmApprove,
        }
    }

    /// Holds or pays the bill the alert is about. The alert goes once it's answered.
    /// Says the same line `leeks alert --hold` or `--pay` prints.
    fn answer_alert(&mut self, act: AlertAction) -> bool {
        let Some(a) = self.alert.clone() else { return false };
        actions::alert(&mut self.st, &a, act);
        self.say(&match act {
            AlertAction::Held => a.held(),
            AlertAction::Paid => a.paid(),
        });
        true
    }

    /// The finding behind the alert, open in the detail pane. The alert stays, so it can
    /// still be answered after reading why.
    fn why(&mut self) {
        let Some(i) = self.alert.as_ref().and_then(|a| self.leaks.iter().position(|l| l.id == a.leak_id)) else { return };
        self.selected = i;
        self.focus = Focus::Detail;
        self.scroll = 0;
    }

    fn connect(&mut self, records: &Records) -> bool {
        if !actions::connect(&mut self.st, "processor") {
            self.say("Processor already connected.");
            return false;
        }
        let id = self.leak().map(|l| l.id.clone());
        self.leaks = scan(records, &Connected { processor: true });
        self.keep_order();
        self.selected = self.leaks.iter().position(|l| Some(&l.id) == id.as_ref()).unwrap_or(0);
        self.say("Processor connected. Card rate is now confirmed.");
        true
    }

    /// In the story the list keeps the order it was first shown in, so a row never
    /// changes its number on screen. `leeks ui` re-ranks after every rescan.
    fn keep_order(&mut self) {
        let Some(order) = self.show.as_ref().map(|s| &s.order).filter(|o| !o.is_empty()) else { return };
        let at = |id: &str| order.iter().position(|o| o == id).unwrap_or(usize::MAX);
        self.leaks.sort_by_key(|l| at(&l.id));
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

    fn scroll_overlay(&mut self, key: KeyCode) {
        let step = match key {
            KeyCode::Up | KeyCode::Char('k') => -1,
            KeyCode::Down | KeyCode::Char('j') => 1,
            KeyCode::PageUp => -10,
            KeyCode::PageDown => 10,
            _ => 0,
        };
        let max = self.overlay_scroll_max.get();
        let now = self.overlay_scroll.min(max) as i32;
        self.overlay_scroll = (now + step).clamp(0, max as i32) as u16;
    }

    fn say(&mut self, msg: &str) {
        self.toast = Some((msg.to_string(), Instant::now()));
    }

    /// Clears the toast once it has been up long enough, and moves the alert's slide on
    /// a frame when one is due.
    pub fn tick(&mut self, now: Instant) {
        if self.toast.as_ref().is_some_and(|(_, at)| now.duration_since(*at) >= self.toast_life) {
            self.toast = None;
        }
        if self.sliding() && now >= self.next_frame {
            self.step_slide();
            self.next_frame = now + FRAME;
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
        assert_eq!(
            app.toast.as_ref().unwrap().0,
            "Sent from dan@ridgelineplumbing.com (simulated). Waiting on Metro Supply."
        );
        assert!((app.books.in_progress - 3_996.44).abs() < 0.005, "the footer recounts: {:?}", app.books);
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
    fn a_on_an_approved_leak_says_when_and_skips_the_confirm() {
        let r = records();
        let mut app = App::new(&r, approved_both(&r));
        select(&mut app, "supplier-creep");
        let before = app.st.log.len();
        assert!(!app.on_key(&r, KeyCode::Char('a')));
        assert!(matches!(app.mode, Mode::Normal), "no confirm");
        assert_eq!(app.toast.as_ref().unwrap().0, "Already approved in the week of Nov 30. Waiting on Metro Supply.");
        assert_eq!(app.st.log.len(), before);
        // From the draft overlay too.
        app.mode = Mode::Draft(crate::draft::template(&r, app.leak().unwrap()));
        assert!(!app.on_key(&r, KeyCode::Char('a')));
        assert!(matches!(app.mode, Mode::Normal));
        assert_eq!(app.st.log.len(), before);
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
        // Esc would close the alert first; this test is about the panes.
        app.alert_closed = true;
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
        app.overlay_scroll_max.set(3);
        app.on_key(&r, KeyCode::Down);
        app.on_key(&r, KeyCode::PageDown);
        assert_eq!(app.overlay_scroll, 3);
        app.on_key(&r, KeyCode::Up);
        assert_eq!(app.overlay_scroll, 2);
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

    /// Week one with overdue and supplier creep approved, the way the demo has it.
    fn approved_both(r: &Records) -> State {
        let mut st = State::default();
        let leaks = scan(r, &Connected::default());
        for id in ["overdue", "supplier-creep"] {
            actions::approve(&mut st, leaks.iter().find(|l| l.id == id).unwrap(), &r.business);
        }
        st
    }

    fn week_two() -> Records {
        Records::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline"), 2).unwrap()
    }

    #[test]
    fn e_opens_the_email_and_esc_or_e_closes_it() {
        let r = records();
        let mut app = App::new(&r, State::default());
        app.alert_closed = true;
        for close in [KeyCode::Esc, KeyCode::Char('e'), KeyCode::Char('q')] {
            assert!(!app.on_key(&r, KeyCode::Char('e')));
            let Mode::Email(e) = &app.mode else { panic!("e opens the email") };
            assert_eq!(e.subject, "$18,096 to collect, $6,780 a year to stop");
            app.overlay_scroll_max.set(2);
            for _ in 0..3 {
                app.on_key(&r, KeyCode::Down);
            }
            assert_eq!(app.overlay_scroll, 2, "scrolls to the end and stops");
            app.on_key(&r, close);
            assert!(matches!(app.mode, Mode::Normal), "{close:?}");
            assert!(!app.quit);
        }
        assert!(app.st.actions.is_empty() && app.st.log.is_empty(), "looking changes nothing");
    }

    #[test]
    fn l_opens_the_log_and_esc_or_l_closes_it() {
        let r = records();
        let mut app = App::new(&r, State::default());
        for close in [KeyCode::Esc, KeyCode::Char('l'), KeyCode::Char('q')] {
            assert!(!app.on_key(&r, KeyCode::Char('l')));
            assert!(matches!(app.mode, Mode::Log));
            app.overlay_scroll_max.set(4);
            app.on_key(&r, KeyCode::Up);
            assert_eq!(app.overlay_scroll, 3, "opens at the newest, one up from the end");
            app.on_key(&r, close);
            assert!(matches!(app.mode, Mode::Normal), "{close:?}");
            assert!(!app.quit && !app.alert_closed, "{close:?} closes the log, not the alert");
        }
    }

    #[test]
    fn n_moves_to_week_two_keeping_the_selection_and_says_what_came_in() {
        let one = records();
        let two = week_two();
        let mut app = App::new(&one, approved_both(&one));
        select(&mut app, "card-rate");
        assert!(!app.on_key(&one, KeyCode::Char('n')), "the loop loads the records, then saves");
        assert!(app.wants_next_week);
        assert!(app.next_week(&one, &two));
        assert_eq!(app.st.week, 2);
        assert_eq!(app.leak().unwrap().id, "card-rate");
        assert_eq!(app.business.as_of, two.business.as_of);
        assert_eq!(
            app.toast.as_ref().unwrap().0,
            "Greenleaf Apartments paid $6,200. Metro Supply credited $3,996."
        );
        assert!((app.books.recovered - 10_196.44).abs() < 0.005, "{:?}", app.books);
        assert!((app.books.in_progress - 7_900.0).abs() < 0.005, "{:?}", app.books);
        assert_eq!(app.alert, None, "B-1802 paid before week two");
        app.wants_next_week = false;
        assert!(!app.on_key(&two, KeyCode::Char('n')));
        assert!(!app.wants_next_week);
        assert_eq!(app.toast.as_ref().unwrap().0, "It's already week two.");
        assert!(!app.next_week(&two, &two), "a second move changes nothing");
    }

    #[test]
    fn next_week_keeps_every_leak_that_is_still_there() {
        let one = records();
        let two = week_two();
        let ids: Vec<String> = App::new(&one, State::default()).leaks.iter().map(|l| l.id.clone()).collect();
        let after: Vec<String> = scan(&two, &Connected::default()).iter().map(|l| l.id.clone()).collect();
        for id in &ids {
            let mut app = App::new(&one, State::default());
            select(&mut app, id);
            app.next_week(&one, &two);
            let want = if after.contains(id) { id.as_str() } else { after[0].as_str() };
            assert_eq!(app.leak().unwrap().id, want);
        }
    }

    #[test]
    fn alert_shows_only_when_live() {
        let r = records();
        let app = App::new(&r, State::default());
        assert_eq!(app.alert.as_ref().map(|a| a.bill.as_str()), Some("B-1802"));
        assert!(app.alert_showing());
        let mut held = State::default();
        actions::alert(&mut held, app.alert.as_ref().unwrap(), AlertAction::Held);
        assert!(App::new(&r, held).alert.is_none());
        let mut gone = State::default();
        let leaks = scan(&r, &Connected::default());
        actions::dismiss(&mut gone, leaks.iter().find(|l| l.id == "supplier-creep").unwrap(), "Fine.");
        let app = App::new(&r, gone);
        assert!(app.alert.is_none() && !app.alert_showing() && app.alert_offset().is_none());
        let mut st = State::default();
        actions::next_week(&mut st);
        assert!(App::new(&week_two(), st).alert.is_none());
    }

    #[test]
    fn alert_waits_then_slides_in_and_rests() {
        let r = records();
        let mut app = App::new(&r, State::default());
        assert_eq!(app.alert_offset(), Some(0), "at rest without motion");
        assert!(!app.sliding());
        app.start_slide(true);
        let mut seen = Vec::new();
        for _ in 0..40 {
            seen.push(app.alert_offset());
            app.step_slide();
        }
        assert!(seen[..ALERT_WAIT].iter().all(Option::is_none), "{seen:?}");
        let offsets: Vec<u16> = seen[ALERT_WAIT..].iter().map(|o| o.unwrap()).collect();
        assert!(offsets.windows(2).all(|w| w[1] <= w[0]), "only moves left: {offsets:?}");
        assert!(offsets[0] > 20 && offsets[1] < offsets[0], "starts mostly off the edge: {offsets:?}");
        assert_eq!(*offsets.last().unwrap(), 0);
        assert!(!app.sliding());
        assert_eq!(seen.iter().filter(|o| matches!(o, Some(1..))).count(), SLIDE.len() - 1, "a few frames");
        // LEAKS_FAST: no slide, it's just there.
        app.start_slide(false);
        assert_eq!(app.alert_offset(), Some(0));
        assert!(!app.sliding());
    }

    #[test]
    fn tick_moves_the_slide_a_frame_at_a_time() {
        let r = records();
        let mut app = App::new(&r, State::default());
        app.start_slide(true);
        let t = Instant::now();
        app.tick(t);
        app.tick(t);
        assert_eq!(app.slide, 1, "one frame per FRAME, however often it ticks");
        app.tick(t + FRAME);
        assert_eq!(app.slide, 2);
    }

    #[test]
    fn keys_wait_until_the_alert_arrives() {
        let r = records();
        let mut app = App::new(&r, State::default());
        app.start_slide(true);
        assert!(!app.alert_showing());
        assert!(!app.on_key(&r, KeyCode::Char('h')));
        assert!(app.st.alerts.is_empty());
        app.slide = ALERT_WAIT;
        assert!(app.alert_showing(), "it answers while still sliding");
    }

    #[test]
    fn h_holds_the_bill_and_saves() {
        let r = records();
        let mut app = App::new(&r, State::default());
        assert!(app.on_key(&r, KeyCode::Char('h')), "changed, so the loop saves");
        assert_eq!(app.st.alerts.get("B-1802"), Some(&AlertAction::Held));
        assert_eq!(app.st.log.last().unwrap().kind, crate::state::EventKind::Held);
        assert_eq!(app.st.log.last().unwrap().title, "Metro Supply bill B-1802, $202 over quote");
        assert_eq!(app.toast.as_ref().unwrap().0, "Held B-1802 (simulated). It won't pay Friday. Waiting on Metro Supply.");
        assert!(app.alert.is_none() && !app.alert_showing());
        assert!(!app.on_key(&r, KeyCode::Char('h')), "nothing left to hold");
        let dir = std::env::temp_dir().join(format!("leaks-tui-hold-{}", std::process::id()));
        app.st.save(&dir).unwrap();
        let back = State::load(&dir).unwrap();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(back.alerts.get("B-1802"), Some(&AlertAction::Held));
        assert!(App::new(&r, back).alert.is_none(), "held stays held next launch");
    }

    #[test]
    fn p_lets_the_bill_pay() {
        let r = records();
        let mut app = App::new(&r, State::default());
        assert!(app.on_key(&r, KeyCode::Char('p')));
        assert_eq!(app.st.alerts.get("B-1802"), Some(&AlertAction::Paid));
        assert_eq!(app.st.log.last().unwrap().kind, crate::state::EventKind::Paid);
        assert_eq!(app.st.log.last().unwrap().title, "Metro Supply bill B-1802, $202 over quote");
        assert_eq!(app.toast.as_ref().unwrap().0, "B-1802 pays Friday as planned (simulated). The Metro Supply overcharge stays on your list.");
        assert!(app.alert.is_none());
        assert_eq!(app.st.status("supplier-creep"), None, "the leak stays open");
    }

    #[test]
    fn w_opens_the_finding_behind_the_alert() {
        let r = records();
        let mut app = App::new(&r, State::default());
        select(&mut app, "card-rate");
        app.scroll = 3;
        assert!(!app.on_key(&r, KeyCode::Char('w')));
        assert_eq!(app.leak().unwrap().id, "supplier-creep");
        assert_eq!((app.focus, app.scroll), (Focus::Detail, 0));
        assert!(app.alert_showing(), "still there to hold or pay");
        assert!(app.st.alerts.is_empty() && app.st.log.is_empty());
    }

    #[test]
    fn esc_closes_the_alert_for_this_session_only() {
        let r = records();
        let mut app = App::new(&r, State::default());
        assert!(!app.on_key(&r, KeyCode::Esc));
        assert!(app.alert_closed && !app.alert_showing() && !app.quit);
        assert!(app.st.alerts.is_empty(), "closing isn't an answer");
        assert!(!app.on_key(&r, KeyCode::Char('h')), "h does nothing once it's closed");
        assert!(app.st.alerts.is_empty());
        app.on_key(&r, KeyCode::Esc);
        assert!(app.quit, "the next esc quits as before");
        assert!(App::new(&r, app.st.clone()).alert_showing(), "it comes back next launch");
    }

    #[test]
    fn alert_keys_never_reach_past_another_overlay() {
        let r = records();
        let mut app = App::new(&r, State::default());
        app.on_key(&r, KeyCode::Char('x'));
        for c in "hpw".chars() {
            app.on_key(&r, KeyCode::Char(c));
        }
        assert!(matches!(&app.mode, Mode::DismissReason(s) if s == "hpw"));
        app.on_key(&r, KeyCode::Esc);
        for open in ['b', 'e', 'l'] {
            app.on_key(&r, KeyCode::Char(open));
            assert!(!app.alert_showing(), "{open}");
            for c in ['h', 'p', 'w'] {
                assert!(!app.on_key(&r, KeyCode::Char(c)), "{open} {c}");
            }
            app.on_key(&r, KeyCode::Esc);
            assert!(matches!(app.mode, Mode::Normal), "{open}");
        }
        assert!(app.st.alerts.is_empty() && app.st.log.is_empty());
        assert!(!app.alert_closed && app.alert_showing(), "esc closed the overlays, not the alert");
        assert_eq!(app.focus, Focus::List, "w didn't move the selection behind an overlay");
    }
}
