//! Drafts the fix in the owner's voice. This is the only place a model is used.
//! With ANTHROPIC_API_KEY set it calls Claude; otherwise it fills a template,
//! so the tool always works offline.

use crate::data::Records;
use crate::model::{Fix, Leak};
use anyhow::{bail, Result};
use serde_json::json;

pub struct Draft {
    pub to: String,
    pub subject: String,
    pub body: String,
    pub source: String,
}

pub fn draft(r: &Records, leak: &Leak) -> Draft {
    let base = template(r, leak);
    match std::env::var("ANTHROPIC_API_KEY") {
        Ok(key) if !key.trim().is_empty() => match with_claude(&key, r, leak, &base) {
            Ok(body) => Draft { body, source: format!("Claude ({})", model()), ..base },
            Err(e) => Draft { source: format!("template (Claude unavailable: {e})"), ..base },
        },
        _ => base,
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

fn template(r: &Records, leak: &Leak) -> Draft {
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
    Draft { to, subject, body, source: "template (set ANTHROPIC_API_KEY to draft with Claude)".into() }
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
        bail!("HTTP {}", resp.status());
    }
    let v: serde_json::Value = resp.json()?;
    match v["content"][0]["text"].as_str() {
        Some(t) => Ok(t.trim().to_string()),
        None => bail!("unexpected response"),
    }
}
