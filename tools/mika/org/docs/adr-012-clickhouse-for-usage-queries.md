# ADR-012: ClickHouse for usage queries

- **Status:** accepted
- **Date:** September 8, 2026
- **Decider:** Grace Mbeki
- **Consulted:** Priya Natarajan, Sofia Lindqvist, Ben Carter, Camille Dubois
- **Informed:** all of engineering, at Show & Ship on September 9

## Context

Usage queries (dashboard charts and `GET /v1/usage`) run on the Postgres `usage` database, against hourly aggregates. It has stopped scaling:

- p95 for a 90-day chart is 4.8 s, and the largest customers time out at 30 s.
- Aggregates are pre-computed per hour and per meter, so any new way of slicing usage (by region, by event property) needs a new aggregate table and a backfill.
- Dashboard v3's explorer needs group-by on arbitrary event properties, which the aggregate model can't do at all.
- The `usage` database is 3.4 TB and grows ~180 GB a month; vacuum and index maintenance already cause weekly latency spikes.

## Options

1. **Bigger Postgres with better partitioning.** Least change. Buys a year at most, and still can't group by arbitrary properties.
2. **TimescaleDB.** Stays in Postgres. Continuous aggregates help charts, but arbitrary group-by over raw events is still slow at our volume, and we'd self-host the extension on RDS-incompatible infrastructure.
3. **Apache Druid.** Built for this, but four node types to operate and nobody on the team has run it.
4. **ClickHouse, self-managed on EKS.** Columnar, fast group-by over raw events, reads straight from Kafka. Grace and Felix have both run it before. Operating it is on us.
5. **ClickHouse Cloud.** Same engine, less operations; about 2.6× the cost of self-managed at our volume, and EU-only data residency would need their dedicated tier.

## Decision

Self-managed ClickHouse on EKS (option 4), fed from `usage.enriched` through a Kafka engine table. It stores raw enriched events, not aggregates; charts query them directly, with materialized views only where measured latency needs them.

ClickHouse is for usage, never for money. Billing amounts stay in `billing` Postgres, computed by `rater`.

## Consequences

- Platform owns a new stateful system. Felix adds ClickHouse runbooks and alerts before the read cutover; the on-call rotation gets a ClickHouse training session in December.
- Dual-write during migration: both stores are written until the cutover, and a nightly job compares daily totals per customer. Any difference over 0.01% blocks the cutover for that customer.
- Revisit ClickHouse Cloud if operating it costs more than half of one engineer's time over two quarters.
- The `usage` Postgres database is decommissioned after the cutover, no earlier than March 2027.
- Dashboard v3 is unblocked once reads move.
