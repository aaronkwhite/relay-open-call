//! Drafts the fix in the owner's voice. This is the only place a model is used.
//! With ANTHROPIC_API_KEY set it calls Claude; otherwise it fills a template,
//! so the tool always works offline.

use crate::data::Records;
use crate::model::{spoken_date, spoken_month, Fix, Leak};
use anyhow::{bail, Result};
use chrono::NaiveDate;
use serde_json::json;

#[derive(Clone)]
pub struct Draft {
    pub to: String,
    pub subject: String,
    pub body: String,
    /// When one message goes to many people: who gets it and the line that is theirs.
    /// Shown outside the message, never inside it.
    pub goes_to: Vec<(String, String)>,
    pub source: String,
    /// Why the template is showing instead of Claude's draft, when it is.
    pub note: Option<String>,
}

pub fn draft(r: &Records, leak: &Leak) -> Draft {
    draft_live(r, leak, &mut |_| {})
}

/// `draft`, calling `on_text` with each piece of Claude's text as it streams in.
/// Without a key it never calls back: the template is ready at once.
pub fn draft_live(r: &Records, leak: &Leak, on_text: &mut dyn FnMut(&str)) -> Draft {
    let base = template(r, leak);
    match std::env::var("ANTHROPIC_API_KEY") {
        Ok(key) if !key.trim().is_empty() => {
            let claude = with_claude(&key, r, leak, &base, on_text);
            finish(base, claude, leak)
        }
        _ => base,
    }
}

/// Every figure the recipient will read, checked against the records, in groups:
/// the body, then each customer's own line. A figure is listed once, in the
/// first group it appears in, and empty groups are left out.
pub fn checks(d: &Draft, leak: &Leak) -> Vec<Vec<crate::verify::Checked>> {
    let mut seen: Vec<String> = Vec::new();
    let texts = std::iter::once(d.body.as_str()).chain(d.goes_to.iter().map(|(_, line)| line.as_str()));
    texts
        .map(|t| {
            crate::verify::tokens(t, &leak.draft_facts)
                .into_iter()
                .filter(|c| {
                    let new = !seen.contains(&c.text);
                    seen.push(c.text.clone());
                    new
                })
                .collect::<Vec<_>>()
        })
        .filter(|g| !g.is_empty())
        .collect()
}

/// A non-success reply. Carries only the status code, never the body or headers.
#[derive(Debug)]
struct HttpStatus(u16);

impl std::fmt::Display for HttpStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "HTTP {}", self.0)
    }
}

impl std::error::Error for HttpStatus {}

/// Keeps Claude's text only if every figure in it is in the records.
fn finish(base: Draft, claude: Result<String>, leak: &Leak) -> Draft {
    match claude {
        // Only the status code is shown. Other error text is dropped on purpose.
        Err(e) => {
            let source = match e.downcast_ref::<HttpStatus>() {
                Some(h) => format!("template (Claude unavailable: {h})"),
                None => "template (Claude unavailable)".into(),
            };
            Draft { source, ..base }
        }
        Ok(body) => match crate::verify::check(&body, &leak.draft_facts) {
            Ok(()) => Draft { body, source: format!("Claude ({})", model()), ..base },
            Err(note) => Draft { source: "template".into(), note: Some(note), ..base },
        },
    }
}

fn model() -> String {
    std::env::var("LEAKS_MODEL").unwrap_or_else(|_| "claude-sonnet-5-5".into())
}

fn fact<'a>(leak: &'a Leak, key: &str) -> &'a str {
    leak.draft_facts.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str()).unwrap_or("")
}

/// A date or month fact ("2026-04-14", "2026-06") the way the owner says it.
fn spoken(r: &Records, fact: &str) -> String {
    let as_of = r.business.as_of;
    match NaiveDate::parse_from_str(fact, "%Y-%m-%d") {
        Ok(d) => spoken_date(d, as_of),
        Err(_) => spoken_month(fact, as_of),
    }
}

