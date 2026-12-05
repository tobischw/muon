# Architecture overview

Last reviewed by Grace Mbeki, November 2026.

## The path of one event

```text
customer app ── SDK / HTTP ──▶ collector ──▶ Kafka usage.raw ──▶ enricher ──▶ Kafka usage.enriched
                                                                                   │
                                     ┌─────────────────────────────────────────────┤
                                     ▼                                             ▼
                              rater ──▶ Postgres billing ──▶ invoicer ──▶ Stripe   ClickHouse usage_events
                                                                                   ▲
dashboard (Next.js) ──▶ api gateway ───────────────────────────────────────────────┘
```

1. **`collector`** (Go, Ingest) is the public endpoint, `POST https://ingest.muon.dev/v1/events`. It authenticates the customer's API key, validates the event against the customer's event schema, and writes it to `usage.raw`, keyed by customer id. It answers `202` once Kafka acknowledges. Exactly-once dedupe is being added here.
2. **Kafka** is Amazon MSK, 3 brokers per region. `usage.raw` and `usage.enriched` have 96 partitions each and 7 days of retention. Jonas Albrecht owns topic configuration; partition count changes need his review.
3. **`enricher`** (Go, Ingest) looks up the customer's subscription and attaches `plan_id`, `price_version` and the billing period, then writes to `usage.enriched`.
4. **`rater`** (Kotlin, Billing) consumes `usage.enriched`, applies the plan's price model (per unit, tiered, volume, package, or prepaid credits) and keeps running totals per subscription and period in the `billing` Postgres database. It's the source of truth for money.
5. **`invoicer`** (Kotlin, Billing) closes periods: at period end plus a 48-hour grace window for late events, it freezes totals, builds the invoice, renders the PDF and creates the matching invoice in Stripe. Stripe collects payment; webhooks come back to `invoicer`.
6. **ClickHouse** (Platform) gets every enriched event through a Kafka engine table into `usage_events`, for analytics. It's the store for "how much did I use", never for "how much do I owe". During the migration, Postgres still answers usage queries for most customers (see ADR-012).
7. **`api`** (Go) is the public and dashboard API gateway: auth, rate limits and routing to the services above. The dashboard only talks to `api`.

## Data stores

| Store | What lives there | Owner |
|---|---|---|
| Postgres `billing` (RDS, Multi-AZ) | subscriptions, plans, price versions, rated totals, invoices | Billing (schema), Platform (operations) |
| Postgres `usage` (RDS) | usage aggregates for the old query path; going away after the ClickHouse cutover | Platform |
| ClickHouse (3 shards × 2 replicas, self-managed on EKS) | raw enriched events, 25 months | Platform |
| Redis (ElastiCache) | API key cache, rate limit counters | Platform |
| S3 | invoice PDFs, customer file uploads (CSV event imports), Kafka tiered storage | Platform |

## Principles

- **Money flows through one path.** Only `rater` computes amounts and only `invoicer` writes invoices. Anything that shows money reads from `billing`, never recomputes it from ClickHouse.
- **Events are immutable.** Corrections are new events with negative quantities, never updates.
- **Late events are normal.** Anything arriving within the 48-hour grace window lands in the period it belongs to; later ones go into the next open period with a note on the invoice.
- **Regions don't talk.** EU and US are separate deployments with separate databases; the only shared piece is the dashboard's login (Auth0).

## Where things run

- EKS 1.31 in each region, one cluster per environment (staging, production). Deploys through `shipit`, which wraps Argo CD (see `oncall-and-releases.md`).
- Infrastructure is Terraform in the `infra` repo; changes go through Atlantis on the pull request.
- Observability: Grafana for dashboards, Loki for logs, Tempo for traces, PagerDuty for paging. Every service exports RED metrics with the same labels.

## Repos

| Repo | What |
|---|---|
| `muon/pipeline` | `collector`, `enricher` (Go monorepo) |
| `muon/billing` | `rater`, `invoicer` (Kotlin, Gradle) |
| `muon/api` | the `api` gateway |
| `muon/web` | the dashboard and `web/quark`, the design system |
| `muon/sdks` | Node, Python and Go SDKs, `muonctl` |
| `muon/infra` | Terraform, Helm charts, Argo CD apps |
| `muon/shipit` | the release tool |
