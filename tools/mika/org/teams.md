# Teams

## Ingest

Gets usage events from customers into Muon, once each, in order per customer, fast.

- **People:** Tomás Reyes (EM), Priya Natarajan, Jonas Albrecht, Aiko Tanaka.
- **Services:** `collector` (Go; the public ingest endpoint), `enricher` (Go; attaches customer and plan ids), the Kafka topics `usage.raw` and `usage.enriched`, the client SDKs and `muonctl`.
- **Slack:** `#team-ingest`; alerts in `#alerts-ingest`.
- **Current focus:** exactly-once ingest.
- **Planning:** Mondays 16:00 Berlin (late enough for Tomás, early enough that Aiko can read the notes when she starts).

## Billing

Turns metered usage into money: rating usage against plans, then invoices, tax and payment sync.

- **People:** Marcus Feld (EM), Sofia Lindqvist, Dev Malhotra, Lena Brandt.
- **Services:** `rater` (Kotlin), `invoicer` (Kotlin), the `billing` Postgres database, the Stripe integration.
- **Slack:** `#team-billing`; alerts in `#alerts-billing`.
- **Current focus:** multi-currency invoices.
- **Planning:** Mondays 10:30 Berlin.

## Platform

Runs the infrastructure everything else stands on, and owns how code gets to production.

- **People:** Grace Mbeki (tech lead), Felix Wong, Noor Haddad.
- **Owns:** EKS clusters, Terraform, ClickHouse, Postgres operations (RDS), CI, `shipit`, staging, observability (Grafana, Loki, Tempo), PagerDuty, SOC 2 controls.
- **Slack:** `#team-platform`; ask for help in `#help-platform`.
- **Current focus:** the ClickHouse migration and SOC 2 Type II.
- **Planning:** Tuesdays 15:00 Berlin.

## Dashboard

The product customers log into: usage explorer, plans, invoices, settings.

- **People:** Camille Dubois (Head of Product, also PM for the team), Rafael Costa (design), Ben Carter (frontend).
- **Services:** the dashboard web app (Next.js, TypeScript), the Quark design system, the dashboard endpoints of the `api` gateway.
- **Slack:** `#team-dashboard`; customer feedback lands in `#feedback`.
- **Current focus:** Dashboard v3.
- **Planning:** Mondays 15:00 Berlin.
- **Note:** the smallest team, and the one with the most cross-team dependencies (usage data from Platform, prices from Billing).