/// The sign-off: the owner's first name, then the business. Just the business
/// when there is no owner on record.
fn signature(r: &Records) -> String {
    match r.business.first_name() {
        "" => r.business.name.clone(),
        first => format!("{first}\n{}", r.business.name),
    }
}

pub(crate) fn template(r: &Records, leak: &Leak) -> Draft {
    let sign = format!("Thanks,\n{}", signature(r));
    let mut goes_to = Vec::new();
    let (to, subject, body) = match leak.fix {
        Fix::SupplierNote => {
            // What to ask for depends on how much they've already credited back.
            let ask = match (fact(leak, "credited_back"), fact(leak, "still_owed")) {
                ("", _) => "Can you honor the quoted pricing on those lines and credit the difference?".to_string(),
                (back, "") => format!("We received your {back} credit. Our bills are still coming in above the quote, so can you honor the quoted pricing from here on?"),
                (back, left) => format!("We received your {back} credit. Can you credit the remaining {left} and honor the quoted pricing from here on?"),
            };
            (
                fact(leak, "vendor").to_string(),
                format!("Pricing on quote {}", fact(leak, "quote_id")),
                format!(
                    "Hi,\n\nWe've been pricing jobs from quote {q}, and since {first} our bills have come in about {inc} higher on the same items. That's {total} across {jobs} jobs so far.\n\n{ask} If the quote needs to change going forward, please send an updated one so we can price new jobs correctly.\n\n{sign}",
                    q = fact(leak, "quote_id"),
                    first = spoken(r, fact(leak, "first_overcharge")),
                    inc = fact(leak, "average_increase"),
                    total = fact(leak, "overcharge_total"),
                    jobs = fact(leak, "jobs_affected"),
                ),
            )
        }
        Fix::ProcessorReview => (
            "Card processor".into(),
            "Question about our processing rate".into(),
            format!(
                "Hi,\n\nOur effective rate has gone from {} to {} since {}. That's about {} a year more in fees. Can you walk us through what changed and return us to our previous pricing?\n\n{sign}",
                fact(leak, "rate_before"),
                fact(leak, "rate_now"),
                spoken(r, fact(leak, "since")),
                fact(leak, "extra_per_year"),
            ),
        ),
        Fix::PaymentReminders => {
            // Each customer gets the same short message and only their own invoice.
            // Each fact reads "INV-1414 $6,200 due 2026-09-17"; the date is said the owner's way.
            goes_to = leak
                .draft_facts
                .iter()
                .map(|(c, d)| {
                    let line = match d.split_once(" due ").and_then(|(head, due)| Some((head.split_once(' ')?, due))) {
                        Some(((inv, amount), due)) => format!("{inv}  {amount}  due {}", spoken(r, due)),
                        None => d.clone(),
                    };
                    (c.clone(), line)
                })
                .collect();
            (
                format!("{} customers, one email each", leak.draft_facts.len()),
                "Friendly reminder: invoice past due".into(),
                format!(
                    "Hi,\n\nJust a friendly reminder that your invoice from us is past due. We've attached it again with a link to pay online. If you've already sent payment, thank you, and please ignore this.\n\nReach out with any questions.\n\n{sign}"
                ),
            )
        }
        Fix::PriceNotice => (
            "All customers".into(),
            "An update to our service call fee".into(),
            format!(
                "Hi,\n\nWe've kept our service call fee at {} for {} months, even as parts and labor costs have gone up. Starting next month, it will be {}.\n\nNothing else about how we work is changing. Thanks for trusting us with your home.\n\n{sign}",
                fact(leak, "current_fee"),
                fact(leak, "months_unchanged"),
                fact(leak, "new_fee"),
            ),
        ),
        // Two tools doing one job: a note to the team, not a vendor.
        Fix::CancelOrRenegotiate if fact(leak, "merchant").is_empty() => {
            let label = fact(leak, "category");
            let tools = fact(leak, "tools").replace(", ", " and ");
            let thanks = match r.business.first_name() {
                "" => "Thanks.".to_string(),
                first => format!("Thanks,\n{first}"),
            };
            (
                "Your team".into(),
                format!("Which {label} tool do we keep?"),
                format!("Hi team,\n\nWe're paying for both {tools} for {label}. Which one do you use? Let me know, and I'll cancel the other.\n\n{thanks}"),
            )
        }
        Fix::CancelOrRenegotiate => (
            fact(leak, "merchant").to_string(),
            "Our subscription pricing".into(),
            format!(
                "Hi,\n\nOur price went from {} to {} a month in {}. We'd like to stay, but we need to get back to our previous rate. Is that something you can do?\n\n{sign}",
                fact(leak, "old_price"),
                fact(leak, "new_price"),
                spoken(r, fact(leak, "since").get(..7).unwrap_or_default()),
            ),
        ),
    };
    Draft { to, subject, body, goes_to, source: "template".into(), note: None }
}

