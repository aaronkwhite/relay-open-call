//! `leeks ui`: the interactive view. Terminal setup, the event loop and teardown.

pub mod app;
pub mod story;
pub mod view;

use crate::data::Records;
use anyhow::Result;
use app::App;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use std::path::Path;
use std::time::{Duration, Instant};

/// Runs the view until the owner quits. The terminal is put back on exit,
/// on error, and on panic (ratatui's init installs a hook that restores first).
/// `n` swaps in the next week's records, so the loop owns them.
pub fn run(records: Records, mut app: App, data: &Path) -> Result<()> {
    app.start_slide(crate::ui::interactive());
    let mut terminal = ratatui::try_init()?;
    let result = event_loop(&mut terminal, records, app, data);
    ratatui::restore();
    result
}

fn event_loop(terminal: &mut ratatui::DefaultTerminal, mut records: Records, mut app: App, data: &Path) -> Result<()> {
    while !app.quit {
        app.tick(Instant::now());
        terminal.draw(|f| view::draw(f, &app))?;
        if settle(&mut app, &mut records, data, crate::draft::draft)? {
            continue;
        }
        // Frames come quicker while the alert slides in.
        let wait = if app.sliding() { app::FRAME } else { Duration::from_millis(250) };
        if !event::poll(wait)? {
            continue;
        }
        if let Event::Key(key) = event::read()? {
            if key.kind != KeyEventKind::Press {
                continue;
            }
            if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                break;
            }
            if app.on_key(&records, key.code) {
                app.st.save(data)?;
            }
        }
    }
    Ok(())
}

/// Makes a draft for the selected leak. `leeks ui` and `leeks demo` use the live one;
/// tests pass the template.
pub type Drafter = fn(&Records, &crate::model::Leak) -> crate::draft::Draft;

/// Does what the last key asked for that needs more than the App: the draft, once its
/// "Drafting..." box is on screen, or the next week's records. Returns true when it did one.
pub fn settle(app: &mut App, records: &mut Records, data: &Path, write: Drafter) -> Result<bool> {
    if matches!(app.mode, app::Mode::Drafting) {
        // The "Drafting..." box is on screen now. With a key set this call can take a while.
        match app.leak() {
            Some(l) => {
                let d = write(records, l);
                app.show_draft(d);
            }
            None => app.mode = app::Mode::Normal,
        }
        return Ok(true);
    }
    if std::mem::take(&mut app.wants_next_week) {
        let next = Records::load(data, 2)?;
        if app.next_week(records, &next) {
            app.st.save(data)?;
        }
        *records = next;
        return Ok(true);
    }
    Ok(false)
}
