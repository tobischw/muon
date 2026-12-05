# Current projects

Status as of the first week of December 2026. Each project has one owner (the person accountable) and a Linear project with the same name.

## 1. Exactly-once ingest

- **Team:** Ingest. **Owner:** Priya Natarajan. **Project plan:** Tomás Reyes.
- **Goal:** every event a customer sends is counted exactly once, even when SDKs retry or customers replay files. Today it's at-least-once: duplicates are caught by a nightly reconciliation job, and about 0.02% slip through to invoices (Fernhill raised this twice in Q3).
- **Design:** customers send an `idempotency_key` per event (the SDKs generate one if missing). `collector` keeps recently seen keys per customer in RocksDB on each node, partitioned by customer the same way as `usage.raw`, and drops repeats. Events with no key keep today's behavior.
- **Status:** at risk. Dedupe works in staging, and is shadow-running in production for 40 customers (logging what it would drop, not dropping). RocksDB disk usage on `collector` nodes is about 3× the estimate when the window is 72 hours.
- **Dates:** shadow mode for all customers by December 18; GA target January 29, 2027. Tomás has said the date moves if the window question isn't settled by January 8.
- **Open questions:**
  - How long is the dedupe window? Product wants 7 days (some customers replay a week of files); 72 hours is what fits on the current nodes.
  - Bigger disks, or a shared store (DynamoDB was suggested) instead of per-node RocksDB? Grace is costing both.
  - What do we tell customers whose events have no idempotency key? Aiko wants the SDKs to warn; Camille is worried about noise.

## 2. Multi-currency invoices

- **Team:** Billing. **Owner:** Marcus Feld. **Engineers:** Lena Brandt (currencies, FX), Dev Malhotra (invoices, Stripe).
- **Goal:** invoice in the customer's currency, not only EUR and USD. First wave: GBP, JPY, CAD, AUD, CHF, SEK.
- **Status:** on track. In beta with Fernhill (GBP), Quanta Labs (JPY) and Ostro (CAD) since November 3. Two beta bugs remain open, both in rounding.
- **Dates:** GA on December 17, 2026, the last deploy day before the freeze. There is no slack: if it slips, it waits until January 5.
- **Open questions:**
  - Rounding: round each line item, or only the invoice total? JPY has no minor unit, and Quanta Labs' November invoice was off by ¥3 against their own math. Lena proposes rounding per line with a "rounding adjustment" line; Sofia prefers rounding only the total. Marcus decides by December 9.
  - FX source: ECB daily reference rates (free, one fixing a day, no weekends) or Stripe's rates (matches what customers are charged)? Currently ECB, with Friday's rate used over weekends.
  - Do plans get prices per currency, or one price converted at invoice time? GA ships conversion only; per-currency price books are a 2027 question for Camille.

## 3. ClickHouse migration for usage queries

- **Teams:** Platform, with Dashboard. **Owner:** Grace Mbeki. **Dashboard side:** Ben Carter.
- **Goal:** move usage queries (the dashboard's charts, the `GET /v1/usage` API) from Postgres to ClickHouse. See `docs/adr-012-clickhouse-for-usage-queries.md` for why.
- **Status:** on track. Dual-writing to Postgres and ClickHouse since November 12. Read path behind the `usage_reads_clickhouse` flag, on for internal accounts and 12 customers. p95 for a 90-day chart went from 4.8 s to 310 ms.
- **Dates:** read cutover for everyone on January 12, 2027; Postgres usage tables dropped no earlier than March 2027.
- **Open questions:**
  - Backfill: 2024 data is ~2.1 billion rows. Backfill all of it before the cutover, or keep pre-2025 queries on Postgres until March? Grace leans toward keeping them on Postgres.
  - Retention: ClickHouse makes long retention cheap. Keep raw events 25 months (today's policy) or offer longer as a paid add-on? That's Camille's call.
  - Two dashboard numbers differ slightly between the stores for customers in non-UTC time zones; Ben thinks it's day-boundary handling in the Postgres query, not ClickHouse.

## 4. Dashboard v3 (usage explorer)

- **Team:** Dashboard. **Owner:** Camille Dubois. **Design:** Rafael Costa. **Engineering:** Ben Carter.
- **Goal:** replace the fixed usage charts with an explorer: group and filter usage by any event property, compare periods, export CSV.
- **Status:** design done and reviewed (Figma "Dashboard v3 – Explorer", final version November 21). Building: the query builder and charts are in progress, behind the `dashboard_v3` flag.
- **Dates:** private preview with 10 customers in February 2027; no public date yet.
- **Depends on:** the ClickHouse cutover. Grouping by arbitrary properties isn't feasible on Postgres.
- **Open questions:**
  - Saved views: in v3 or after? Customers in interviews asked for them more than anything else, but Ben estimates three extra weeks.
  - Who helps Ben? Camille has asked Hana for a second frontend engineer; the role is open but not filled.
  - Does the explorer show money (rated usage) or only quantities? Showing money needs a new endpoint from Billing, which isn't planned.

## 5. SOC 2 Type II

- **Teams:** Platform, with everyone. **Owner:** Felix Wong. **Sponsor:** Hana Okafor.
- **Goal:** a clean SOC 2 Type II report, which three enterprise prospects require before signing.
- **Status:** on track. Audit window October 1, 2026 – March 31, 2027, with Vanta collecting evidence and Kessler & Lund as auditors. Type I was completed in August 2026 with two findings, both closed.
- **Dates:** quarterly access reviews due January 15 and March 31; report expected May 2027.
- **Open questions:**
  - Access reviews are manual spreadsheets today. Automate them in Vanta before January 15, or do one more by hand? Felix wants to automate; the deadline makes him nervous.
  - The vendor list is missing some tools teams signed up for themselves. Everyone has been asked to list theirs in the `#soc2` channel by December 11.
  - Production access: everyone on Platform and the two Staff/Senior pipeline engineers have standing access. The auditors prefer just-in-time access; Grace is evaluating it for Q1.
