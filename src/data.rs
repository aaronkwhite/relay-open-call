//! Loads a business's records from a folder of CSV files.
#![allow(dead_code)] // Structs mirror the full CSV schema; not every column is used yet.

use anyhow::{Context, Result};
use chrono::NaiveDate;
use serde::{de::DeserializeOwned, Deserialize};
use std::path::{Path, PathBuf};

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

    /// The brief's first line: "Morning, Dana." or, with no owner on record, "Morning."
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
}

impl Records {
    pub fn load(dir: &Path) -> Result<Self> {
        let business: Vec<Business> = read(dir, "business.csv")?;
        let business = business.into_iter().next().context("business.csv is empty")?;
        Ok(Self {
            dir: dir.to_path_buf(),
            business,
            jobs: read(dir, "jobs.csv")?,
            invoices: read(dir, "invoices.csv")?,
            bills: read(dir, "bills.csv")?,
            quotes: read(dir, "quotes.csv")?,
            transactions: read(dir, "transactions.csv")?,
            fee_history: read(dir, "fee_history.csv")?,
            processor: read(dir, "processor_statements.csv")?,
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
        Records::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("data/ridgeline")).unwrap()
    }

    #[test]
    fn business_has_owner() {
        assert_eq!(records().business.owner, "Dana Ortiz");
        assert_eq!(records().business.greeting(), "Morning, Dana.");
    }

    #[test]
    fn owner_is_optional() {
        let csv = "name,trade,employees,as_of\nRidgeline Plumbing,plumbing,6,2026-12-01\n";
        let b: Business = csv::Reader::from_reader(csv.as_bytes()).deserialize().next().unwrap().unwrap();
        assert_eq!(b.owner, "");
        assert_eq!(b.greeting(), "Morning.");
    }
}
