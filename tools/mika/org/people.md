# People

The engineering, product and design org. Time zones are where each person works from; "owns" means they're the first person to ask, and the one who approves changes there.

| Name | Role | Team | Time zone | Owns |
|---|---|---|---|---|
| Hana Okafor | VP Engineering | (leads all four) | Europe/Berlin | Engineering roadmap, hiring, the SOC 2 sponsor role, change-freeze exceptions |
| Tomás Reyes | Engineering Manager | Ingest | America/Mexico_City | Ingest roadmap and staffing, the exactly-once ingest project plan |
| Priya Natarajan | Staff Engineer | Ingest | Europe/London | `collector`, the event dedupe design, the ingest API contract |
| Jonas Albrecht | Senior Engineer | Ingest | Europe/Berlin | Kafka (MSK) topics and partitioning, `enricher` |
| Aiko Tanaka | Engineer | Ingest | Asia/Tokyo | Client SDKs (Node, Python, Go), `muonctl` CLI |
| Marcus Feld | Engineering Manager | Billing | Europe/Berlin | Billing roadmap, the multi-currency launch |
| Sofia Lindqvist | Senior Engineer | Billing | Europe/Stockholm | `rater` (the rating engine), plan and price models |
| Dev Malhotra | Engineer | Billing | Asia/Kolkata | `invoicer`, Stripe sync, invoice PDFs |
| Lena Brandt | Engineer | Billing | Europe/Berlin | Currencies, FX rates, tax (VAT/GST) |
| Grace Mbeki | Tech Lead | Platform | Africa/Johannesburg | EKS clusters, ClickHouse, the ClickHouse migration, ADR-012 |
| Felix Wong | Site Reliability Engineer | Platform | America/Vancouver | Terraform, PagerDuty and the on-call rota, SOC 2 evidence |
| Noor Haddad | Engineer | Platform | Europe/Amsterdam | CI (GitHub Actions), `shipit` release tooling, staging |
| Camille Dubois | Head of Product | Dashboard | Europe/Paris | Product roadmap, Dashboard v3 scope, customer beta programs |
| Rafael Costa | Product Designer | Dashboard | America/Sao_Paulo | Design system ("Quark"), Dashboard v3 design |
| Ben Carter | Frontend Engineer | Dashboard | America/New_York | The dashboard web app, the public `api` gateway's dashboard endpoints |

## Notes

- **Hana** reports to the CEO, Matteo Ricci (not in engineering). Grace and Camille report to Hana directly; the two EMs do too.
- **Priya** is the most senior engineer on the event pipeline and the usual reviewer for anything touching event ordering or idempotency, whichever team it's in.
- **Sofia** wrote most of `rater`. Pricing questions that start with "can a plan do X?" usually end with her.
- **Felix** is the only person in a Pacific time zone, so he often takes the late-Europe on-call handover informally. Don't rely on that; check the rota.
- **Aiko** works 09:00–17:00 Tokyo, which overlaps with Europe only in the morning (01:00–09:00 Berlin). Async is the norm with her; she answers in Linear faster than in Slack.
- **Lena** joined in July 2026 from a payments company and is the person to ask about currency rounding and tax rules.
- **Noor** is the release captain by default. When Noor is out, the on-call primary runs the release.
- **Rafael** keeps Figma as the source of truth for Quark; the React components live in `web/quark`.
- **Ben** is the only full-time frontend engineer. Dashboard work above his capacity has been going to Rafael (prototypes) or slipping.
