//! Loads a business's records from a folder of CSV files.
#![allow(dead_code)] // Structs mirror the full CSV schema; not every column is used yet.

use anyhow::{bail, Context, Result};
use chrono::{Duration, NaiveDate};
use serde::{de::DeserializeOwned, Deserialize};
use std::path::{Path, PathBuf};

/// The folder, next to week one's files, that holds the following week's rows.
const WEEK_TWO: &str = "week2";

#[derive(Debug, Clone, Deserialize)]
pub struct Business {
    pub name: String,
    /// Optional. Without it, greetings and sign-offs use the business name.
    #[serde(default)]
    pub owner: String,
    pub trade: String,
    pub employees: u32,
    pub as_of: NaiveDate,
}

impl Business {
    /// What the owner goes by: the first word of `owner`.
    pub fn first_name(&self) -> &str {
        self.owner.split_whitespace().next().unwrap_or("")
    }

    /// The brief's first line: "Morning, Dan." or, with no owner on record, "Morning."
    pub fn greeting(&self) -> String {
        match self.first_name() {
            "" => "Morning.".into(),
            first => format!("Morning, {first}."),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Job {
    pub job_id: String,
    pub date: NaiveDate,
    pub customer: String,
    pub kind: String,
    pub price: f64,
    pub service_fee: f64,
    pub labor_hours: f64,
    pub labor_cost: f64,
    pub materials_cost: f64,
    pub quote_id: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Invoice {
    pub invoice_id: String,
    pub job_id: String,
    pub customer: String,
    pub issued: NaiveDate,
    pub due: NaiveDate,
    pub amount: f64,
    #[serde(deserialize_with = "opt_date")]
    pub paid: Option<NaiveDate>,
    pub method: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BillLine {
    pub bill_id: String,
    pub vendor: String,
    pub bill_date: NaiveDate,
    pub job_id: String,
    pub sku: String,
    pub description: String,
    pub qty: f64,
    pub unit_price: f64,
    pub line_total: f64,
}

/// A bill that has come in but isn't paid yet. Detection reads only paid bills.
#[derive(Debug, Clone, Deserialize)]
pub struct ScheduledLine {
    pub bill_id: String,
    pub vendor: String,
    pub bill_date: NaiveDate,
    pub pay_on: NaiveDate,
    pub sku: String,
    pub description: String,
    pub qty: f64,
    pub unit_price: f64,
    pub line_total: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct QuoteLine {
    pub quote_id: String,
    pub vendor: String,
    pub sku: String,
    pub description: String,
    pub unit_price: f64,
    pub quote_date: NaiveDate,
    pub valid_until: NaiveDate,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Transaction {
    pub date: NaiveDate,
    pub description: String,
    pub amount: f64,
    pub category: String,
    pub counterparty: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ProcessorStatement {
    pub month: String,
    pub gross_card_sales: f64,
    pub fees: f64,
    pub effective_rate: f64,
    pub new_fee_lines: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct FeeChange {
    pub effective_date: NaiveDate,
    pub fee_name: String,
    pub amount: f64,
}

/// Everything the bank already sees, plus sources the owner may connect.
#[derive(Debug, Clone)]
pub struct Records {
    pub dir: PathBuf,
    pub business: Business,
    pub jobs: Vec<Job>,
    pub invoices: Vec<Invoice>,
    pub bills: Vec<BillLine>,
    pub quotes: Vec<QuoteLine>,
    pub transactions: Vec<Transaction>,
    pub fee_history: Vec<FeeChange>,
    /// Only available once the owner connects their card processor.
    pub processor: Vec<ProcessorStatement>,
    /// Bills received and not yet paid. Optional: empty when the folder has none.
    pub scheduled: Vec<ScheduledLine>,
    /// 1 for the records as they are, 2 once the following week has come in.
    pub week: u8,
}

impl Records {
    /// The records as of `week`. Week 2 adds the rows in `week2/` and moves the
    /// as-of date forward 7 days. Week one's files are never changed.
    pub fn load(dir: &Path, week: u8) -> Result<Self> {
        let business: Vec<Business> = read(dir, "business.csv")?;
        let mut business = business.into_iter().next().context("business.csv is empty")?;
        let mut transactions: Vec<Transaction> = read(dir, "transactions.csv")?;
        if week >= 2 {
            if !dir.join(WEEK_TWO).is_dir() {
                bail!("These records have no second week. Run leaks reset.");
            }
            transactions.extend(read::<Transaction>(&dir.join(WEEK_TWO), "transactions.csv")?);
            business.as_of += Duration::days(7);
        }
        Ok(Self {
            dir: dir.to_path_buf(),
            business,
            jobs: read(dir, "jobs.csv")?,
            invoices: read(dir, "invoices.csv")?,
            bills: read(dir, "bills.csv")?,
            quotes: read(dir, "quotes.csv")?,
            transactions,
            fee_history: read(dir, "fee_history.csv")?,
            processor: read(dir, "processor_statements.csv")?,
            scheduled: if dir.join("scheduled.csv").is_file() { read(dir, "scheduled.csv")? } else { Vec::new() },
            week: week.max(1),
        })
    }

    pub fn job(&self, id: &str) -> Option<&Job> {
        self.jobs.iter().find(|j| j.job_id == id)
    }
}

fn read<T: DeserializeOwned>(dir: &Path, name: &str) -> Result<Vec<T>> {
    let path = dir.join(name);
    let mut rdr = csv::Reader::from_path(&path)
        .with_context(|| format!("could not open {}", path.display()))?;
    rdr.deserialize()
        .collect::<Result<Vec<T>, _>>()
        .with_context(|| format!("could not parse {}", path.display()))
}

fn opt_date<'de, D>(d: D) -> Result<Option<NaiveDate>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let s = String::deserialize(d)?;
    if s.trim().is_empty() {
        return Ok(None);
    }
    NaiveDate::parse_from_str(&s, "%Y-%m-%d")
        .map(Some)
        .map_err(serde::de::Error::custom)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn records() -> Records {
        Records::load(&dir(), 1).unwrap()
    }

    fn dir() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline")
    }

    #[test]
    fn week_two_adds_rows_and_moves_as_of() {
        let one = records();
        let two = Records::load(&dir(), 2).unwrap();
        assert_eq!(one.week, 1);
        assert_eq!(two.week, 2);
        assert_eq!(one.business.as_of.to_string(), "2026-12-01");
        assert_eq!(two.business.as_of.to_string(), "2026-12-08");
        assert_eq!(two.transactions.len(), one.transactions.len() + 14);
        let added = &two.transactions[one.transactions.len()..];
        assert!(added.iter().all(|t| t.date > one.business.as_of && t.date <= two.business.as_of));
        assert_eq!(two.invoices.len(), one.invoices.len());
        assert_eq!(two.bills.len(), one.bills.len());
    }

    #[test]
    fn scheduled_bill_is_loaded() {
        let r = records();
        assert_eq!(r.scheduled.len(), 4);
        assert!(r.scheduled.iter().all(|s| s.bill_id == "B-1802" && s.vendor == "Metro Supply"));
        assert_eq!(r.scheduled[0].pay_on.to_string(), "2026-12-04");
    }

    #[test]
    fn week_two_without_its_folder_says_so() {
        let tmp = std::env::temp_dir().join(format!("leaks-data-noweek2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        for f in std::fs::read_dir(dir()).unwrap() {
            let p = f.unwrap().path();
            if p.is_file() && p.extension().is_some_and(|e| e == "csv") && !p.ends_with("scheduled.csv") {
                std::fs::copy(&p, tmp.join(p.file_name().unwrap())).unwrap();
            }
        }
        let one = Records::load(&tmp, 1).map(|r| r.scheduled.len());
        let err = Records::load(&tmp, 2).unwrap_err();
        std::fs::remove_dir_all(&tmp).unwrap();
        assert_eq!(one.unwrap(), 0, "scheduled.csv is optional");
        assert_eq!(format!("{err:#}"), "These records have no second week. Run leaks reset.");
    }

    #[test]
    fn business_has_owner() {
        assert_eq!(records().business.owner, "Dan Ortiz");
        assert_eq!(records().business.greeting(), "Morning, Dan.");
    }

    #[test]
    fn owner_is_optional() {
        let csv = "name,trade,employees,as_of\nRidgeline Plumbing,plumbing,6,2026-12-01\n";
        let b: Business = csv::Reader::from_reader(csv.as_bytes()).deserialize().next().unwrap().unwrap();
        assert_eq!(b.owner, "");
        assert_eq!(b.greeting(), "Morning.");
    }
}
