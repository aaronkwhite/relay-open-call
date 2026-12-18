#!/usr/bin/env python3
"""Generate 12 months of sample records for a fictional plumbing business.

Ridgeline Plumbing is invented, and so are its owner, suppliers and customers.
The data has five leaks planted in it, surrounded by ordinary noise that a
good detector should leave alone. Output is deterministic (fixed seed).

    python3 scripts/generate_data.py            # writes data/ridgeline/

It also writes the week after the as-of date, for `leeks next-week`:
scheduled.csv (bills received but not yet paid) and week2/transactions.csv.
Neither changes the week-one files, and neither draws from the random seed.
"""

import csv
import random
from datetime import date, timedelta
from pathlib import Path

SEED = 20261218
START = date(2025, 12, 1)
END = date(2026, 11, 30)
AS_OF = date(2026, 12, 1)
OUT = Path(__file__).resolve().parent.parent / "data" / "ridgeline"

rng = random.Random(SEED)

LAST_NAMES = [
    "Alvarez", "Baker", "Carter", "Dawson", "Ellis", "Fernandez", "Garcia", "Hughes",
    "Iverson", "Jensen", "Kim", "Larkin", "Morales", "Nguyen", "Okafor", "Patel",
    "Quinn", "Rossi", "Schmidt", "Thompson", "Underwood", "Vasquez", "Walsh", "Yates",
    "Zimmerman", "Brooks", "Chen", "Diaz", "Foster", "Grant", "Hayes", "Lopez",
    "Murphy", "Novak", "Ortiz", "Price", "Reed", "Sullivan", "Turner", "Wong",
]
COMMERCIAL = [
    "Birchwood HOA", "Delmont Dental", "Eastside Deli", "Greenleaf Apartments",
    "Hollis Bakery", "Juniper Court Condos", "Kemper Auto Body", "Maple Row Townhomes",
    "Oakridge Church", "Quarry Street Cafe", "Sterling Gym", "Underwood Law",
    "Valley Pet Clinic", "Zimmer Brewing", "Patel Residence",
]
STREETS = ["Elm", "Cedar", "Ridge", "Lake", "Hill", "Pine", "Willow", "Main", "Park", "Oak"]
CUSTOMERS = sorted({f"{n} ({rng.randint(100, 9900)} {rng.choice(STREETS)} St)" for n in LAST_NAMES for _ in range(8)}) + COMMERCIAL

# Supplier price agreement from Metro Supply, used to price fixed-price jobs.
METRO_QUOTE = "Q-2026-031"
METRO_ITEMS = {
    "CU-ELB-075": ("3/4in copper elbow", 4.20),
    "CU-TEE-075": ("3/4in copper tee", 5.10),
    "CU-CPL-075": ("3/4in copper coupling", 2.85),
    "CU-PIPE-10": ("3/4in type L copper pipe, 10ft", 38.50),
}
METRO_QUOTE_DATE = date(2026, 3, 2)
METRO_VALID_UNTIL = date(2026, 4, 1)
METRO_CREEP_FROM = date(2026, 4, 15)
METRO_CREEP = 1.11  # billed 11% above the quote after it expired

# Noise: Summit raises PEX prices, but issues a new quote first. Not a leak.
SUMMIT_ITEMS = {
    "PEX-075-100": ("3/4in PEX, 100ft coil", 62.00),
    "PEX-CRIMP-075": ("3/4in PEX crimp ring, 50pk", 14.50),
}
SUMMIT_Q1 = ("Q-2025-118", date(2025, 11, 20), date(2026, 7, 31), 1.00)
SUMMIT_Q2 = ("Q-2026-077", date(2026, 7, 25), date(2027, 1, 31), 1.06)

SERVICE_FEE = 89.00  # unchanged since 2024-12-01
CARD_SHARE = 0.72


def daterange(a, b):
    d = a
    while d <= b:
        yield d
        d += timedelta(days=1)


def month_key(d):
    return f"{d.year}-{d.month:02d}"


def card_rate(d):
    """Effective processor rate. New fee lines start in June 2026."""
    return 0.026 if d < date(2026, 6, 1) else 0.031


def write(name, header, rows):
    (OUT / name).parent.mkdir(parents=True, exist_ok=True)
    with open(OUT / name, "w", newline="") as f:
        w = csv.writer(f)
        w.writerow(header)
        w.writerows(rows)


