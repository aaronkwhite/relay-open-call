//! `leeks demo`: the full-screen view playing the story by itself, for a screen
//! recording with a voiceover. The script is plain data. The player presses its keys
//! through the same `App::on_key` an owner's keys go through, so every figure on screen
//! is the live one. All it adds is what a recording needs: a chapter chip, the key just
//! pressed, captions, the title and end cards, the draft typing itself out, and the
//! count-up when the money comes back. The state is reset before, after, on error and
//! on quit.

use super::app::{App, Mode};
use super::{settle, view, Drafter};
use crate::data::Records;
use crate::state::State;
use anyhow::Result;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// One step of the story. Times are at pace 1.
#[derive(Debug, Clone, Copy)]
pub enum Step {
    /// Hold for this many milliseconds.
    Wait(u64),
    /// Press a key, showing a chip with its name and what it does.
    Key(KeyCode, &'static str, &'static str),
    /// Press a key this many times, this many milliseconds apart, a chip each time.
    Keys(KeyCode, u16, u64, &'static str, &'static str),
    /// Move the list to this leak with the arrow keys, a press at a time.
    Select(&'static str),
    /// The day and time in the top bar.
    Chapter(&'static str),
    /// The caption bar's line, shown only with `--captions`.
    Caption(Option<&'static str>),
    /// A centered card over the view, fading in. The first line is its title.
    Card(&'static [&'static str]),
    /// The card fades out.
    CardOff,
    /// Waits for the draft to open, then types its body out and checks each figure.
    Reveal,
    /// Types the dismiss reason, a key at a time.
    TypeReason(&'static str),
    /// The bill alert slides in, as it does when the view opens.
    Alert,
    /// The big "Recovered so far" counts up from $0, and the footer with it.
    CountUp,
    /// The count-up closes.
    CountOff,
}

use Step::*;

/// The cold open's second line comes from the records; a test keeps them in step.
pub const TITLE: &[&str] =
    &["Ridgeline Plumbing", "Six people, about $990K a year.", "Dan knows what he earns. He doesn't know what he's losing."];

pub const END: &[&str] =
    &["Every number came from the records.", "Nothing was sent. In the product, Dan's email would.", "Demo data is fictional."];

pub const MONDAY: &str = "Monday 7:02 AM";
pub const WEDNESDAY: &str = "Wednesday 2:15 PM";
pub const NEXT_MONDAY: &str = "Next Monday 7:02 AM";

/// The story, in order: a cold open, then seven steps from Monday to the next Monday.
pub const SCRIPT: &[Step] = &[
    // 0. Cold open.
    Wait(1200),
    Card(TITLE),
    Wait(7500),
    CardOff,
    Wait(1000),
    // 1. Monday's email.
    Chapter(MONDAY),
    Caption(Some("Monday morning. Three things worth Dan's time.")),
    Wait(2000),
    Key(KeyCode::Char('e'), "e", "email"),
    Wait(13000),
    Key(KeyCode::Esc, "esc", "close"),
    Wait(1500),
    // 2. Why Metro.
    Caption(Some("Why Metro? It bills 11% over a quote that is still good.")),
    Key(KeyCode::Down, "↓", "next"),
    Wait(9000),
    Key(KeyCode::Enter, "enter", "open"),
    Wait(1200),
    Keys(KeyCode::Down, 13, 260, "↓", "scroll"),
    Wait(6500),
    Keys(KeyCode::Down, 18, 260, "↓", "scroll"),
    Wait(7000),
    Key(KeyCode::Esc, "esc", "back to the list"),
    Wait(1500),
    // 3. Approve the two fixes.
    Caption(Some("Dan approves the reminders and the note to Metro. Nothing goes out without him.")),
    Key(KeyCode::Up, "↑", "previous"),
    Wait(1500),
    Key(KeyCode::Char('d'), "d", "draft"),
    Reveal,
    Wait(4500),
    Key(KeyCode::Char('a'), "a", "approve"),
    Wait(1800),
    Key(KeyCode::Char('y'), "y", "yes"),
    Wait(3500),
    Key(KeyCode::Down, "↓", "next"),
    Wait(1500),
    Key(KeyCode::Char('d'), "d", "draft"),
    Reveal,
    Wait(4500),
    Key(KeyCode::Char('a'), "a", "approve"),
    Wait(1800),
    Key(KeyCode::Char('y'), "y", "yes"),
    Wait(5000),
    // 4. Not sure, and wrong.
    Caption(Some("It says what it isn't sure of, and Dan can say it's wrong.")),
    Select("card-rate"),
    Wait(3500),
    Key(KeyCode::Char('c'), "c", "connect the processor"),
    Wait(4500),
    Select("duplicate-scheduling"),
    Wait(2000),
    Key(KeyCode::Char('x'), "x", "dismiss"),
    Wait(1200),
    TypeReason("We use both on purpose."),
    Wait(900),
    Key(KeyCode::Enter, "enter", "save"),
    Wait(3500),
    Select("supplier-creep"),
    Wait(1500),
    // 5. Midweek alert.
    Chapter(WEDNESDAY),
    Caption(Some("Midweek, the next Metro bill is about to pay too much.")),
    Wait(1500),
    Alert,
    Wait(6500),
    Key(KeyCode::Char('h'), "h", "hold and ask for credit"),
    Wait(4000),
    // 6. Next Monday.
    Chapter(NEXT_MONDAY),
    Caption(Some("A week later, the money starts coming back.")),
    Wait(1800),
    Key(KeyCode::Char('n'), "n", "next week"),
    Wait(700),
    CountUp,
    Wait(4000),
    CountOff,
    Wait(2500),
    Key(KeyCode::Char('e'), "e", "email"),
    Wait(11000),
    Key(KeyCode::Esc, "esc", "close"),
    Wait(1200),
    // 7. The record.
    Caption(Some("Every action, on the record.")),
    Key(KeyCode::Char('l'), "l", "log"),
    Wait(5500),
    Keys(KeyCode::Up, 4, 300, "↑", "scroll"),
    Wait(5000),
    Key(KeyCode::Esc, "esc", "close"),
    Wait(1200),
    Caption(None),
    Card(END),
    Wait(5500),
    CardOff,
    Wait(600),
];

/// How long a toast stays up, at pace 1, as in `leeks ui`.
const TOAST_MS: u64 = 4000;
/// How long a key's chip stays up.
const CHIP_MS: u64 = 1200;
/// Each word of a draft, then each checked figure.
const WORD_MS: u64 = 40;
const CHECK_MS: u64 = 220;
/// The "Drafting..." box stays this long before the draft opens.
const DRAFTING_MS: u64 = 600;
/// Each key of the dismiss reason.
const TYPE_MS: u64 = 75;
/// A press of the arrow keys while moving to a leak.
const SELECT_MS: u64 = 550;
/// Each step of a card's fade.
const FADE_MS: u64 = 90;
/// The count-up, start to finish.
const COUNT_MS: u64 = 2600;

/// What the story shows on top of the view. Only `leeks demo` sets it.
#[derive(Debug, Clone, Default)]
pub struct Show {
    /// `--captions`: draw the caption bar.
    pub captions: bool,
    pub chapter: Option<&'static str>,
    pub caption: Option<&'static str>,
    /// The key just pressed and what it does.
    pub chip: Option<(&'static str, &'static str)>,
    /// A centered card and how far it has faded in: 1 to `FADED`.
    pub card: Option<(&'static [&'static str], u8)>,
    /// How much of the open draft is shown. None shows it all.
    pub reveal: Option<Reveal>,
    /// The recovered figure while it counts up. None when the count-up is closed.
    pub count: Option<f64>,
    /// The leaks' order when the story began. The list keeps it throughout.
    pub order: Vec<String>,
    /// Words of the draft body that fit on screen, set by the view. Typing stops
    /// there and the rest appears at once, since it is out of sight.
    pub room: std::cell::Cell<usize>,
}

/// Words of the draft's body on screen, then checked figures lit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reveal {
    pub words: usize,
    pub lit: usize,
}

/// A card fully faded in.
pub const FADED: u8 = 3;

/// What the player is in the middle of. Each finishes before the next step starts.
enum Anim {
    Keys { key: KeyCode, left: u16, every: u64, chip: (&'static str, &'static str), next: Instant },
    Select { id: &'static str, next: Instant },
    Type { text: &'static str, i: usize, next: Instant },
    Reveal { start: Option<Instant> },
    Slide,
    Count { start: Instant, total: f64 },
    Fade { start: Instant, out: bool },
}

/// What the story plays against: this week's records, the data folder the state is
/// saved in, and the drafter.
pub struct World {
    pub records: Records,
    pub data: PathBuf,
    pub write: Drafter,
}

/// Plays the script against an App on a clock.
pub struct Player {
    pace: f64,
    at: usize,
    /// When the next step may start.
    due: Instant,
    anim: Option<Anim>,
    chip_until: Instant,
    /// The "Drafting..." box stays until then.
    pub drafting_until: Instant,
    /// Steps from here on wait. For tests that look at the screen partway.
    stop: usize,
}

impl Player {
    pub fn new(pace: f64, now: Instant) -> Self {
        let pace = if pace.is_finite() && pace > 0.0 { pace } else { 0.0 };
        Player { pace, at: 0, due: now, anim: None, chip_until: now, drafting_until: now, stop: usize::MAX }
    }

    fn dur(&self, ms: u64) -> Duration {
        Duration::from_secs_f64(ms as f64 * self.pace / 1000.0)
    }

    /// The step the player starts next.
    #[cfg(test)]
    pub fn at(&self) -> usize {
        self.at
    }

    /// Stops before step `i`, until told otherwise.
    #[cfg(test)]
    pub fn stop_at(&mut self, i: usize) {
        self.stop = i;
    }

    /// True once the last step has finished.
    #[cfg(test)]
    pub fn done(&self) -> bool {
        self.at >= SCRIPT.len() && self.anim.is_none()
    }

    /// Runs every step that is due. Returns false once the story is over.
    pub fn advance(&mut self, app: &mut App, w: &mut World, now: Instant) -> Result<bool> {
        let show = app.show.get_or_insert_with(Show::default);
        if show.chip.is_some() && now >= self.chip_until {
            show.chip = None;
        }
        loop {
            if let Some(a) = self.anim.take() {
                match self.animate(a, app, w, now)? {
                    Some(a) => {
                        self.anim = Some(a);
                        return Ok(true);
                    }
                    None => self.due = now,
                }
            }
            // A draft or the next week's records come from the loop, between frames.
            let waiting = matches!(app.mode, Mode::Drafting) || app.wants_next_week;
            if now < self.due || self.at >= self.stop || waiting {
                return Ok(true);
            }
            let Some(&step) = SCRIPT.get(self.at) else { return Ok(false) };
            self.at += 1;
            self.start(step, app, w, now)?;
        }
    }

    fn show<'a>(&self, app: &'a mut App) -> &'a mut Show {
        app.show.get_or_insert_with(Show::default)
    }

