//! Drafts the fix in the owner's voice. This is the only place a model is used.
//! With ANTHROPIC_API_KEY set it calls Claude; otherwise it fills a template,
//! so the tool always works offline.

use crate::data::Records;
use crate::model::{Fix, Leak};
use anyhow::{bail, Result};
use serde_json::json;

#[derive(Clone)]
pub struct Draft {
    pub to: String,
    pub subject: String,
    pub body: String,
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

fn owner(r: &Records) -> String {
    format!("{} team", r.business.name)
}

pub(crate) fn template(r: &Records, leak: &Leak) -> Draft {
    let sign = format!("Thanks,\n{}", owner(r));
    let (to, subject, body) = match leak.fix {
        Fix::SupplierNote => (
            fact(leak, "vendor").to_string(),
            format!("Pricing on quote {}", fact(leak, "quote_id")),
            format!(
                "Hi,\n\nWe've been pricing jobs from quote {q}, and since {first} our bills have come in about {inc} higher on the same items. That's {total} across {jobs} jobs so far.\n\nCan you honor the quoted pricing on those lines and credit the difference? If the quote needs to change going forward, please send an updated one so we can price new jobs correctly.\n\n{sign}",
                q = fact(leak, "quote_id"),
                first = fact(leak, "first_overcharge"),
                inc = fact(leak, "average_increase"),
                total = fact(leak, "overcharge_total"),
                jobs = fact(leak, "jobs_affected"),
            ),
        ),
        Fix::ProcessorReview => (
            "Card processor".into(),
            "Question about our processing rate".into(),
            format!(
                "Hi,\n\nOur effective rate has gone from {} to {} since {}. That's about {} a year more in fees. Can you walk us through what changed and return us to our previous pricing?\n\n{sign}",
                fact(leak, "rate_before"),
                fact(leak, "rate_now"),
                fact(leak, "since"),
                fact(leak, "extra_per_year"),
            ),
        ),
        Fix::PaymentReminders => {
            let list: Vec<String> = leak.draft_facts.iter().map(|(c, d)| format!("  {c}: {d}")).collect();
            (
                format!("{} customers", leak.draft_facts.len()),
                "Friendly reminder: invoice past due".into(),
                format!(
                    "Hi,\n\nJust a friendly reminder that your invoice from us is past due. We've attached it again with a link to pay online. If you've already sent payment, thank you, and please ignore this.\n\nReach out with any questions.\n\n{sign}\n\nSending to:\n{}",
                    list.join("\n")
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
        Fix::CancelOrRenegotiate => (
            fact(leak, "merchant").to_string(),
            "Our subscription pricing".into(),
            if fact(leak, "merchant").is_empty() {
                format!("Reminder to confirm with the team which tool you use, then cancel {}.", fact(leak, "cancel"))
            } else {
                format!(
                    "Hi,\n\nOur price went from {} to {} a month in {}. We'd like to stay, but we need to get back to our previous rate. Is that something you can do?\n\n{sign}",
                    fact(leak, "old_price"),
                    fact(leak, "new_price"),
                    fact(leak, "since"),
                )
            },
        ),
    };
    Draft { to, subject, body, source: "template (set ANTHROPIC_API_KEY to draft with Claude)".into(), note: None }
}

fn with_claude(key: &str, r: &Records, leak: &Leak, base: &Draft) -> Result<String> {
    let facts: Vec<String> = leak.draft_facts.iter().map(|(k, v)| format!("- {k}: {v}")).collect();
    let prompt = format!(
        "You write short business messages for the owner of {name}, a {employees}-person {trade} company.\n\
         Write the body of a message to: {to}. Subject: {subject}.\n\
         Purpose: {fix:?}. Finding: {headline}\n\
         Facts you may use (use only these, never invent numbers):\n{facts}\n\n\
         Rules: sound like a busy small business owner, plain and friendly, under 120 words, \
         short sentences, no em dashes, no AI-sounding phrases, no placeholders. \
         End with: Thanks, then {sign}. Return only the message body.",
        name = r.business.name,
        employees = r.business.employees,
        trade = r.business.trade,
        to = base.to,
        subject = base.subject,
        fix = leak.fix,
        headline = leak.headline,
        facts = facts.join("\n"),
        sign = owner(r),
    );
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
        Records::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline")).expect("sample data loads")
    }

    fn supplier(r: &Records) -> Leak {
        scan(r, &Connected { processor: false }).into_iter().find(|l| l.id == "supplier-creep").unwrap()
    }

    #[test]
    fn every_template_passes_its_own_check() {
        let r = records();
        for processor in [false, true] {
            for leak in scan(&r, &Connected { processor }) {
                let d = template(&r, &leak);
                assert_eq!(crate::verify::check(&d.body, &leak.draft_facts), Ok(()), "{} (processor {processor})", leak.id);
            }
        }
    }

    #[test]
    fn good_claude_text_is_used() {
        let r = records();
        let leak = supplier(&r);
        let text = "Hi,\n\nSince April 14 our bills on quote Q-2026-031 are about 11% higher. That's $4,089 so far.\n\nThanks,\nRidgeline team";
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
        let d = finish(base.clone(), Err(anyhow::anyhow!("boom sk-ant-secret-123")), &leak);
        assert_eq!(d.body, base.body);
        assert_eq!(d.source, "template (Claude unavailable)");
        assert!(!format!("{} {:?}", d.source, d.note).contains("sk-ant"));
    }
}
