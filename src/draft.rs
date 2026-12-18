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
    let base = template(r, leak);
    match std::env::var("ANTHROPIC_API_KEY") {
        Ok(key) if !key.trim().is_empty() => {
            let claude = with_claude(&key, r, leak, &base);
            finish(base, claude, leak)
        }
        _ => base,
    }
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
            // Each fact reads "INV-1420 $6,200 due 2026-09-17"; the date is said the owner's way.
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

/// Who wrote the draft, in the owner's words. The CLI and `leaks ui` both show this.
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

fn with_claude(key: &str, r: &Records, leak: &Leak, base: &Draft) -> Result<String> {
    let prompt = prompt(r, leak, base);
    let resp = reqwest::blocking::Client::new()
        .post("https://api.anthropic.com/v1/messages")
        .header("x-api-key", key)
        .header("anthropic-version", "2023-06-01")
        .timeout(std::time::Duration::from_secs(30))
        .json(&json!({
            "model": model(),
            "max_tokens": 400,
            "messages": [{"role": "user", "content": prompt}],
        }))
        .send()?;
    if !resp.status().is_success() {
        return Err(HttpStatus(resp.status().as_u16()).into());
    }
    let v: serde_json::Value = resp.json()?;
    match v["content"][0]["text"].as_str() {
        Some(t) => Ok(t.trim().to_string()),
        None => bail!("unexpected response"),
    }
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
        assert!(d.body.contains("We received your $4,089 credit."), "{}", d.body);
        assert!(!d.body.contains("credit the difference"), "{}", d.body);
        let week_one = template(&records(), &supplier(&records()));
        assert!(week_one.body.contains("credit the difference"), "{}", week_one.body);
    }

    #[test]
    fn good_claude_text_is_used() {
        let r = records();
        let leak = supplier(&r);
        let text = "Hi,\n\nSince April 14 our bills on quote Q-2026-031 are about 11% higher. That's $4,089 so far.\n\nThanks,\nDan\nRidgeline Plumbing";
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
        assert!(overdue.goes_to.iter().any(|(_, d)| d == "INV-1420  $6,200  due September 17"), "{:?}", overdue.goes_to);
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

    #[test]
    fn prompt_signs_as_the_owner() {
        let r = records();
        let leak = supplier(&r);
        let p = prompt(&r, &leak, &template(&r, &leak));
        assert!(p.contains("End with: Thanks, then Dan, then Ridgeline Plumbing, each on its own line."), "{p}");
    }
}