    fn press(&mut self, app: &mut App, w: &mut World, key: KeyCode, chip: (&'static str, &'static str), now: Instant) -> Result<()> {
        if !chip.0.is_empty() {
            self.show(app).chip = Some(chip);
            self.chip_until = now + self.dur(CHIP_MS);
            // An earlier toast goes, so it never crowds out the key's label.
            app.toast = None;
        }
        if app.on_key(&w.records, key) {
            app.st.save(&w.data)?;
        }
        if !matches!(app.mode, Mode::Draft(_) | Mode::Drafting) {
            self.show(app).reveal = None;
        }
        if matches!(app.mode, Mode::Drafting) {
            self.drafting_until = now + self.dur(DRAFTING_MS);
        }
        Ok(())
    }

    fn start(&mut self, step: Step, app: &mut App, w: &mut World, now: Instant) -> Result<()> {
        match step {
            Wait(ms) => self.due += self.dur(ms),
            Key(key, k, label) => self.press(app, w, key, (k, label), now)?,
            Keys(key, n, every, k, label) => {
                self.anim = Some(Anim::Keys { key, left: n, every, chip: (k, label), next: now });
            }
            Select(id) => self.anim = Some(Anim::Select { id, next: now }),
            Chapter(c) => self.show(app).chapter = Some(c),
            Caption(c) => self.show(app).caption = c,
            Card(lines) => {
                self.show(app).card = Some((lines, 1));
                self.anim = Some(Anim::Fade { start: now, out: false });
            }
            CardOff => self.anim = Some(Anim::Fade { start: now, out: true }),
            Reveal => self.anim = Some(Anim::Reveal { start: None }),
            TypeReason(text) => self.anim = Some(Anim::Type { text, i: 0, next: now }),
            Alert => {
                app.alert_closed = false;
                app.start_slide(self.pace > 0.0);
                self.anim = Some(Anim::Slide);
            }
            CountUp => {
                self.show(app).count = Some(0.0);
                self.anim = Some(Anim::Count { start: now, total: app.books.recovered });
            }
            CountOff => self.show(app).count = None,
        }
        Ok(())
    }

