//! leaks: find where a small business is losing money, show the proof,
//! and draft the fix. The owner approves everything.

mod actions;
mod data;
mod detect;
mod draft;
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
use state::State;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "leaks", version, about = "Find where a small business is losing money, and draft the fix.")]
struct Cli {
    /// Folder of the business's records
    #[arg(long, global = true, default_value = "data/ridgeline", env = "LEAKS_DATA")]
    data: PathBuf,

    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Scan the records and rank every leak found
    Scan {
        /// Print findings as JSON instead
        #[arg(long)]
        json: bool,
    },
    /// The weekly message: the top three open leaks
    Brief,
    /// The full audit trail for one leak: logic, evidence, math, confidence
    Show { leak: String },
    /// Draft the fix in the owner's voice
    Draft { leak: String },
    /// Approve the drafted fix (nothing goes out without this)
    Approve { leak: String },
    /// Mark a finding as wrong, with a reason
    Dismiss {
        leak: String,
        #[arg(long, default_value = "")]
        reason: String,
    },
    /// Connect an extra read-only source to confirm a finding
    Connect {
        #[arg(value_parser = ["processor"])]
        source: String,
    },
    /// Everything approved, dismissed and connected, on record
    Log,
    /// Clear connections and actions
    Reset,
    /// Work through the leaks in an interactive view
    Ui,
}

fn main() {
    if let Err(e) = run() {
        eprintln!("  error: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let records = Records::load(&cli.data)?;
    let mut st = State::load(&cli.data)?;
    let connected = Connected { processor: st.is_connected("processor") };
    let leaks = detect::scan(&records, &connected);

    match cli.cmd {
        Cmd::Scan { json } => {
            if json {
                println!("{}", serde_json::to_string_pretty(&leaks)?);
                return Ok(());
            }
            ui::header(&records);
            ui::scanning(&records, &st);
            ui::scan_table(&leaks, &st);
        }
        Cmd::Brief => {
            ui::header(&records);
            ui::brief(&records, &leaks, &st);
        }
        Cmd::Show { leak } => {
            let (n, l) = find(&leaks, &leak)?;
            ui::header(&records);
            ui::show(n, l, &st);
        }
        Cmd::Draft { leak } => {
            let (n, l) = find(&leaks, &leak)?;
            ui::header(&records);
            if l.connect_to_confirm.is_some() {
                ui::note("This finding isn't confirmed yet. Drafting anyway, but connect the source first if you can.");
                println!();
            }
            let d = draft::draft(&records, l);
            ui::draft(n, l, &d);
        }
        Cmd::Approve { leak } => {
            let (n, l) = find(&leaks, &leak)?;
            actions::approve(&mut st, l);
            st.save(&cli.data)?;
            println!();
            ui::ok(&format!("Approved fix for #{n}: {}", l.title));
            for step in &l.next_steps {
                ui::note(&format!("  → {step}"));
            }
            println!();
        }
        Cmd::Dismiss { leak, reason } => {
            let (n, l) = find(&leaks, &leak)?;
            actions::dismiss(&mut st, l, &reason);
            st.save(&cli.data)?;
            println!();
            ui::ok(&format!("Dismissed #{n}: {}", l.title));
            ui::note("  Logged with your reason.");
            println!();
        }
        Cmd::Connect { source } => {
            if actions::connect(&mut st, &source) {
                st.save(&cli.data)?;
            }
            let after = detect::scan(&records, &Connected { processor: true });
            println!();
            ui::ok(&format!("Connected {source} (read-only). {} monthly statements imported.", records.processor.len()));
            if let Some((n, l)) = after.iter().enumerate().find(|(_, l)| l.id == "card-rate") {
                ui::note(&format!("  #{} {} is now {:?}: {}", n + 1, l.title, l.confidence, l.confidence_reason));
            }
            println!();
        }
        Cmd::Ui => {
            use std::io::IsTerminal;
            if !std::io::stdout().is_terminal() {
                eprintln!("leaks ui needs a terminal. Try leaks scan.");
                std::process::exit(1);
            }
            tui::run(&records, tui::app::App::new(&records, st), &cli.data)?;
        }
        Cmd::Log => {
            ui::header(&records);
            ui::log(&st);
        }
        Cmd::Reset => {
            actions::reset(&mut st);
            st.save(&cli.data)?;
            ui::ok("Cleared connections and actions.");
        }
    }
    Ok(())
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
