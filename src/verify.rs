//! Checks a drafted message against the facts it was given, so a model can't
//! put a number in the owner's mouth that isn't in the records.

const MONTHS: [(&str, &str); 12] = [
    ("Jan", "January"),
    ("Feb", "February"),
    ("Mar", "March"),
    ("Apr", "April"),
    ("May", "May"),
    ("Jun", "June"),
    ("Jul", "July"),
    ("Aug", "August"),
    ("Sep", "September"),
    ("Oct", "October"),
    ("Nov", "November"),
    ("Dec", "December"),
];

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    /// Whole dollars.
    Money(i64),
    /// Percent, e.g. 11.0 for "11.0%".
    Pct(f64),
    /// Month, day, and the year when the text gave one.
    Date(u32, u32, Option<i32>),
    /// Year and month with no day: "2026-06" or "June 2026".
    YearMonth(i32, u32),
    Id(String),
}

#[derive(Debug, Clone)]
struct Token {
    kind: Kind,
    text: String,
}

fn month_at(s: &[char], i: usize) -> Option<(u32, usize)> {
    if i > 0 && s[i - 1].is_alphanumeric() {
        return None;
    }
    let rest: String = s[i..].iter().take(9).collect();
    for (n, (short, long)) in MONTHS.iter().enumerate() {
        let sept = if n == 8 { "Sept" } else { "" };
        for name in [long, sept, short] {
            if name.is_empty() {
                continue;
            }
            if rest.starts_with(name) {
                let end = name.len();
                if rest[end..].chars().next().is_some_and(|c| c.is_alphabetic()) {
                    continue;
                }
                return Some((n as u32 + 1, end));
            }
        }
    }
    None
}

fn digits(s: &[char], i: usize) -> usize {
    s[i..].iter().take_while(|c| c.is_ascii_digit()).count()
}

fn num(s: &[char], i: usize, n: usize) -> i64 {
    s[i..i + n].iter().collect::<String>().parse().unwrap_or(0)
}

fn tokenize(text: &str) -> Vec<Token> {
    let s: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        let start = i;
        let prev_alnum = i > 0 && s[i - 1].is_alphanumeric();
        let push = |kind: Kind, end: usize, out: &mut Vec<Token>| {
            out.push(Token { kind, text: s[start..end].iter().collect() });
        };
        if c == '$' && digits(&s, i + 1) > 0 {
            let mut j = i + 1;
            while j < s.len() && (s[j].is_ascii_digit() || (s[j] == ',' && j + 1 < s.len() && s[j + 1].is_ascii_digit())) {
                j += 1;
            }
            let whole: String = s[i + 1..j].iter().filter(|c| **c != ',').collect();
            let mut v: f64 = whole.parse().unwrap_or(0.0);
            if j + 1 < s.len() && s[j] == '.' && s[j + 1].is_ascii_digit() {
                let f = digits(&s, j + 1);
                v += format!("0.{}", s[j + 1..j + 1 + f].iter().collect::<String>()).parse::<f64>().unwrap_or(0.0);
                j += 1 + f;
            }
            push(Kind::Money(v.round() as i64), j, &mut out);
            i = j;
        } else if c.is_ascii_digit() && !prev_alnum && digits(&s, i) == 4 && s.get(i + 4) == Some(&'-') && digits(&s, i + 5) == 2 {
            let (y, m) = (num(&s, i, 4) as i32, num(&s, i + 5, 2) as u32);
            if s.get(i + 7) == Some(&'-') && digits(&s, i + 8) == 2 {
                push(Kind::Date(m, num(&s, i + 8, 2) as u32, Some(y)), i + 10, &mut out);
                i += 10;
            } else {
                push(Kind::YearMonth(y, m), i + 7, &mut out);
                i += 7;
            }
        } else if c.is_ascii_digit() && !prev_alnum {
            let mut j = i + digits(&s, i);
            if j + 1 < s.len() && s[j] == '.' && s[j + 1].is_ascii_digit() {
                j += 1 + digits(&s, j + 1);
            }
            let v: f64 = s[i..j].iter().collect::<String>().parse().unwrap_or(0.0);
            let k = if s.get(j) == Some(&' ') { j + 1 } else { j };
            let word: String = s[k..].iter().take(7).collect();
            let sign_end = if s.get(k) == Some(&'%') {
                Some(k + 1)
            } else if word == "percent" && !s.get(k + 7).is_some_and(|c| c.is_alphabetic()) {
                Some(k + 7)
            } else {
                None
            };
            if let Some(end) = sign_end {
                push(Kind::Pct(v), end, &mut out);
                i = end;
            } else {
                i = j;
            }
        } else if c.is_ascii_uppercase() && !prev_alnum {
            // Ids like Q-2026-031 or INV-1420, and month names.
            let letters = s[i..].iter().take_while(|c| c.is_ascii_uppercase()).count();
            if (1..=4).contains(&letters) && s.get(i + letters) == Some(&'-') && digits(&s, i + letters + 1) > 0 {
                let mut j = i + letters + 1;
                while j < s.len() && (s[j].is_ascii_digit() || (s[j] == '-' && j + 1 < s.len() && s[j + 1].is_ascii_digit())) {
                    j += 1;
                }
                push(Kind::Id(s[i..j].iter().collect()), j, &mut out);
                i = j;
                continue;
            }
            if let Some((m, len)) = month_at(&s, i) {
                let mut j = i + len;
                if s.get(j) == Some(&'.') {
                    j += 1;
                }
                if s.get(j) == Some(&' ') {
                    let d = digits(&s, j + 1);
                    if d == 4 {
                        push(Kind::YearMonth(num(&s, j + 1, 4) as i32, m), j + 5, &mut out);
                        i = j + 5;
                        continue;
                    }
                    if (1..=2).contains(&d) {
                        let day = num(&s, j + 1, d) as u32;
                        let mut end = j + 1 + d;
                        let mut year = None;
                        // Skip an ordinal suffix, then an optional ", 2026".
                        let suf: String = s[end..].iter().take(2).collect();
                        if ["st", "nd", "rd", "th"].contains(&suf.as_str()) {
                            end += 2;
                        }
                        if s.get(end) == Some(&',') && s.get(end + 1) == Some(&' ') && digits(&s, end + 2) == 4 {
                            year = Some(num(&s, end + 2, 4) as i32);
                            end += 6;
                        }
                        push(Kind::Date(m, day, year), end, &mut out);
                        i = end;
                        continue;
                    }
                }
            }
            i += 1;
        } else {
            i += 1;
        }
    }
    out
}

