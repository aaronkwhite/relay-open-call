//! leaks: find where a small business is losing money, show the proof,
//! and draft the fix. The owner approves everything.

mod actions;
mod cards;
mod chart;
mod data;
mod demo;
mod detect;
mod draft;
mod ledger;
mod model;
mod state;
mod tui;
mod ui;
mod verify;

use anyhow::{bail, Result};
use clap::{Parser, Subcommand};
use data::Records;
use detect::Connected;
use model::Leak;
use state::{AlertAction, State};
use std::path::{Path, PathBuf};

/// Shown under `leaks demo --help`: the demo drafts two messages.
const DEMO_DRAFTING: &str = "The story drafts two messages, and --cli drafts one. With ANTHROPIC_API_KEY set, \
each draft uses Claude and is a paid API call. Without the key, drafts come from a template. Nothing is sent either way.";

/// Shown under `--help` for every command that can draft a message.
const DRAFTING: &str = "Drafts use Claude when ANTHROPIC_API_KEY is set. That is a paid API call. \
Without the key, drafts come from a template. Nothing is sent either way.";

#[derive(Parser)]
#[command(name = "leaks", version, about = "Find where a small business is losing money, show the proof, and draft the fix.")]
struct Cli {
    /// Folder of the business's records. Defaults to the sample business
    #[arg(
        long,
        global = true,
        default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/data/ridgeline"),
        hide_default_value = true,
        env = "LEAKS_DATA"
    )]
    data: PathBuf,

    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Scan the records and rank every leak by dollars
    Scan {
        /// Print the findings as JSON
        #[arg(long)]
        json: bool,
    },
    /// This week's message: the top three open leaks
    Brief,
    /// The Monday email: what's leaking, what came back, one button each
    Email,
    /// A bill about to pay too much, if one is due this week
    Alert {
        /// Hold the bill and ask for a credit
        #[arg(long, group = "answer")]
        hold: bool,
        /// Let the bill pay as planned. The leak stays open
        #[arg(long, group = "answer")]
        pay: bool,
        /// Show the finding behind the alert
        #[arg(long, group = "answer")]
        why: bool,
    },
    /// One leak in full: how it was found, the records, the math
    Show {
        /// A number from leaks scan, or a leak id
        leak: String,
        /// Print every record behind the number, not just the latest
        #[arg(long)]
        all: bool,
    },
    /// Draft the fix in the owner's voice
    #[command(after_help = DRAFTING)]
    Draft {
        /// A number from leaks scan, or a leak id
        leak: String,
    },
    /// Approve the fix. Nothing goes out without this
    Approve {
        /// A number from leaks scan, or a leak id
        leak: String,
    },
    /// Say a finding is wrong, and why
    Dismiss {
        /// A number from leaks scan, or a leak id
        leak: String,
        /// Why it's wrong. Kept on record
        #[arg(long)]
        reason: String,
    },
    /// Connect a read-only source to confirm a finding
    Connect {
        /// The source to connect
        #[arg(value_parser = ["processor"])]
        source: String,
    },
    /// Everything approved, dismissed and connected
    Log,
    /// Move to the next week of records and see what came in
    NextWeek,
    /// Clear every connection and action, and go back to the first week
    Reset,
    /// Work through the leaks in a full-screen view
    #[command(after_help = DRAFTING)]
    Ui,
    /// Watch the whole story play in the full-screen view. Starts and ends on a clean slate
    #[command(after_help = DEMO_DRAFTING)]
    Demo {
        /// Pause length. 1 is normal, 2 is twice as long, 0 means no pauses
        #[arg(long, default_value_t = 1.0)]
        pace: f64,
        /// Show a caption bar that tells the story, one line per step
        #[arg(long)]
        captions: bool,
        /// Play the captioned walkthrough as plain terminal output instead. Used when piped
        #[arg(long)]
        cli: bool,
    },
}

