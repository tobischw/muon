# On-call and releases

Owners: Felix Wong (on-call), Noor Haddad (releases). Last updated November 2026.

## On-call

- **Rotation:** weekly, handing over Mondays at 10:00 Berlin time in `#oncall`. One primary and one secondary, from different time zones when possible. Every engineer outside Dashboard is on the rotation after their third month; Ben Carter joins for frontend incidents only.
- **Tools:** PagerDuty schedule "Production"; the current primary is the topic of `#oncall`. Runbooks are linked from every alert.
- **Response times:** acknowledge a page within 10 minutes during your working hours and 20 minutes outside them. If you can't, the page escalates to the secondary after 15 minutes, then to Grace Mbeki.
- **Compensation:** €45 per night on call, plus time off in lieu for any page between 22:00 and 07:00 local time.

### Severity

| Sev | Meaning | Examples | What happens |
|---|---|---|---|
| 1 | Customers lose data or money is wrong | events rejected or lost, wrong invoice amounts sent | Page immediately, incident channel, status page within 30 min, Hana informed |
| 2 | Major feature broken, no data loss | dashboard down, ingest delayed > 15 min, Stripe sync stuck | Page, incident channel, status page if > 1 hour |
| 3 | Degraded or partial | slow charts, one SDK failing for one customer | Ticket, fix in working hours |

- **Incidents:** the primary is the incident commander until they hand it off. Open `#inc-<yyyymmdd>-<short-name>`, post updates every 30 minutes for Sev 1.
- **Reviews:** every Sev 1 and Sev 2 gets a written, blameless review within five working days, discussed at the monthly incident review (see `rituals.md`).

## Releases

- **Deploy days:** Tuesdays and Thursdays. The release train leaves at 11:00 Berlin; anything merged to `main` and green by 10:30 goes. Deploys roll out to `eu-central-1` first, then `us-east-1` an hour later if error rates hold.
- **Tool:** `shipit`. `shipit plan` shows what's in the train, `shipit go` starts it, `shipit rollback <service>` returns a service to its previous version (about 4 minutes). Only the release captain runs `shipit go`.
- **Release captain:** Noor Haddad, or the on-call primary when Noor is out.
- **Outside the train:** hotfixes for Sev 1 and Sev 2 can ship any day with the on-call primary's approval. Anything else waits for the next train.
- **Feature flags:** risky changes ship dark behind a flag (LaunchDarkly) and are turned on separately. Flags older than 90 days get a cleanup ticket.
- **Migrations:** database migrations ship in their own train, a day before the code that needs them, and must be backward compatible with the running version.
- **Billing changes** (`rater`, `invoicer`) never deploy in the last two business days of a month, when periods close.

## Change freeze

- **Dates:** December 21, 2026 to January 4, 2027. The last train before the freeze is Thursday, December 17.
- **During the freeze:** only Sev 1 and Sev 2 fixes, each approved by Hana Okafor or Grace Mbeki in `#releases`.
- **On-call over the holidays** is volunteer-first, at double compensation; Felix publishes the schedule by December 10.
