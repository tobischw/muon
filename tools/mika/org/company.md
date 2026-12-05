# Muon

Muon sells usage-based billing to software companies. Customers send us usage events from their product ("customer X ran 1,200 build minutes", "workspace Y stored 40 GB"), we meter them, price them against each customer's plan, and produce invoices that sync to Stripe.

- **Founded:** 2022, in Berlin. Office at Lohmühlenstraße 65, Berlin-Treptow; most of the company is remote.
- **Size:** 58 people. Engineering, product and design are 15 of them, in four teams (see `teams.md`).
- **Customers:** about 340 paying companies. The largest by volume are Fernhill (CI minutes), Quanta Labs (GPU hours) and Ostro (API calls). Fernhill alone sends ~1.1 billion events a month.
- **Scale:** ~9 billion usage events a month, peaking around 14,000 events per second on the first business day of the month, when customers backfill.
- **Regions:** AWS `eu-central-1` (primary) and `us-east-1`. Customer data stays in the region the customer chose at signup.
- **Funding:** Series B (€34M) closed in March 2026, led by Northzone.

## How we work

- English is the working language. Written first: decisions go in RFCs and decision records (`docs/`), not in calls.
- Core overlap hours are 14:00–17:00 Berlin time. Nobody is expected to be online outside their own working day.
- Slack is for conversation, Linear for work, Notion for docs. Incidents live in `#incidents`.
- We ship small and often: deploys go out on Tuesdays and Thursdays (see `docs/oncall-and-releases.md`).

## Important dates

- **December 17, 2026:** multi-currency invoices GA.
- **December 21, 2026 – January 4, 2027:** change freeze for the holidays.
- **January 12, 2027:** ClickHouse read cutover for usage queries.
- **January 29, 2027:** exactly-once ingest GA target.
- **March 31, 2027:** end of the SOC 2 Type II audit window.