fn supported(t: &Token, facts: &[Token]) -> bool {
    match &t.kind {
        Kind::Id(id) => facts.iter().any(|f| matches!(&f.kind, Kind::Id(q) if q == id)),
        Kind::Money(m) => facts.iter().any(|f| f.kind == Kind::Money(*m)),
        Kind::Pct(p) => facts.iter().any(|f| matches!(f.kind, Kind::Pct(q) if (p - q).abs() <= 0.05)),
        Kind::Date(m, d, y) => facts.iter().any(|f| match f.kind {
            Kind::Date(fm, fd, fy) => fm == *m && fd == *d && (y.is_none() || fy == *y),
            _ => false,
        }),
        Kind::YearMonth(y, m) => facts.iter().any(|f| match f.kind {
            Kind::YearMonth(fy, fm) | Kind::Date(fm, _, Some(fy)) => fy == *y && fm == *m,
            _ => false,
        }),
    }
}

/// One figure from a draft (an amount, percent, date or id) as written, and
/// whether the records back it.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    pub text: String,
    pub ok: bool,
}

/// Every figure in `body`, in the order it appears, each checked against the facts.
pub fn tokens(body: &str, facts: &[(String, String)]) -> Vec<Checked> {
    let fact_tokens: Vec<Token> = facts.iter().flat_map(|(_, v)| tokenize(v)).collect();
    tokenize(body)
        .into_iter()
        .map(|t| Checked { ok: supported(&t, &fact_tokens), text: t.text })
        .collect()
}