    /// One frame of what's in progress. Returns it when it isn't finished.
    fn animate(&mut self, a: Anim, app: &mut App, w: &mut World, now: Instant) -> Result<Option<Anim>> {
        Ok(match a {
            // Each repeated press, then one more interval's hold after the last.
            Anim::Keys { key, left, every, chip, next } => {
                if now < next {
                    Some(Anim::Keys { key, left, every, chip, next })
                } else if left == 0 {
                    None
                } else {
                    self.press(app, w, key, chip, now)?;
                    Some(Anim::Keys { key, left: left - 1, every, chip, next: next + self.dur(every) })
                }
            }
            Anim::Select { id, next } => {
                let Some(target) = app.leaks.iter().position(|l| l.id == id) else {
                    anyhow::bail!("no {id} leak to select");
                };
                if now < next {
                    Some(Anim::Select { id, next })
                } else if app.selected == target {
                    None
                } else {
                    let (key, k, label) = if target > app.selected { (KeyCode::Down, "↓", "next") } else { (KeyCode::Up, "↑", "previous") };
                    self.press(app, w, key, (k, label), now)?;
                    Some(Anim::Select { id, next: next + self.dur(SELECT_MS) })
                }
            }
            Anim::Type { text, i, next } => {
                if now < next {
                    Some(Anim::Type { text, i, next })
                } else if let Some(c) = text.chars().nth(i) {
                    self.press(app, w, KeyCode::Char(c), ("", ""), now)?;
                    Some(Anim::Type { text, i: i + 1, next: next + self.dur(TYPE_MS) })
                } else {
                    None
                }
            }
            Anim::Reveal { start } => {
                let Mode::Draft(d) = &app.mode else {
                    return Ok(Some(Anim::Reveal { start }));
                };
                let all = d.body.split_whitespace().count();
                // Only the words in sight are typed; the rest come with the last of them.
                let words = all.min(app.show.as_ref().map_or(usize::MAX, |s| s.room.get()));
                let checks = app.leak().map_or(0, |l| crate::draft::checks(d, l).concat().len());
                let start = start.unwrap_or(now);
                let t = now.duration_since(start);
                let typing = self.dur(WORD_MS * words as u64);
                let shown = if t >= typing { words } else { (t.as_secs_f64() / self.dur(WORD_MS).as_secs_f64()) as usize };
                let lit = if t < typing {
                    0
                } else {
                    let after = t - typing;
                    let step = self.dur(CHECK_MS);
                    if step.is_zero() { checks } else { ((after.as_secs_f64() / step.as_secs_f64()) as usize).min(checks) }
                };
                let shown = if shown >= words { all } else { shown };
                self.show(app).reveal = Some(Reveal { words: shown, lit });
                if shown >= words && lit >= checks { None } else { Some(Anim::Reveal { start: Some(start) }) }
            }
            Anim::Slide => {
                if app.sliding() {
                    Some(Anim::Slide)
                } else {
                    None
                }
            }
            Anim::Count { start, total } => {
                let span = self.dur(COUNT_MS);
                let t = if span.is_zero() { 1.0 } else { (now.duration_since(start).as_secs_f64() / span.as_secs_f64()).min(1.0) };
                let eased = 1.0 - (1.0 - t).powi(3);
                self.show(app).count = Some(if t >= 1.0 { total } else { (total * eased).floor() });
                if t >= 1.0 { None } else { Some(Anim::Count { start, total }) }
            }
            Anim::Fade { start, out } => {
                let step = self.dur(FADE_MS);
                let n = if step.is_zero() { FADED as u32 } else { (now.duration_since(start).as_secs_f64() / step.as_secs_f64()) as u32 };
                let n = n.min(FADED as u32) as u8;
                let show = self.show(app);
                let Some((lines, _)) = show.card else { return Ok(None) };
                if out {
                    if n >= FADED {
                        show.card = None;
                        None
                    } else {
                        show.card = Some((lines, FADED - n));
                        Some(Anim::Fade { start, out })
                    }
                } else {
                    show.card = Some((lines, n.max(1)));
                    if n >= FADED { None } else { Some(Anim::Fade { start, out }) }
                }
            }
        })
    }
}

/// Puts the state back to a clean slate if the story panics, so the next run starts clean.
struct ResetOnPanic<'a>(&'a Path);