/// Who wrote the draft, in the owner's words. The CLI and `leeks ui` both show this.
pub fn byline(d: &Draft) -> String {
    if let Some(model) = d.source.strip_prefix("Claude ") {
        format!("Drafted by Claude {model}")
    } else if let Some(why) = d.source.strip_prefix("template ") {
        format!("Drafted from a template {why}")
    } else {
        "Drafted from a template".into()
    }
}

fn prompt(r: &Records, leak: &Leak, base: &Draft) -> String {
    let facts: Vec<String> = leak.draft_facts.iter().map(|(k, v)| format!("- {k}: {v}")).collect();
    format!(
        "You write short business messages for {owner}, a {employees}-person {trade} company.\n\
         Write the body of a message to: {to}. Subject: {subject}.{each}\n\
         Purpose: {fix:?}. Finding: {headline}\n\
         Facts you may use (use only these, never invent numbers):\n{facts}\n\n\
         Rules: sound like a busy small business owner, plain and friendly, under 120 words, \
         short sentences, no em dashes, no AI-sounding phrases, no placeholders. \
         End with: Thanks, then {sign_off}, each on its own line. Return only the message body.",
        employees = r.business.employees,
        trade = r.business.trade,
        to = base.to,
        subject = base.subject,
        fix = leak.fix,
        headline = leak.headline,
        facts = facts.join("\n"),
        owner = match r.business.owner.trim() {
            "" => format!("the owner of {}", r.business.name),
            owner => format!("{owner}, owner of {}", r.business.name),
        },
        sign_off = signature(r).replace('\n', ", then "),
        each = if base.goes_to.is_empty() {
            ""
        } else {
            " Each person gets their own copy, so never name a customer or list invoices in the body."
        },
    )
}

fn with_claude(key: &str, r: &Records, leak: &Leak, base: &Draft, on_text: &mut dyn FnMut(&str)) -> Result<String> {
    let resp = reqwest::blocking::Client::new()
        .post("https://api.anthropic.com/v1/messages")
        .header("x-api-key", key)
        .header("anthropic-version", "2023-06-01")
        .timeout(std::time::Duration::from_secs(30))
        .json(&request_body(&prompt(r, leak, base)))
        .send()?;
    if !resp.status().is_success() {
        return Err(HttpStatus(resp.status().as_u16()).into());
    }
    Ok(read_stream(resp, on_text)?.trim().to_string())
}

/// The Messages API request: one user turn, streamed.
fn request_body(prompt: &str) -> serde_json::Value {
    json!({
        "model": model(),
        "max_tokens": 400,
        // Sonnet 5.5 thinks first unless told not to, and thinking counts toward max_tokens.
        "thinking": {"type": "between_tools"},
        "stream": true,
        "messages": [{"role": "user", "content": prompt}],
    })
}

/// What a server-sent event means for the draft.
#[derive(Debug, PartialEq)]
enum Sse {
    /// A piece of the draft's text.
    Text(String),
    /// `message_delta` with stop_reason `end_turn`: Claude finished the draft.
    EndTurn,
    /// `message_stop`: the stream is complete.
    Stop,
}

