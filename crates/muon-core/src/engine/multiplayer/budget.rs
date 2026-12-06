//! `host`-mode budgets (protocol §9.11): what each member's turns cost the
//! host today, and whether they're past their daily limit. Usage is
//! attributed to the author of the message that started the turn, its
//! subagents and compaction included.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::protocol::{MemberId, Millis, ModelPricing, ProjectId, ProjectPolicy, Usage, now_ms};

const DAY_MS: Millis = 24 * 60 * 60 * 1000;

/// Spending on the host's keys, per project and member, for the current
/// (UTC) day. Kept in memory: a restart starts the day's count over.
#[derive(Default)]
pub(crate) struct Spend(Mutex<HashMap<(ProjectId, MemberId), (u64, f64)>>);

impl Spend {
    pub fn add(&self, project: &str, member: &MemberId, dollars: f64) {
        let today = today();
        let mut spend = self.0.lock().expect("spend lock");
        let entry = spend
            .entry((project.to_owned(), member.clone()))
            .or_insert((today, 0.0));
        if entry.0 != today {
            *entry = (today, 0.0);
        }
        entry.1 += dollars;
    }

    /// What `member` spent in `project` today, in US dollars.
    pub fn today(&self, project: &str, member: &MemberId) -> f64 {
        let spend = self.0.lock().expect("spend lock");
        match spend.get(&(project.to_owned(), member.clone())) {
            Some((day, dollars)) if *day == today() => *dollars,
            _ => 0.0,
        }
    }
}

fn today() -> u64 {
    now_ms() / DAY_MS
}

/// `member`'s daily limit under `policy`; `None`: no limit.
pub(crate) fn daily_limit(policy: &ProjectPolicy, member: &MemberId) -> Option<f64> {
    policy
        .budgets
        .members
        .get(member)
        .and_then(|own| own.daily)
        .or(policy.budgets.member_daily)
}

/// What `usage` costs at `pricing`, in US dollars; nothing when the price
/// isn't known.
pub(crate) fn cost(usage: &Usage, pricing: Option<&ModelPricing>) -> f64 {
    let Some(p) = pricing else {
        return 0.0;
    };
    let part = |tokens: u64, price: Option<f64>| tokens as f64 * price.unwrap_or(0.0) / 1e6;
    part(usage.input_tokens, p.input)
        + part(usage.output_tokens, p.output)
        + part(usage.cache_read_tokens, p.cache_read.or(p.input))
        + part(usage.cache_write_tokens, p.cache_write.or(p.input))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::MemberBudget;

    #[test]
    fn usage_costs_its_price_per_million_tokens() {
        let pricing = ModelPricing {
            input: Some(10.0),
            output: Some(50.0),
            cache_read: Some(1.0),
            cache_write: None,
        };
        let usage = Usage {
            input_tokens: 100_000,
            output_tokens: 10_000,
            cache_read_tokens: 1_000_000,
            cache_write_tokens: 0,
        };
        assert!((cost(&usage, Some(&pricing)) - 2.5).abs() < 1e-9);
        assert_eq!(cost(&usage, None), 0.0);
    }

    #[test]
    fn a_members_own_limit_replaces_the_projects() {
        let mut policy = ProjectPolicy::default();
        policy.budgets.member_daily = Some(5.0);
        let ana: MemberId = "m_ana".into();
        assert_eq!(daily_limit(&policy, &ana), Some(5.0));
        policy.budgets.members.insert(
            ana.clone(),
            MemberBudget {
                daily: Some(1.0),
                uses_host_keys: false,
            },
        );
        assert_eq!(daily_limit(&policy, &ana), Some(1.0));

        let spend = Spend::default();
        spend.add("p", &ana, 0.75);
        spend.add("p", &ana, 0.5);
        assert!((spend.today("p", &ana) - 1.25).abs() < 1e-9);
        assert_eq!(spend.today("other", &ana), 0.0);
    }
}