impl Drop for ResetOnPanic<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ = State::default().save(self.0);
        }
    }
}

/// A new App for the story: week one, nothing done, the alert held back until midweek.
pub fn app(records: &Records, captions: bool, pace: f64) -> App {
    let pace = if pace.is_finite() && pace > 0.0 { pace } else { 0.0 };
    let mut app = App::new(records, State::default());
    app.alert_closed = true;
    let order = app.leaks.iter().map(|l| l.id.clone()).collect();
    app.show = Some(Show { captions, order, room: usize::MAX.into(), ..Show::default() });
    app.toast_life = Duration::from_secs_f64(TOAST_MS as f64 * pace / 1000.0);
    app
}

/// Plays the story full screen until it ends or the viewer presses q or Ctrl-C.
pub fn run(data: &Path, pace: f64, captions: bool, write: Drafter) -> Result<()> {
    State::default().save(data)?;
    let _guard = ResetOnPanic(data);
    let result = play(data, pace, captions, write);
    let cleared = State::default().save(data);
    result.and(cleared)
}

fn play(data: &Path, pace: f64, captions: bool, write: Drafter) -> Result<()> {
    let records = Records::load(data, 1)?;
    let mut app = app(&records, captions, pace);
    let mut w = World { records, data: data.to_path_buf(), write };
    let mut terminal = ratatui::try_init()?;
    let result = story_loop(&mut terminal, &mut app, &mut w, pace);
    ratatui::restore();
    result
}