/// Reads a server-sent event stream to its end, handing each piece of text to
/// `on_text` as it arrives. Returns all of the text. Fails unless Claude ended its
/// turn (`end_turn`) and the stream says it finished (`message_stop`), so a draft
/// that was cut off or refused is never kept.
fn read_stream(mut body: impl std::io::Read, on_text: &mut dyn FnMut(&str)) -> Result<String> {
    let mut pending = Vec::new();
    let mut text = String::new();
    let (mut ended, mut stopped) = (false, false);
    let mut buf = [0u8; 4096];
    loop {
        let n = body.read(&mut buf)?;
        // At the end, a last event with no blank line after it still counts.
        let chunk: &[u8] = if n == 0 { b"\n\n" } else { &buf[..n] };
        for event in parse_sse(&mut pending, chunk)? {
            match event {
                Sse::Text(piece) => {
                    on_text(&piece);
                    text.push_str(&piece);
                }
                Sse::EndTurn => ended = true,
                Sse::Stop => stopped = true,
            }
        }
        if n == 0 {
            break;
        }
    }
    if !(ended && stopped) {
        bail!("the stream ended before the draft finished");
    }
    if text.trim().is_empty() {
        bail!("unexpected response");
    }
    Ok(text)
}

/// Adds `chunk` to what is `pending` and returns every event that is now complete:
/// the text of each `content_block_delta`, and `message_stop`. An event cut off by
/// the chunk's end (even mid-character) stays in `pending` for the next call.
/// An `error` event, or any stop reason but `end_turn` (out of tokens, a refusal),
/// fails without carrying any of the server's text.
fn parse_sse(pending: &mut Vec<u8>, chunk: &[u8]) -> Result<Vec<Sse>> {
    pending.extend(chunk.iter().filter(|b| **b != b'\r'));
    let mut out = Vec::new();
    while let Some(end) = pending.windows(2).position(|w| w == b"\n\n") {
        let event: Vec<u8> = pending.drain(..end + 2).collect();
        let event = String::from_utf8_lossy(&event);
        let data: Vec<&str> = event
            .lines()
            .filter_map(|l| l.strip_prefix("data:"))
            .map(|d| d.strip_prefix(' ').unwrap_or(d))
            .collect();
        if data.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&data.join("\n")) else { continue };
        match v["type"].as_str() {
            Some("error") => bail!("the stream stopped with an error"),
            Some("message_delta") => match v["delta"]["stop_reason"].as_str() {
                Some("end_turn") => out.push(Sse::EndTurn),
                Some(_) => bail!("Claude stopped before the draft was done"),
                None => {}
            },
            Some("message_stop") => out.push(Sse::Stop),
            Some("content_block_delta") if v["delta"]["type"] == "text_delta" => {
                if let Some(t) = v["delta"]["text"].as_str() {
                    out.push(Sse::Text(t.to_string()));
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::{scan, Connected};
    use std::path::Path;

    fn records() -> Records {
        Records::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline"), 1).expect("sample data loads")
    }

    fn supplier(r: &Records) -> Leak {
        scan(r, &Connected { processor: false }).into_iter().find(|l| l.id == "supplier-creep").unwrap()
    }

    #[test]
    fn every_template_passes_its_own_check() {
        for week in [1, 2] {
            let r = Records::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline"), week).unwrap();
            for processor in [false, true] {
                for leak in scan(&r, &Connected { processor }) {
                    let d = template(&r, &leak);
                    assert_eq!(crate::verify::check(&d.body, &leak.draft_facts), Ok(()), "{} (week {week}, processor {processor})", leak.id);
                }
            }
        }
    }

    #[test]
    fn credited_supplier_note_notes_the_credit_and_asks_only_about_the_quote() {
        let r = Records::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline"), 2).unwrap();
        let d = template(&r, &supplier(&r));
        assert!(d.body.contains("We received your $3,996 credit."), "{}", d.body);
        assert!(!d.body.contains("credit the difference"), "{}", d.body);
        let week_one = template(&records(), &supplier(&records()));
        assert!(week_one.body.contains("credit the difference"), "{}", week_one.body);
    }

    #[test]
    fn good_claude_text_is_used() {
        let r = records();
        let leak = supplier(&r);
        let text = "Hi,\n\nSince April 14 our bills on quote Q-2026-031 are about 11% higher. That's $3,996 so far.\n\nThanks,\nDan\nRidgeline Plumbing";
        let d = finish(template(&r, &leak), Ok(text.into()), &leak);
        assert_eq!(d.body, text);
        assert!(d.source.starts_with("Claude ("), "{}", d.source);
        assert_eq!(d.note, None);
    }

    #[test]
    fn invented_number_falls_back_with_the_note() {
        let r = records();
        let leak = supplier(&r);
        let base = template(&r, &leak);
        let d = finish(base.clone(), Ok("We were overcharged $4,200 so far.".into()), &leak);
        assert_eq!(d.body, base.body);
        assert_eq!(d.source, "template");
        assert_eq!(
            d.note.as_deref(),
            Some("Claude's draft mentioned $4,200, which isn't in the records. Showing the template.")
        );
    }

    #[test]
    fn http_failure_shows_only_the_status() {
        let r = records();
        let leak = supplier(&r);
        let d = finish(template(&r, &leak), Err(HttpStatus(401).into()), &leak);
        assert_eq!(d.source, "template (Claude unavailable: HTTP 401)");
    }

    #[test]
    fn failed_call_falls_back_without_leaking_the_error() {
        let r = records();
        let leak = supplier(&r);
        let base = template(&r, &leak);
        // Built at run time so no key-shaped string sits in the source.
        let secret = ["sk", "-ant-", "secret-123"].concat();
        let d = finish(base.clone(), Err(anyhow::anyhow!("boom {secret}")), &leak);
        assert_eq!(d.body, base.body);
        assert_eq!(d.source, "template (Claude unavailable)");
        assert!(!format!("{} {:?} {}", d.source, d.note, d.body).contains(&secret));
        assert!(!format!("{} {:?}", d.source, d.note).contains("secret-123"));
    }

    fn all_leaks(r: &Records) -> Vec<Leak> {
        let mut out = scan(r, &Connected { processor: false });
        out.extend(scan(r, &Connected { processor: true }));
        out
    }

    #[test]
    fn drafts_sign_with_owner() {
        let r = records();
        for leak in all_leaks(&r) {
            let d = template(&r, &leak);
            if d.body.starts_with("Hi,") {
                assert!(d.body.contains("Thanks,\nDan\nRidgeline Plumbing"), "{}: {}", leak.id, d.body);
                assert!(!d.body.contains("team"), "{}: {}", leak.id, d.body);
            }
        }
    }

    #[test]
    fn templates_say_dates_like_a_person() {
        let r = records();
        for leak in all_leaks(&r) {
            let body = template(&r, &leak).body.replace("Q-2026-", "Q-");
            let b = body.as_bytes();
            let iso = b.windows(7).any(|w| w[..4].iter().all(u8::is_ascii_digit) && w[4] == b'-' && w[5..].iter().all(u8::is_ascii_digit));
            assert!(!iso, "{}: {body}", leak.id);
        }
        let leaks = scan(&r, &Connected { processor: false });
        let get = |id: &str| template(&r, leaks.iter().find(|l| l.id == id).unwrap()).body;
        assert!(get("supplier-creep").contains("since April 14 our bills"), "{}", get("supplier-creep"));
        assert!(get("card-rate").contains("since June."), "{}", get("card-rate"));
        assert!(get("price-trackfleet-gps").contains("a month in July."), "{}", get("price-trackfleet-gps"));
        let overdue = template(&r, leaks.iter().find(|l| l.id == "overdue").unwrap());
        assert!(overdue.goes_to.iter().any(|(_, d)| d == "INV-1414  $6,200  due September 16"), "{:?}", overdue.goes_to);
        for (_, d) in &overdue.goes_to {
            assert!(!d.contains("2026-"), "{d}");
        }
    }

    #[test]
    fn each_customer_sees_only_their_own_reminder() {
        let r = records();
        let leak = scan(&r, &Connected::default()).into_iter().find(|l| l.id == "overdue").unwrap();
        let d = template(&r, &leak);
        assert_eq!(d.goes_to.len(), leak.draft_facts.len());
        for (customer, line) in &d.goes_to {
            assert!(!d.body.contains(customer.as_str()), "{customer} is in the shared body:\n{}", d.body);
            assert!(!d.body.contains(line.split_whitespace().next().unwrap()), "{line} is in the shared body");
        }
        assert!(d.body.ends_with("Thanks,\nDan\nRidgeline Plumbing"), "{}", d.body);
        assert!(!d.body.contains('$'), "{}", d.body);
    }

    #[test]
    fn duplicate_tool_draft_is_a_note_to_the_team() {
        let r = records();
        let leak = scan(&r, &Connected::default()).into_iter().find(|l| l.id == "duplicate-scheduling").unwrap();
        let d = template(&r, &leak);
        assert_eq!(d.to, "Your team");
        assert_eq!(d.subject, "Which scheduling tool do we keep?");
        assert!(d.body.starts_with("Hi team,"), "{}", d.body);
        assert!(d.body.contains("cancel the other"), "{}", d.body);
        assert!(d.goes_to.is_empty());
    }

    #[test]
    fn no_owner_name_signs_with_the_business() {
        let mut r = records();
        r.business.owner = String::new();
        let leak = supplier(&r);
        let body = template(&r, &leak).body;
        assert!(body.ends_with("Thanks,\nRidgeline Plumbing"), "{body}");
        assert!(!body.contains("\n\nRidgeline"), "{body}");
        let p = prompt(&r, &leak, &template(&r, &leak));
        assert!(p.contains("End with: Thanks, then Ridgeline Plumbing, each on its own line."), "{p}");
        assert!(p.contains("for the owner of Ridgeline Plumbing"), "{p}");
    }

    #[test]
    fn byline_matches_the_tui() {
        let r = records();
        let leak = supplier(&r);
        let base = template(&r, &leak);
        assert_eq!(byline(&base), "Drafted from a template");
        let ok = finish(base.clone(), Ok("Hi, since April 14 we're up 11%.".into()), &leak);
        assert_eq!(byline(&ok), format!("Drafted by Claude ({})", model()));
        let down = finish(base, Err(HttpStatus(529).into()), &leak);
        assert_eq!(byline(&down), "Drafted from a template (Claude unavailable: HTTP 529)");
    }

    /// What the Messages API sends with "stream": true, trimmed to the events that matter.
    const SSE: &str = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\"}}\n\n\
event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n\
event: ping\ndata: {\"type\": \"ping\"}\n\n\
event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi,\\n\\nSince April 14 \"}}\n\n\
event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"we\u{2019}re up 11%.\"}}\n\n\
event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\n\
event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n\
event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";

    #[test]
    fn sse_text_deltas_come_out_in_order() {
        let mut pending = Vec::new();
        let out = parse_sse(&mut pending, SSE.as_bytes()).unwrap();
        assert_eq!(
            out,
            vec![Sse::Text("Hi,\n\nSince April 14 ".into()), Sse::Text("we\u{2019}re up 11%.".into()), Sse::EndTurn, Sse::Stop]
        );
        assert!(pending.is_empty());
    }

    fn texts(events: &[Sse]) -> String {
        events.iter().filter_map(|e| if let Sse::Text(t) = e { Some(t.as_str()) } else { None }).collect()
    }

    #[test]
    fn stream_without_message_stop_fails() {
        let cut = SSE.replace("event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n", "");
        assert!(!cut.contains("message_stop"));
        let mut seen = String::new();
        assert!(read_stream(Trickle(cut.as_bytes(), 7), &mut |t| seen.push_str(t)).is_err());
        assert_eq!(seen, "Hi,\n\nSince April 14 we\u{2019}re up 11%.", "the text still streamed as it came");
    }

    #[test]
    fn stream_cut_off_by_max_tokens_fails() {
        let full = SSE.replace("\"stop_reason\":\"end_turn\"", "\"stop_reason\":\"max_tokens\"");
        assert!(full.contains("max_tokens"));
        assert!(read_stream(Trickle(full.as_bytes(), 7), &mut |_| {}).is_err());
    }

    #[test]
    fn only_end_turn_counts_as_finished() {
        for reason in ["refusal", "stop_sequence", "pause_turn", "tool_use"] {
            let other = SSE.replace("\"stop_reason\":\"end_turn\"", &format!("\"stop_reason\":\"{reason}\""));
            assert!(other.contains(reason));
            assert!(read_stream(Trickle(other.as_bytes(), 7), &mut |_| {}).is_err(), "{reason}");
        }
        // No stop reason at all is not end_turn either.
        let none = SSE.replace("event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n", "");
        assert!(!none.contains("message_delta"));
        assert!(read_stream(Trickle(none.as_bytes(), 7), &mut |_| {}).is_err());
        assert!(read_stream(Trickle(SSE.as_bytes(), 7), &mut |_| {}).is_ok());
    }

    #[test]
    fn last_event_without_a_blank_line_still_counts() {
        let tail = SSE.trim_end();
        assert!(!tail.ends_with("\n\n"));
        let text = read_stream(Trickle(tail.as_bytes(), 9), &mut |_| {}).unwrap();
        assert_eq!(text, "Hi,\n\nSince April 14 we\u{2019}re up 11%.");
    }

    #[test]
    fn data_split_over_lines_is_joined() {
        let two = "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\ndata: \"delta\":{\"type\":\"text_delta\",\"text\":\"Hi\"}}\n\n";
        let mut pending = Vec::new();
        assert_eq!(parse_sse(&mut pending, two.as_bytes()).unwrap(), vec![Sse::Text("Hi".into())]);
    }

    #[test]
    fn request_asks_for_a_stream() {
        let v = request_body("Write it.");
        assert_eq!(v["model"], model());
        assert_eq!(v["stream"], true);
        assert_eq!(v["max_tokens"], 400);
        assert_eq!(v["thinking"]["type"], "between_tools");
        assert_eq!(v["messages"][0]["role"], "user");
        assert_eq!(v["messages"][0]["content"], "Write it.");
    }

    #[test]
    fn sse_events_split_anywhere_still_parse() {
        let bytes = SSE.as_bytes();
        // Every split point, including inside the three-byte apostrophe.
        for size in 1..=bytes.len() {
            let mut pending = Vec::new();
            let mut out = String::new();
            for chunk in bytes.chunks(size) {
                out.push_str(&texts(&parse_sse(&mut pending, chunk).unwrap()));
            }
            assert_eq!(out, "Hi,\n\nSince April 14 we\u{2019}re up 11%.", "chunk size {size}");
        }
    }

    #[test]
    fn sse_with_crlf_line_endings_parses() {
        let crlf = SSE.replace('\n', "\r\n");
        let mut pending = Vec::new();
        let out = texts(&parse_sse(&mut pending, crlf.as_bytes()).unwrap());
        assert_eq!(out, "Hi,\n\nSince April 14 we\u{2019}re up 11%.");
    }

    #[test]
    fn sse_error_event_fails_without_its_text() {
        let err = "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"secret detail\"}}\n\n";
        let mut pending = Vec::new();
        let e = parse_sse(&mut pending, err.as_bytes()).unwrap_err();
        assert!(!e.to_string().contains("secret detail"), "{e}");
    }

    /// Hands out a few bytes per read, like a slow connection.
    struct Trickle<'a>(&'a [u8], usize);

    impl std::io::Read for Trickle<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.1.min(self.0.len()).min(buf.len());
            buf[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }

    #[test]
    fn stream_calls_back_as_text_arrives_and_returns_all_of_it() {
        let mut seen = Vec::new();
        let text = read_stream(Trickle(SSE.as_bytes(), 7), &mut |t| seen.push(t.to_string())).unwrap();
        assert_eq!(text, "Hi,\n\nSince April 14 we\u{2019}re up 11%.");
        assert_eq!(seen.concat(), text);
        assert!(seen.len() >= 2, "{seen:?}");
    }

    #[test]
    fn stream_that_ends_without_text_is_an_error() {
        let only_ping = "event: ping\ndata: {\"type\": \"ping\"}\n\n";
        assert!(read_stream(Trickle(only_ping.as_bytes(), 5), &mut |_| {}).is_err());
    }

    #[test]
    fn no_key_means_the_template_and_no_text_callbacks() {
        // Run under `env -u ANTHROPIC_API_KEY`, so this never reaches the network.
        if std::env::var("ANTHROPIC_API_KEY").is_ok_and(|k| !k.trim().is_empty()) {
            return;
        }
        let r = records();
        let leak = supplier(&r);
        let mut calls = 0;
        let d = draft_live(&r, &leak, &mut |_| calls += 1);
        assert_eq!(d.body, template(&r, &leak).body);
        assert_eq!(calls, 0);
    }

    #[test]
    fn checks_cover_the_body_and_each_customer_line_once() {
        let r = records();
        let leaks = scan(&r, &Connected::default());
        let get = |id: &str| leaks.iter().find(|l| l.id == id).unwrap();
        let s = get("supplier-creep");
        let shown: Vec<Vec<String>> = checks(&template(&r, s), s).into_iter().map(|g| g.into_iter().map(|c| c.text).collect()).collect();
        assert_eq!(shown, vec![vec!["Q-2026-031", "April 14", "11.0%", "$3,996"]]);
        let o = get("overdue");
        let d = template(&r, o);
        let groups = checks(&d, o);
        assert_eq!(groups.len(), 3, "one row per customer: {groups:?}");
        let texts: Vec<&str> = groups[0].iter().map(|c| c.text.as_str()).collect();
        assert_eq!(texts, vec!["INV-1414", "$6,200", "September 16"]);
        let c = groups.concat();
        assert!(c.iter().all(|c| c.ok), "{c:?}");
        assert!(c.iter().any(|c| c.text == "INV-1414") && c.iter().any(|c| c.text == "September 16"), "{c:?}");
        let unique: std::collections::HashSet<&str> = c.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(unique.len(), c.len(), "no repeats: {c:?}");
    }

    #[test]
    fn every_template_check_is_green() {
        for week in [1, 2] {
            let r = Records::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline"), week).unwrap();
            for processor in [false, true] {
                for leak in scan(&r, &Connected { processor }) {
                    let d = template(&r, &leak);
                    let c = checks(&d, &leak).concat();
                    assert!(c.iter().all(|c| c.ok), "{} week {week}: {c:?}", leak.id);
                }
            }
        }
        // Week two's supplier note checks the credit it thanks them for.
        let r = Records::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline"), 2).unwrap();
        let s = supplier(&r);
        let c = checks(&template(&r, &s), &s).concat();
        assert!(c.iter().any(|c| c.text == "$3,996" && c.ok), "{c:?}");
    }

    #[test]
    fn prompt_signs_as_the_owner() {
        let r = records();
        let leak = supplier(&r);
        let p = prompt(&r, &leak, &template(&r, &leak));
        assert!(p.contains("End with: Thanks, then Dan, then Ridgeline Plumbing, each on its own line."), "{p}");
    }
}