/// Ok when the body is safe to show. Err carries the one-line note for the owner.
pub fn check(body: &str, facts: &[(String, String)]) -> Result<(), String> {
    if body.contains('—') || body.contains('–') {
        return Err("Claude's draft used a dash we don't allow. Showing the template.".into());
    }
    if body.split_whitespace().count() > 120 {
        return Err("Claude's draft ran over 120 words. Showing the template.".into());
    }
    match tokens(body, facts).into_iter().find(|c| !c.ok) {
        Some(bad) => Err(format!("Claude's draft mentioned {}, which isn't in the records. Showing the template.", bad.text)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn supplier() -> Vec<(String, String)> {
        [
            ("quote_id", "Q-2026-031"),
            ("overcharge_total", "$4,089"),
            ("average_increase", "11.0%"),
            ("first_overcharge", "2026-04-14"),
            ("jobs_affected", "184"),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
    }

    fn card() -> Vec<(String, String)> {
        [("rate_before", "2.4%"), ("rate_now", "2.9%"), ("since", "2026-06"), ("extra_per_year", "$6,150")]
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn overdue() -> Vec<(String, String)> {
        vec![("Hale Homes".into(), "INV-1420 $6,200 due 2026-09-17".into())]
    }

    fn note(token: &str) -> String {
        format!("Claude's draft mentioned {token}, which isn't in the records. Showing the template.")
    }

    #[test]
    fn good_draft_passes() {
        let f = supplier();
        assert!(check("Since April 14 we've paid about 11% over quote Q-2026-031, $4,089.08 so far.", &f).is_ok());
    }

    #[test]
    fn realistic_supplier_draft_passes() {
        let f = supplier();
        let body = "Hi,\n\nOur bills on quote Q-2026-031 have run about 11.0% higher since Apr 14, 2026. It adds up to $4,089 across 184 jobs.\n\nCan you honor the quoted pricing and credit the difference?\n\nThanks,\nDan\nRidgeline Plumbing";
        assert_eq!(check(body, &f), Ok(()));
    }

    #[test]
    fn realistic_card_draft_passes() {
        let f = card();
        let body = "Hi,\n\nOur rate climbed from 2.4% to 2.9% in June 2026. That is about $6,150 a year in extra fees. Can you explain the change?\n\nThanks,\nDan\nRidgeline Plumbing";
        assert_eq!(check(body, &f), Ok(()));
    }

    #[test]
    fn reformatted_true_values_pass() {
        let f = supplier();
        for body in ["Paid $4,089.00 so far.", "Up 11% since 2026-04-14.", "Since April 14th.", "Since Apr. 14."] {
            assert_eq!(check(body, &f), Ok(()), "{body}");
        }
        assert_eq!(check("Overdue INV-1420, $6,200, due September 17.", &overdue()), Ok(()));
    }

    #[test]
    fn ids_must_match_a_whole_token() {
        assert_eq!(check("Quote Q-2026-03", &supplier()).unwrap_err(), note("Q-2026-03"));
        assert_eq!(check("Quote Q-2026-031", &supplier()), Ok(()));
        assert!(check("Invoice INV-14", &overdue()).is_err());
        assert_eq!(check("Invoice INV-1420.", &overdue()), Ok(()));
    }

    #[test]
    fn sept_is_september() {
        assert_eq!(check("Due Sept 17.", &overdue()), Ok(()));
        assert!(check("Due Sept 18.", &overdue()).is_err());
    }

    #[test]
    fn percent_word_and_spaced_sign_are_percentages() {
        let f = supplier();
        assert_eq!(check("About 11 percent higher.", &f), Ok(()));
        assert_eq!(check("About 11.0 % higher.", &f), Ok(()));
        assert_eq!(check("About 12 percent higher.", &f).unwrap_err(), note("12 percent"));
        assert!(check("About 12.0 % higher.", &f).is_err());
    }

    #[test]
    fn invented_amount_fails() {
        assert_eq!(check("That's $4,200 so far.", &supplier()).unwrap_err(), note("$4,200"));
    }

    #[test]
    fn wrong_percent_fails() {
        assert_eq!(check("About 12% higher.", &supplier()).unwrap_err(), note("12%"));
    }

    #[test]
    fn wrong_quote_id_fails() {
        assert_eq!(check("Quote Q-2026-099", &supplier()).unwrap_err(), note("Q-2026-099"));
    }

    #[test]
    fn wrong_date_fails() {
        assert_eq!(check("since May 2", &supplier()).unwrap_err(), note("May 2"));
        assert!(check("since 2025-04-14", &supplier()).is_err());
        assert!(check("since April 14, 2025", &supplier()).is_err());
    }

    #[test]
    fn wrong_month_for_year_month_fact_fails() {
        assert!(check("Since July 2026.", &card()).is_err());
    }

    #[test]
    fn bare_month_and_plain_numbers_are_not_checked() {
        assert_eq!(check("We noticed it in June, across 200 jobs.", &supplier()), Ok(()));
    }

    #[test]
    fn dashes_fail() {
        let msg = "Claude's draft used a dash we don't allow. Showing the template.";
        assert_eq!(check("Hi — quick note", &supplier()).unwrap_err(), msg);
        assert_eq!(check("Hi – quick note", &supplier()).unwrap_err(), msg);
    }

    fn list(checked: &[Checked]) -> Vec<(&str, bool)> {
        checked.iter().map(|c| (c.text.as_str(), c.ok)).collect()
    }

    #[test]
    fn tokens_come_in_body_order_with_their_verdict() {
        let body = "Our bills on quote Q-2026-031 have run about 11.0% higher since Apr 14, 2026. It adds up to $4,089 across 184 jobs.";
        assert_eq!(
            list(&tokens(body, &supplier())),
            vec![("Q-2026-031", true), ("11.0%", true), ("Apr 14, 2026", true), ("$4,089", true)]
        );
    }

    #[test]
    fn bad_draft_marks_only_the_invented_figures() {
        let body = "Since April 14 we paid 12% over quote Q-2026-031, about $4,200.";
        assert_eq!(
            list(&tokens(body, &supplier())),
            vec![("April 14", true), ("12%", false), ("Q-2026-031", true), ("$4,200", false)]
        );
        // check names the first one that failed, as before.
        assert_eq!(check(body, &supplier()).unwrap_err(), note("12%"));
    }

    #[test]
    fn no_figures_means_no_tokens() {
        assert!(tokens("Which tool do we keep?", &supplier()).is_empty());
    }

    #[test]
    fn long_draft_fails() {
        assert_eq!(
            check(&"word ".repeat(121), &supplier()).unwrap_err(),
            "Claude's draft ran over 120 words. Showing the template."
        );
        assert!(check(&"word ".repeat(120), &supplier()).is_ok());
    }
}