/// Frames come this often while the story plays.
const FRAME: Duration = Duration::from_millis(33);

fn story_loop(terminal: &mut ratatui::DefaultTerminal, app: &mut App, w: &mut World, pace: f64) -> Result<()> {
    let mut player = Player::new(pace, Instant::now());
    loop {
        let now = Instant::now();
        app.tick(now);
        terminal.draw(|f| view::draw(f, app))?;
        if !(matches!(app.mode, Mode::Drafting) && now < player.drafting_until) {
            settle(app, &mut w.records, &w.data, w.write)?;
        }
        if !player.advance(app, w, now)? || app.quit {
            terminal.draw(|f| view::draw(f, app))?;
            return Ok(());
        }
        // While the alert slides in, frames come at the slide's own pace, as in `leeks ui`.
        let wait = if app.sliding() { super::app::FRAME } else { FRAME };
        if event::poll(wait)?
            && let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
            && (key.code == KeyCode::Char('q') || (key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c')))
        {
            return Ok(());
        }
    }
}

/// Plays the whole story at once, with no terminal and no waits. For tests.
#[cfg(test)]
pub fn play_through(app: &mut App, w: &mut World, player: &mut Player) -> Result<()> {
    for _ in 0..10_000 {
        let now = Instant::now();
        app.tick(now);
        settle(app, &mut w.records, &w.data, w.write)?;
        if !player.advance(app, w, now)? {
            return Ok(());
        }
        if player.at() >= player.stop && player.anim.is_none() {
            return Ok(());
        }
    }
    anyhow::bail!("the story stuck at step {}", player.at())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{AlertAction, Status};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    /// A private copy of the sample data and its second week, so the real state file is
    /// never touched.
    fn copy_data(name: &str) -> PathBuf {
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline");
        let tmp = std::env::temp_dir().join(format!("leaks-story-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for dir in ["", "week2"] {
            std::fs::create_dir_all(tmp.join(dir)).unwrap();
            for f in std::fs::read_dir(src.join(dir)).unwrap() {
                let p = f.unwrap().path();
                if p.is_file() && p.extension().is_some_and(|e| e == "csv") {
                    std::fs::copy(&p, tmp.join(dir).join(p.file_name().unwrap())).unwrap();
                }
            }
        }
        tmp
    }

    fn world(name: &str, captions: bool) -> (App, World) {
        let data = copy_data(name);
        let records = Records::load(&data, 1).unwrap();
        let app = app(&records, captions, 0.0);
        (app, World { records, data, write: crate::draft::template })
    }

    fn render(app: &App) -> String {
        let mut t = Terminal::new(TestBackend::new(100, 30)).unwrap();
        t.draw(|f| view::draw(f, app)).unwrap();
        let buf = t.backend().buffer();
        (0..30)
            .map(|y| (0..100).map(|x| buf[(x, y)].symbol()).collect::<String>().trim_end().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The index of the first step after `from` that matches.
    fn find(from: usize, want: impl Fn(&Step) -> bool) -> usize {
        from + SCRIPT[from..].iter().position(want).unwrap()
    }

    #[test]
    fn the_story_plays_to_the_end_and_leaves_the_books_as_told() {
        let (mut app, mut w) = world("end", false);
        let mut player = Player::new(0.0, Instant::now());
        play_through(&mut app, &mut w, &mut player).unwrap();
        assert!(player.done() && !app.quit);
        let st = &app.st;
        assert_eq!(st.status("overdue"), Some(&Status::Approved));
        assert_eq!(st.status("supplier-creep"), Some(&Status::Approved));
        assert_eq!(st.status("duplicate-scheduling"), Some(&Status::Dismissed));
        assert_eq!(st.actions["duplicate-scheduling"].note, "We use both on purpose.");
        assert!(st.is_connected("processor"));
        assert_eq!(st.alerts.get("B-1802"), Some(&AlertAction::Held));
        assert_eq!(st.week, 2);
        assert!((app.books.recovered - 10_196.44).abs() < 0.005, "{:?}", app.books);
        assert!((app.books.in_progress - 7_900.0).abs() < 0.005, "{:?}", app.books);
        assert!(matches!(app.mode, Mode::Normal));
        let show = app.show.as_ref().unwrap();
        assert!(show.card.is_none() && show.count.is_none() && show.caption.is_none());
        // Every change was saved as it happened, the way `leeks ui` saves.
        let saved = State::load(&w.data).unwrap();
        std::fs::remove_dir_all(&w.data).unwrap();
        assert_eq!(saved.week, 2);
        assert_eq!(saved.log.len(), st.log.len());
    }

    #[test]
    fn the_screen_tells_the_story_at_each_turn() {
        let (mut app, mut w) = world("screens", false);
        let mut player = Player::new(0.0, Instant::now());
        let look = |player: &mut Player, app: &mut App, w: &mut World, stop: usize| {
            player.stop_at(stop);
            play_through(app, w, player).unwrap();
            render(app)
        };

        // The cold open: the title card over the view.
        let out = look(&mut player, &mut app, &mut w, find(0, |s| matches!(s, CardOff)));
        for want in ["Ridgeline Plumbing", "Six people, about $990K a year.", "Dan knows what he earns. He doesn't know what he's losing."] {
            assert!(out.contains(want), "{want}:\n{out}");
        }
        assert!(!out.contains("B-1802"), "the alert waits for midweek:\n{out}");

        // Monday, the email open, the chapter in the top bar.
        let email = find(0, |s| matches!(s, Key(KeyCode::Char('e'), ..)));
        let out = look(&mut player, &mut app, &mut w, email + 2);
        assert!(out.lines().next().unwrap().ends_with("Monday 7:02 AM"), "{out}");
        assert!(out.contains("Subject: $18,096 to collect, $6,780 a year to stop"), "{out}");
        assert!(out.lines().all(|l| l.chars().count() <= 100), "{out}");

        // Both fixes approved: the footer says what's on its way.
        let hold = find(0, |s| matches!(s, Caption(Some(c)) if c.starts_with("It says what")));
        let out = look(&mut player, &mut app, &mut w, hold);
        assert!(out.contains("In progress: $18,096"), "{out}");

        // Midweek, the alert has slid in.
        let alert = find(0, |s| matches!(s, Alert));
        let out = look(&mut player, &mut app, &mut w, alert + 2);
        assert!(out.lines().next().unwrap().ends_with("Wednesday 2:15 PM"), "{out}");
        assert!(out.contains("Metro Supply bill B-1802 is $202 over quote."), "{out}");

        // Next Monday, counted up.
        let count = find(0, |s| matches!(s, CountUp));
        let out = look(&mut player, &mut app, &mut w, count + 2);
        assert!(out.lines().next().unwrap().ends_with("Next Monday 7:02 AM"), "{out}");
        assert!(out.contains("RECOVERED SO FAR"), "{out}");
        assert!(out.contains("Recovered so far: $10,196 · In progress: $7,900"), "{out}");

        // The end card.
        let end = find(0, |s| matches!(s, Card(c) if *c == END));
        let out = look(&mut player, &mut app, &mut w, end + 2);
        for want in END {
            assert!(out.contains(want), "{want}:\n{out}");
        }
        std::fs::remove_dir_all(&w.data).unwrap();
    }

    #[test]
    fn rows_keep_their_numbers_for_the_whole_story_but_not_in_leaks_ui() {
        let (mut app, mut w) = world("order", false);
        let first: Vec<String> = app.leaks.iter().map(|l| l.id.clone()).collect();
        assert_eq!(first[4], "card-rate");
        let mut player = Player::new(0.0, Instant::now());
        player.stop_at(find(0, |s| matches!(s, Key(KeyCode::Char('c'), ..))) + 1);
        play_through(&mut app, &mut w, &mut player).unwrap();
        assert!(app.st.is_connected("processor"));
        let ids: Vec<String> = app.leaks.iter().map(|l| l.id.clone()).collect();
        assert_eq!(ids, first, "connecting doesn't reorder the list");
        assert!(render(&app).contains("#5 Your card processing rate went up"));
        // Into week two, the same order.
        player.stop_at(SCRIPT.len());
        play_through(&mut app, &mut w, &mut player).unwrap();
        let after: Vec<&str> = app.leaks.iter().map(|l| l.id.as_str()).collect();
        let kept: Vec<&str> = first.iter().map(String::as_str).filter(|id| after.contains(id)).collect();
        assert_eq!(after, kept);
        std::fs::remove_dir_all(&w.data).unwrap();

        // `leeks ui` re-ranks: the confirmed card rate moves up.
        let r = Records::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline"), 1).unwrap();
        let mut ui = App::new(&r, State::default());
        ui.alert_closed = true;
        ui.selected = 4;
        ui.on_key(&r, KeyCode::Char('c'));
        assert_ne!(ui.leaks.iter().position(|l| l.id == "card-rate"), Some(4));
        assert_eq!(ui.leak().unwrap().id, "card-rate");
    }

    #[test]
    fn metro_is_behind_the_alert_and_the_count_up() {
        let (mut app, mut w) = world("metro", false);
        let mut player = Player::new(0.0, Instant::now());
        for step in [find(0, |s| matches!(s, Alert)) + 1, find(0, |s| matches!(s, CountUp)) + 1] {
            player.stop_at(step);
            play_through(&mut app, &mut w, &mut player).unwrap();
            assert_eq!(app.leak().unwrap().id, "supplier-creep");
            let out = render(&app);
            assert!(out.contains("▍ 2 Metro Supply is billing above its quote") && out.contains("quote good to Dec 31"), "{out}");
        }
        std::fs::remove_dir_all(&w.data).unwrap();
    }

    #[test]
    fn the_draft_types_only_what_is_in_sight_and_stays_at_its_top() {
        for captions in [false, true] {
            let (mut app, mut w) = world(&format!("top-{captions}"), captions);
            let mut player = Player::new(0.0, Instant::now());
            player.stop_at(find(0, |s| matches!(s, Reveal)) + 1);
            play_through(&mut app, &mut w, &mut player).unwrap();
            // Scrolled or not, while the story shows it the draft stays at its top.
            app.overlay_scroll = 5;
            let out = render(&app);
            assert!(out.contains("Just a friendly reminder"), "{out}");
            let Mode::Draft(d) = &app.mode else { panic!("draft open") };
            let room = app.show.as_ref().unwrap().room.get();
            assert!(room > 0 && room < d.body.split_whitespace().count(), "the overdue body scrolls: {room}");
            std::fs::remove_dir_all(&w.data).unwrap();
        }
    }

    #[test]
    fn captions_show_only_when_asked() {
        for captions in [false, true] {
            let (mut app, mut w) = world(&format!("captions-{captions}"), captions);
            let mut player = Player::new(0.0, Instant::now());
            player.stop_at(find(0, |s| matches!(s, Key(KeyCode::Down, ..))) + 1);
            play_through(&mut app, &mut w, &mut player).unwrap();
            let out = render(&app);
            std::fs::remove_dir_all(&w.data).unwrap();
            let last = out.lines().last().unwrap();
            assert_eq!(last.contains("▸ Why Metro? It bills 11% over a quote that is still good."), captions, "{out}");
            // Without the caption bar the view has its usual 30 rows; with it, the footer moves up one.
            assert!(out.lines().nth(if captions { 27 } else { 28 }).unwrap().contains("to collect"), "{out}");
        }
    }

    #[test]
    fn the_draft_types_out_then_checks_each_figure() {
        let (mut app, mut w) = world("reveal", false);
        let mut player = Player::new(0.0, Instant::now());
        player.stop_at(find(0, |s| matches!(s, Reveal)) + 1);
        play_through(&mut app, &mut w, &mut player).unwrap();
        assert!(matches!(app.mode, Mode::Draft(_)));
        let show = app.show.as_mut().unwrap();
        show.reveal = Some(super::Reveal { words: 4, lit: 0 });
        let out = render(&app);
        assert!(out.contains("Just a friendly") && !out.contains("reminder that"), "{out}");
        assert!(out.contains("· INV-1414") && !out.contains("✓ INV-1414"), "{out}");
        app.show.as_mut().unwrap().reveal = Some(super::Reveal { words: usize::MAX, lit: 1 });
        let out = render(&app);
        assert!(out.contains("✓ INV-1414") && out.contains("· $6,200"), "{out}");
        std::fs::remove_dir_all(&w.data).unwrap();
    }

    #[test]
    fn the_title_card_says_what_the_records_say() {
        let r = Records::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline"), 1).unwrap();
        let billed: f64 = r.invoices.iter().map(|i| i.amount).sum();
        let thousands = ((billed / 10_000.0).round() * 10.0) as usize;
        let mut people = crate::cards::number_word(r.business.employees as usize);
        people[..1].make_ascii_uppercase();
        assert_eq!(TITLE[1], format!("{people} people, about ${thousands}K a year."));
        assert_eq!(TITLE[0], r.business.name);
    }

    #[test]
    fn nothing_on_screen_uses_a_dash() {
        for step in SCRIPT {
            let text = match step {
                Card(lines) => lines.join(" "),
                Caption(Some(c)) | Chapter(c) | TypeReason(c) => c.to_string(),
                Key(_, k, l) | Keys(_, _, _, k, l) => format!("{k} {l}"),
                _ => continue,
            };
            assert!(!text.contains('\u{2013}') && !text.contains('\u{2014}'), "{text}");
        }
    }

    /// `cargo test story_frames -- --ignored --nocapture` prints the screen after every step.
    #[test]
    #[ignore]
    fn story_frames() {
        let (mut app, mut w) = world("frames", true);
        let mut player = Player::new(0.0, Instant::now());
        for i in 1..=SCRIPT.len() {
            player.stop_at(i);
            play_through(&mut app, &mut w, &mut player).unwrap();
            println!("--- after step {} {:?}\n{}", i - 1, SCRIPT[i - 1], render(&app));
        }
        std::fs::remove_dir_all(&w.data).unwrap();
    }
}