fn main() {
    // Let `leaks ... | head` end quietly instead of panicking in println!.
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    if let Err(e) = run() {
        eprintln!("  error: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    ui::init_color();
    // Both start from a clean slate in week one, so a broken state file never blocks them.
    match cli.cmd {
        Some(Cmd::Reset) => {
            load_records(&cli.data, 1)?;
            State::default().save(&cli.data)?;
            ui::ok("Cleared connections and actions. Back to the first week.");
            return Ok(());
        }
        Some(Cmd::Demo { pace, captions, cli: plain }) => {
            use std::io::IsTerminal;
            let records = load_records(&cli.data, 1)?;
            if plain || !std::io::stdout().is_terminal() {
                return demo::run(&records, &cli.data, pace);
            }
            return tui::story::run(&cli.data, pace, captions, draft::draft);
        }
        _ => {}
    }
    let mut st = State::load(&cli.data)?;
    let records = load_records(&cli.data, st.week)?;
    let connected = Connected { processor: st.is_connected("processor") };
    let leaks = detect::scan(&records, &connected);

    let Some(cmd) = cli.cmd else {
        ui::header(&records);
        ui::welcome();
        return Ok(());
    };
    match cmd {
        Cmd::Scan { json } => {
            if json {
                println!("{}", serde_json::to_string_pretty(&leaks)?);
                return Ok(());
            }
            ui::header(&records);
            ui::scanning(&records, &st);
            ui::scan_table(&leaks, &st, &ledger::ledger(&records, &leaks, &st));
        }
        Cmd::Brief => {
            ui::header(&records);
            ui::brief(&records, &leaks, &st);
        }
        Cmd::Email => ui::email(&cards::Email::build(&records, &leaks, &st)),
        Cmd::Alert { why: true, .. } => {
            // Worth a second look after the alert is answered, so this doesn't need a live one.
            let Some(id) = cards::alert_leak(&leaks, &st) else {
                println!();
                ui::note(cards::NO_ALERTS);
                println!();
                return Ok(());
            };
            let (n, l) = find(&leaks, id)?;
            ui::header(&records);
            ui::show(n, l, &st, false, records.business.as_of);
        }
        Cmd::Alert { hold, pay, .. } => {
            let Some(a) = cards::alert(&records, &leaks, &st) else {
                println!();
                ui::note(cards::NO_ALERTS);
                println!();
                return Ok(());
            };
            if hold || pay {
                actions::alert(&mut st, &a, if hold { AlertAction::Held } else { AlertAction::Paid });
                st.save(&cli.data)?;
                println!();
                ui::ok(&if hold { a.held() } else { a.paid() });
                println!();
            } else {
                ui::alert(&a);
            }
        }
        Cmd::Show { leak, all } => {
            let (n, l) = find(&leaks, &leak)?;
            ui::header(&records);
            ui::show(n, l, &st, all, records.business.as_of);
        }
        Cmd::Draft { leak } => {
            let (n, l) = find(&leaks, &leak)?;
            ui::header(&records);
            if l.connect_to_confirm.is_some() {
                ui::note("This finding isn't confirmed yet. Drafting anyway, but connect the source first if you can.");
                println!();
            }
            ui::draft(n, l, &records, draft::draft_live, true);
        }
        Cmd::Approve { leak } => {
            let (n, l) = find(&leaks, &leak)?;
            println!();
            if actions::approve(&mut st, l, &records.business) {
                st.save(&cli.data)?;
                ui::approved(n, l, &records);
            } else {
                let week = st.actions[&l.id].week;
                ui::ok(&ui::already_approved(l, st.week_date(records.business.as_of, week)));
            }
            println!();
        }
        Cmd::Dismiss { leak, reason } => {
            if reason.trim().is_empty() {
                bail!("Say why, so it's on record: --reason \"...\"");
            }
            let (n, l) = find(&leaks, &leak)?;
            actions::dismiss(&mut st, l, reason.trim());
            st.save(&cli.data)?;
            println!();
            ui::dismissed(n, l);
            println!();
        }
        Cmd::Connect { source } => {
            if actions::connect(&mut st, &source) {
                st.save(&cli.data)?;
            }
            let after = detect::scan(&records, &Connected { processor: true });
            println!();
            ui::connected(&source, records.processor.len(), &after);
            println!();
        }
        Cmd::Ui => {
            use std::io::IsTerminal;
            if !std::io::stdout().is_terminal() {
                eprintln!("leaks ui needs a terminal. Try leaks scan.");
                std::process::exit(1);
            }
            let app = tui::app::App::new(&records, st);
            tui::run(records, app, &cli.data)?;
        }
        Cmd::NextWeek => {
            if st.week >= 2 {
                ui::header(&records);
                ui::note("It's already week two. Run leaks reset to go back to the first week.");
                println!();
                return Ok(());
            }
            let before = records.business.as_of;
            let after = load_records(&cli.data, 2)?;
            actions::next_week(&mut st);
            st.save(&cli.data)?;
            let leaks = detect::scan(&after, &connected);
            ui::header(&after);
            ui::next_week(&after, &ledger::arrivals(&after, before), &ledger::ledger(&after, &leaks, &st));
            println!();
        }
        Cmd::Log => {
            ui::header(&records);
            ui::log(&st, records.business.as_of);
        }
        Cmd::Reset | Cmd::Demo { .. } => unreachable!("handled before the state is loaded"),
    }
    Ok(())
}

/// The records as of `week`, or a plain line saying where it looked and how to point it elsewhere.
fn load_records(dir: &Path, week: u8) -> Result<Records> {
    if !dir.join("business.csv").is_file() {
        bail!("Couldn't read records in {}. Pass --data <folder> or set LEAKS_DATA.", dir.display());
    }
    Records::load(dir, week)
}

/// Accept a rank number from the last scan or a leak id.
fn find<'a>(leaks: &'a [Leak], key: &str) -> Result<(usize, &'a Leak)> {
    if let Ok(n) = key.parse::<usize>()
        && (1..=leaks.len()).contains(&n)
    {
        return Ok((n, &leaks[n - 1]));
    }
    if let Some(i) = leaks.iter().position(|l| l.id == key) {
        return Ok((i + 1, &leaks[i]));
    }
    let ids: Vec<&str> = leaks.iter().map(|l| l.id.as_str()).collect();
    bail!("no leak '{key}'. Use a number from `leaks scan` or one of: {}", ids.join(", "))
}