def main():
    jobs, invoices, bills, txns = [], [], [], []
    job_n = inv_n = bill_n = 0
    labor_rate = {}

    # Labor cost per tech hour rises in January (wage increase).
    for d in daterange(START, END):
        labor_rate[d] = 52.0 if d < date(2026, 1, 1) else 57.5

    for d in daterange(START, END):
        if d.weekday() == 6:
            continue  # closed Sundays
        season = {12: 1.25, 1: 1.35, 2: 1.2, 3: 1.0, 4: 0.9, 5: 0.85, 6: 0.9, 7: 0.95, 8: 0.9, 9: 0.95, 10: 1.05, 11: 1.15}[d.month]
        base = rng.choice([4, 5, 5, 6]) if d.weekday() < 5 else rng.choice([0, 1, 2])
        n_jobs = max(0, round(base * season))
        for _ in range(n_jobs):
            job_n += 1
            jid = f"J-{job_n:04d}"
            cust = rng.choice(COMMERCIAL) if rng.random() < 0.18 else rng.choice(CUSTOMERS)
            kind = rng.choices(["service", "repair", "install"], [0.62, 0.30, 0.08])[0]
            hours = {"service": rng.uniform(1.0, 2.0),
                     "repair": rng.uniform(2.5, 5.0),
                     "install": rng.uniform(10.0, 22.0)}[kind]
            quote_id = ""
            materials = 0.0
            lines = []

            if kind == "service":
                # Small parts; costs drift up over the year.
                drift = 1.0 + 0.10 * ((d - START).days / 365)
                materials = round(rng.uniform(25, 60) * drift, 2)
                price = SERVICE_FEE + round(hours * 145, 2) + round(materials * 1.3, 2)
            else:
                # Copper or PEX work priced from a supplier quote.
                use_copper = rng.random() < 0.65
                qty_scale = 1 if kind == "repair" else 4
                if use_copper:
                    vendor = "Metro Supply"
                    quote_id = METRO_QUOTE if d >= METRO_QUOTE_DATE else "LIST-2025"
                    for sku, (desc, qprice) in METRO_ITEMS.items():
                        qty = rng.randint(2, 6) * qty_scale if sku != "CU-PIPE-10" else rng.randint(1, 3) * qty_scale
                        unit = qprice
                        if d >= METRO_CREEP_FROM:
                            unit = round(qprice * METRO_CREEP, 2)
                        lines.append((vendor, sku, desc, qty, unit))
                else:
                    vendor = "Summit Pipe & Valve"
                    qid, qdate, qvalid, mult = SUMMIT_Q1 if d <= SUMMIT_Q1[2] else SUMMIT_Q2
                    quote_id = qid
                    for sku, (desc, base) in SUMMIT_ITEMS.items():
                        qty = rng.randint(1, 3) * qty_scale
                        lines.append((vendor, sku, desc, qty, round(base * mult, 2)))
                materials = round(sum(q * u for _, _, _, q, u in lines), 2)
                # Customer price is fixed at booking, using quoted material cost.
                quoted_materials = 0.0
                for v, sku, _, q, u in lines:
                    if v == "Metro Supply":
                        quoted_materials += q * METRO_ITEMS[sku][1]
                    else:
                        quoted_materials += q * u
                price = SERVICE_FEE * (kind == "repair") + round(hours * 145, 2) + round(quoted_materials * 1.35, 2)

            price = round(price, 2)
            jobs.append([jid, d.isoformat(), cust, kind, price,
                         SERVICE_FEE if kind != "install" else 0.0,
                         round(hours, 2), round(hours * labor_rate[d], 2), materials, quote_id])

            # Supplier bill for job materials, a few days before the job.
            if lines:
                bill_n += 1
                bid = f"B-{bill_n:04d}"
                bdate = d - timedelta(days=rng.randint(1, 4))
                for v, sku, desc, q, u in lines:
                    bills.append([bid, v, bdate.isoformat(), jid, sku, desc, q, u, round(q * u, 2)])

            # Invoice and payment.
            inv_n += 1
            iid = f"INV-{inv_n:04d}"
            if kind == "service":
                due = d
            else:
                due = d + timedelta(days=15)
            method = "card" if rng.random() < CARD_SHARE else rng.choice(["ach", "check"])
            if kind == "service":
                paid = d
            else:
                paid = due + timedelta(days=rng.randint(-10, 8))
            invoices.append([iid, jid, cust, d.isoformat(), due.isoformat(), price, paid.isoformat(), method])

    # Planted overdue invoices: three customers, 33 to 75 days late.
    overdue = [
        ("Greenleaf Apartments", "install", 6200.00, AS_OF - timedelta(days=75 + 15)),
        ("Sterling Gym", "repair", 4850.00, AS_OF - timedelta(days=48 + 15)),
        ("Delmont Dental", "repair", 3050.00, AS_OF - timedelta(days=33 + 15)),
    ]
    for cust, kind, amount, issued in overdue:
        job_n += 1
        inv_n += 1
        jid, iid = f"J-{job_n:04d}", f"INV-{inv_n:04d}"
        jobs.append([jid, issued.isoformat(), cust, kind, amount, SERVICE_FEE, 6.0, 345.0, 900.0, ""])
        invoices.append([iid, jid, cust, issued.isoformat(), (issued + timedelta(days=15)).isoformat(), amount, "", "ach"])

    # Noise: invoices sent recently that are not yet due.
    for cust, amount, days_ago in [("Patel Residence", 1180.00, 5), ("Zimmer Brewing", 2240.00, 9)]:
        job_n += 1
        inv_n += 1
        jid, iid = f"J-{job_n:04d}", f"INV-{inv_n:04d}"
        issued = AS_OF - timedelta(days=days_ago)
        jobs.append([jid, issued.isoformat(), cust, "repair", amount, SERVICE_FEE, 3.0, 172.5, 300.0, ""])
        invoices.append([iid, jid, cust, issued.isoformat(), (issued + timedelta(days=15)).isoformat(), amount, "", "card"])

    # Drop payments that would land after the as-of date.
    for inv in invoices:
        if inv[6] and date.fromisoformat(inv[6]) >= AS_OF:
            inv[6] = ""

    # Processor: daily net deposits for card payments, plus monthly statements.
    card_by_day = {}
    for inv in invoices:
        if inv[7] == "card" and inv[6]:
            pd = date.fromisoformat(inv[6])
            card_by_day[pd] = card_by_day.get(pd, 0.0) + inv[5]
    statements = {}
    for pd, gross in sorted(card_by_day.items()):
        fees = round(gross * card_rate(pd), 2)
        dep = pd + timedelta(days=1)
        if dep >= AS_OF:
            continue
        txns.append([dep.isoformat(), "CARDPOINT SETTLEMENT", round(gross - fees, 2), "card_deposit", "CardPoint"])
        m = month_key(pd)
        s = statements.setdefault(m, [0.0, 0.0])
        s[0] += gross
        s[1] += fees
    proc_rows = []
    for m, (gross, fees) in sorted(statements.items()):
        new_fees = "network access fee 0.35%; platform fee; PCI fee" if m >= "2026-06" else ""
        proc_rows.append([m, round(gross, 2), round(fees, 2), round(fees / gross, 4), new_fees])

    # Non-card invoice payments.
    for inv in invoices:
        if inv[7] in ("ach", "check") and inv[6]:
            txns.append([inv[6], f"{inv[7].upper()} DEPOSIT {inv[2].upper()}", inv[5], "customer_payment", inv[2]])

    # Supplier bill payments (paid net 10).
    bill_totals = {}
    for b in bills:
        bill_totals.setdefault(b[0], [b[1], b[2], 0.0])
        bill_totals[b[0]][2] += b[8]
    for bid, (vendor, bdate, total) in bill_totals.items():
        pay = date.fromisoformat(bdate) + timedelta(days=10)
        if pay < AS_OF:
            txns.append([pay.isoformat(), f"BILL PAY {vendor.upper()} {bid}", -round(total, 2), "supplier", vendor])

    # Recurring charges, with one price creep and one likely duplicate tool.
    recurring = [
        ("TrackFleet GPS", "fleet_tracking", 180.00, 216.00, date(2026, 7, 1), 3),
        ("DispatchPro", "scheduling", 79.00, 79.00, None, 5),
        ("JobFlow", "scheduling", 99.00, 99.00, None, 12),
        ("Google Workspace", "productivity", 84.00, 84.00, None, 8),
        ("QuickBooks Online", "accounting", 90.00, 90.00, None, 14),
        ("Northline Wireless", "phone", 312.00, 312.00, None, 20),
    ]
    for name, cat, before, after, change_on, day in recurring:
        d = START.replace(day=day)
        while d <= END:
            amt = after if change_on and d >= change_on else before
            if cat == "phone":
                amt = round(amt + rng.uniform(-9, 9), 2)  # normal variation
            txns.append([d.isoformat(), name.upper(), -amt, f"subscription:{cat}", name])
            m = d.month + 1
            d = date(d.year + (m > 12), (m - 1) % 12 + 1, day)

    # Payroll, every other Friday.
    d = date(2025, 12, 5)
    while d <= END:
        gross = 13600.0 if d < date(2026, 1, 1) else 14950.0
        txns.append([d.isoformat(), "PAYROLL RIDGELINE PLUMBING", -round(gross + rng.uniform(-400, 400), 2), "payroll", "Payroll"])
        d += timedelta(days=14)

    # Ordinary operating costs.
    monthly_costs = [
        (1, "SHOP LEASE RIDGE INDUSTRIAL", 3400.00, "rent", "Ridge Industrial Park"),
        (3, "HARTWELL COMMERCIAL INSURANCE", 1180.00, "insurance", "Hartwell Insurance"),
        (10, "FIRSTLINE AUTO LOAN TRUCK 2", 890.00, "loan", "Firstline Auto Finance"),
        (10, "FIRSTLINE AUTO LOAN TRUCK 3", 940.00, "loan", "Firstline Auto Finance"),
        (15, "OWNER DRAW", 7500.00, "owner_draw", "Owner"),
        (20, "STATE SALES TAX PAYMENT", 0.0, "tax", "State Revenue Dept"),
        (5, "GOOGLE ADS", 1850.00, "marketing", "Google Ads"),
        (8, "SUMMIT MUTUAL WORKERS COMP", 1420.00, "insurance", "Summit Mutual"),
        (12, "CITY PERMIT OFFICE", 260.00, "permits", "City Permit Office"),
        (25, "CLEANLINE UNIFORMS", 145.00, "uniforms", "Cleanline Uniforms"),
    ]
    month_rev = {}
    for j in jobs:
        month_rev[j[1][:7]] = month_rev.get(j[1][:7], 0.0) + j[4]
    for m in range(12):
        y, mo = START.year + (START.month + m - 1) // 12, (START.month + m - 1) % 12 + 1
        for day, desc, amt, cat, cp in monthly_costs:
            if cat == "tax":
                amt = round(month_rev.get(f"{y}-{mo:02d}", 0) * 0.018, 2)
            txns.append([date(y, mo, day).isoformat(), desc, -amt, cat, cp])
    for d in daterange(START, END):
        if d.weekday() == 0:  # weekly fuel for three trucks
            txns.append([d.isoformat(), "SHELL FLEET FUEL", -round(rng.uniform(380, 520), 2), "fuel", "Shell Fleet"])
        if d.weekday() == 2 and rng.random() < 0.3:  # truck repairs and maintenance
            txns.append([d.isoformat(), "BRAKE & AXLE FLEET SERVICE", -round(rng.uniform(250, 1800), 2), "vehicle_maintenance", "Brake & Axle"])
        if d.weekday() < 5 and rng.random() < 0.25:  # counter purchases, not tied to a job
            vendor = rng.choice(["Metro Supply", "Harbor Hardware", "Summit Pipe & Valve"])
            txns.append([d.isoformat(), f"{vendor.upper()} COUNTER SALE", -round(rng.uniform(40, 320), 2), "supplies", vendor])

    # Bank fees, small and steady.
    for m in range(12):
        d = date(START.year + (START.month + m - 1) // 12, (START.month + m - 1) % 12 + 1, 28)
        txns.append([d.isoformat(), "MONTHLY ACCOUNT FEE", -15.00, "bank_fee", "Bank"])

    txns.sort(key=lambda r: r[0])

    quotes = []
    for sku, (desc, p) in METRO_ITEMS.items():
        quotes.append([METRO_QUOTE, "Metro Supply", sku, desc, p, METRO_QUOTE_DATE.isoformat(), METRO_VALID_UNTIL.isoformat()])
    for qid, qdate, qvalid, mult in (SUMMIT_Q1, SUMMIT_Q2):
        for sku, (desc, base) in SUMMIT_ITEMS.items():
            quotes.append([qid, "Summit Pipe & Valve", sku, desc, round(base * mult, 2), qdate.isoformat(), qvalid.isoformat()])

    write("jobs.csv", ["job_id", "date", "customer", "kind", "price", "service_fee", "labor_hours", "labor_cost", "materials_cost", "quote_id"], jobs)
    write("invoices.csv", ["invoice_id", "job_id", "customer", "issued", "due", "amount", "paid", "method"], invoices)
    write("bills.csv", ["bill_id", "vendor", "bill_date", "job_id", "sku", "description", "qty", "unit_price", "line_total"], bills)
    write("quotes.csv", ["quote_id", "vendor", "sku", "description", "unit_price", "quote_date", "valid_until"], quotes)
    write("transactions.csv", ["date", "description", "amount", "category", "counterparty"], txns)
    write("processor_statements.csv", ["month", "gross_card_sales", "fees", "effective_rate", "new_fee_lines"], proc_rows)
    write("fee_history.csv", ["effective_date", "fee_name", "amount"], [["2022-03-01", "service_call", 79.00], ["2024-12-01", "service_call", SERVICE_FEE]])
    write("business.csv", ["name", "owner", "trade", "employees", "as_of"], [["Ridgeline Plumbing", "Dan Ortiz", "plumbing", 6, AS_OF.isoformat()]])

    week_two(jobs, bills)

    rev = sum(j[4] for j in jobs)
    print(f"Wrote {OUT}")
    print(f"  jobs {len(jobs)}, invoices {len(invoices)}, bill lines {len(bills)}, transactions {len(txns)}")
    print(f"  revenue ${rev:,.0f} (${rev / 12:,.0f}/mo)")


# A December Metro Supply bill, received but not yet paid. Still above quote.
SCHEDULED_BILL = "B-1802"
SCHEDULED_QTY = {"CU-ELB-075": 60, "CU-TEE-075": 40, "CU-CPL-075": 80, "CU-PIPE-10": 30}


def week_two(jobs, bills):
    """The week after AS_OF. Fixed rows, no random draws, so week one never moves."""
    # The pending bill: dated the as-of day, set to pay that Friday.
    scheduled = []
    for sku, (desc, qprice) in METRO_ITEMS.items():
        qty, unit = SCHEDULED_QTY[sku], round(qprice * METRO_CREEP, 2)
        scheduled.append([SCHEDULED_BILL, "Metro Supply", AS_OF.isoformat(), (AS_OF + timedelta(days=3)).isoformat(),
                          sku, desc, qty, unit, round(qty * unit, 2)])
    write("scheduled.csv", ["bill_id", "vendor", "bill_date", "pay_on", "sku", "description", "qty", "unit_price", "line_total"], scheduled)

    # Metro's credit: every line billed above quote Q-2026-031 after it expired.
    quote_of = {j[0]: j[9] for j in jobs}
    credit = 0.0
    for b in bills:
        if b[1] == "Metro Supply" and quote_of[b[3]] == METRO_QUOTE and date.fromisoformat(b[2]) > METRO_VALID_UNTIL:
            quoted = METRO_ITEMS[b[4]][1]
            if b[7] > quoted * 1.01:
                credit += (b[7] - quoted) * b[6]
    credit = round(credit, 2)

    d = lambda day: date(2026, 12, day).isoformat()
    txns = [
        [d(2), "CARDPOINT SETTLEMENT", 2318.46, "card_deposit", "CardPoint"],
        [d(3), "TRACKFLEET GPS", -216.00, "subscription:fleet_tracking", "TrackFleet GPS"],
        [d(3), "HARTWELL COMMERCIAL INSURANCE", -1180.00, "insurance", "Hartwell Insurance"],
        [d(3), "CARDPOINT SETTLEMENT", 1874.92, "card_deposit", "CardPoint"],
        [d(4), "ACH DEPOSIT GREENLEAF APARTMENTS", 6200.00, "customer_payment", "Greenleaf Apartments"],
        [d(4), "PAYROLL RIDGELINE PLUMBING", -15012.40, "payroll", "Payroll"],
        [d(4), "CARDPOINT SETTLEMENT", 2655.10, "card_deposit", "CardPoint"],
        [d(5), "GOOGLE ADS", -1850.00, "marketing", "Google Ads"],
        [d(5), "DISPATCHPRO", -79.00, "subscription:scheduling", "DispatchPro"],
        [d(7), "SHELL FLEET FUEL", -446.18, "fuel", "Shell Fleet"],
        [d(7), "METRO SUPPLY CREDIT Q-2026-031", credit, "supplier_credit", "Metro Supply"],
        [d(8), "GOOGLE WORKSPACE", -84.00, "subscription:productivity", "Google Workspace"],
        [d(8), "SUMMIT MUTUAL WORKERS COMP", -1420.00, "insurance", "Summit Mutual"],
        [d(8), "CARDPOINT SETTLEMENT", 2091.37, "card_deposit", "CardPoint"],
    ]
    write("week2/transactions.csv", ["date", "description", "amount", "category", "counterparty"], txns)


if __name__ == "__main__":
    main()
