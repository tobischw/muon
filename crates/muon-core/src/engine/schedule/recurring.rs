//! Recurring schedules (docs/scheduled-threads.md §9): templates that start
//! a fresh thread each time they come round, "every Monday at 9:00, update
//! the dependencies". They're project state, kept in
//! `projects/<id>/schedules.json` and announced whole with
//! `recurringSchedulesChanged`. The scheduler's loop looks at them with the
//! one-shot schedules: a run that's due is claimed first (its next run
//! moves on and is saved), then started, so it never starts twice. A run
//! that came round while Muon was closed or asleep starts once if it's
//! within the grace window, and is recorded as missed otherwise.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use jiff::tz::TimeZone;

use super::recurrence::{self, describe};
use super::{acting_member, capitalized};
use crate::engine::agent::{Conversation, UserMessage};
use crate::engine::{Engine, Inner, new_id, problems, title_from};
use crate::git::{self, browse};
use crate::preferences::keys;
use crate::protocol::{
    AgentEvent, AgentId, AgentInfo, AgentKind, EngineEvent, MemberId, Millis, Project, ProjectId,
    RecurringOrigin, RecurringRequest, RecurringRun, RecurringSchedule, Schedule, ScheduleBase,
    ScheduleCondition, ScheduleState, now_ms,
};

/// A run this late still counts as on time: the scheduler looks every few
/// seconds, so a run is always a little late.
const ON_TIME: Millis = 2 * 60_000;

/// A request, checked: what a schedule does and when.
pub(super) struct Template {
    title: String,
    prompt: String,
    recurrence: crate::protocol::Recurrence,
    time_zone: String,
    zone: TimeZone,
    base: Option<String>,
    fetch_first: bool,
    options: crate::protocol::AgentOptions,
    folder_id: Option<String>,
}

/// A run that's due, claimed.
struct Due {
    schedule: RecurringSchedule,
    due: Millis,
    reason: String,
}

impl Engine {
    /// A project's recurring schedules, in the order they were made.
    pub fn recurring_schedules(&self, project_id: &str) -> Result<Vec<RecurringSchedule>> {
        let project = self.inner.project(project_id)?;
        Ok(self.inner.store.recurring(&project.id))
    }

    /// Start a recurring schedule; its first run is the next time it comes round.
    pub fn create_recurring(
        &self,
        project_id: &str,
        request: RecurringRequest,
    ) -> Result<RecurringSchedule> {
        let project = self.inner.project(project_id)?;
        let template = self.inner.template(&project.id, request)?;
        self.inner.add_recurring(&project.id, template)
    }

    /// Change what a schedule does and when. Whoever changes it pays for it.
    pub fn update_recurring(
        &self,
        project_id: &str,
        schedule_id: &str,
        request: RecurringRequest,
    ) -> Result<RecurringSchedule> {
        let project = self.inner.project(project_id)?;
        let template = self.inner.template(&project.id, request)?;
        let now = self.inner.schedules.now();
        let updated = self.inner.change_schedule(&project.id, schedule_id, |s| {
            s.next_run = s
                .enabled
                .then(|| recurrence::next_after(&template.recurrence, &template.zone, now))
                .flatten();
            s.title = template.title;
            s.prompt = template.prompt;
            s.recurrence = template.recurrence;
            s.time_zone = template.time_zone;
            s.base = template.base;
            s.fetch_first = template.fetch_first;
            s.options = template.options;
            s.folder_id = template.folder_id;
            s.payer = acting_member();
            Ok(s.clone())
        })?;
        self.inner.schedules.wake();
        Ok(updated)
    }

    /// Turn a schedule off, or on again from now: runs it missed while off don't count.
    pub fn set_recurring_enabled(
        &self,
        project_id: &str,
        schedule_id: &str,
        enabled: bool,
    ) -> Result<()> {
        let project = self.inner.project(project_id)?;
        let now = self.inner.schedules.now();
        self.inner.change_schedule(&project.id, schedule_id, |s| {
            if s.enabled == enabled {
                return Ok(());
            }
            s.enabled = enabled;
            s.next_run = match enabled {
                true => recurrence::next_after(&s.recurrence, &zone_of(s), now),
                false => None,
            };
            // Turning it on decides that it runs again, on your account.
            if enabled {
                s.payer = acting_member();
            }
            Ok(())
        })?;
        self.inner.schedules.wake();
        Ok(())
    }

    /// Delete a schedule. The threads it started stay.
    pub fn delete_recurring(&self, project_id: &str, schedule_id: &str) -> Result<()> {
        let project = self.inner.project(project_id)?;
        self.inner.change_recurring(&project.id, |list| {
            let before = list.len();
            list.retain(|s| s.id != schedule_id);
            if list.len() == before {
                bail!("There's no recurring schedule {schedule_id}");
            }
            Ok(())
        })
    }

    /// Start a run now. The next run stays when it was.
    pub async fn run_recurring_now(&self, project_id: &str, schedule_id: &str) -> Result<AgentId> {
        let project = self.inner.project(project_id)?;
        let schedule = self.inner.recurring(&project.id, schedule_id)?;
        let due = Due {
            schedule,
            due: self.inner.schedules.now(),
            reason: "Started by you".into(),
        };
        self.inner.run(due).await
    }

    /// Skip the next run: the one after it is next.
    pub fn skip_next_recurring(&self, project_id: &str, schedule_id: &str) -> Result<()> {
        let project = self.inner.project(project_id)?;
        self.inner.change_schedule(&project.id, schedule_id, |s| {
            let Some(next) = s.next_run else {
                bail!("This schedule is off");
            };
            s.next_run = recurrence::next_after(&s.recurrence, &zone_of(s), next);
            Ok(())
        })?;
        self.inner.schedules.wake();
        Ok(())
    }

    /// Who pays for a schedule's runs, for role checks; `None` is the host's own person.
    pub(crate) fn recurring_payer(&self, project_id: &str, schedule_id: &str) -> Option<MemberId> {
        let schedule = self.inner.recurring(project_id, schedule_id).ok()?;
        schedule.payer
    }
}

impl Inner {
    /// Look at every project's recurring schedules: start the runs that are
    /// due and record the ones missed. Returns how long until the next is due.
    pub(super) async fn check_recurring(self: &Arc<Self>) -> Option<Duration> {
        let now = self.schedules.now();
        let grace = self.prefs().u64(keys::MISSED_RUN_GRACE_HOURS) * 3_600_000;
        let projects = self.projects.lock().expect("projects lock").clone();
        let mut next: Option<Duration> = None;
        for project in projects {
            for schedule in self.store.recurring(&project.id) {
                let Some(due) = schedule.next_run.filter(|_| schedule.enabled) else {
                    continue;
                };
                if due > now {
                    let wait = Duration::from_millis(due - now);
                    next = Some(next.map_or(wait, |n| n.min(wait)));
                    continue;
                }
                match self.claim(&project.id, &schedule.id, now, grace) {
                    Ok(Some(due)) => {
                        let inner = Arc::clone(self);
                        tokio::spawn(async move {
                            let id = due.schedule.id.clone();
                            if let Err(e) = inner.run(due).await {
                                tracing::warn!("recurring schedule {id} couldn't run: {e:#}");
                            }
                        });
                    }
                    Ok(None) => {}
                    Err(e) => tracing::warn!("couldn't claim a recurring run: {e:#}"),
                }
            }
        }
        next
    }

    /// Take a due run, once: its next run moves on past `now` and is saved
    /// before anything starts. Of several runs missed while Muon was closed,
    /// only the latest counts, and only if it's within `grace`; otherwise
    /// it's recorded as missed and nothing starts.
    fn claim(
        &self,
        project: &ProjectId,
        id: &str,
        now: Millis,
        grace: Millis,
    ) -> Result<Option<Due>> {
        self.change_schedule(project, id, |s| {
            let Some(first) = s.next_run.filter(|d| s.enabled && *d <= now) else {
                return Ok(None);
            };
            let zone = zone_of(s);
            let due = recurrence::latest_due(&s.recurrence, &zone, first, now);
            s.next_run = recurrence::next_after(&s.recurrence, &zone, now);
            let late = now.saturating_sub(due);
            if late > grace.max(ON_TIME) {
                s.last_run = Some(RecurringRun::Missed { due });
                return Ok(None);
            }
            let reason = match late > ON_TIME {
                false => capitalized(&describe(&s.recurrence)),
                true => format!(
                    "Due {}, while Muon was closed or asleep",
                    recurrence::run_time(due, &zone)
                ),
            };
            Ok(Some(Due {
                schedule: s.clone(),
                due,
                reason,
            }))
        })
    }

    /// Start a run and record how it went. A project whose folder is gone
    /// can't run anything, so its schedule turns off.
    async fn run(self: &Arc<Self>, due: Due) -> Result<AgentId> {
        let Due {
            schedule,
            due,
            reason,
        } = due;
        let project = self.project(&schedule.project_id)?;
        let gone = !Path::new(&project.path).is_dir();
        let started = match gone {
            true => Err(anyhow!("The project's folder is gone")),
            false => self.start_run(&project, &schedule, due, reason).await,
        };
        let record = match &started {
            Ok(thread_id) => RecurringRun::Started {
                due,
                thread_id: thread_id.clone(),
            },
            Err(e) => RecurringRun::Failed {
                due,
                error: format!("{e:#}"),
            },
        };
        let recorded = self.change_schedule(&project.id, &schedule.id, |s| {
            s.last_run = Some(record);
            if gone {
                s.enabled = false;
                s.next_run = None;
            }
            Ok(())
        });
        if let Err(e) = recorded {
            tracing::warn!("couldn't record a recurring run: {e:#}");
        }
        started
    }

    /// A fresh thread for one run: its worktree from the schedule's base
    /// (fetched first if asked), a note about what it is, and its prompt.
    async fn start_run(
        self: &Arc<Self>,
        project: &Project,
        schedule: &RecurringSchedule,
        due: Millis,
        reason: String,
    ) -> Result<AgentId> {
        let zone = zone_of(schedule);
        let repo = Path::new(&project.path);
        let base = match self.refresh_is_git(project).await {
            true => Some(run_base(repo, schedule).await?),
            false => None,
        };
        let id = new_id("t");
        let title = format!("{} · {}", schedule.title, recurrence::run_day(due, &zone));
        let sha = base.as_ref().map(|(_, sha)| sha.as_str());
        let workspace = self.prepare_workspace(project, &title, &id, sha).await?;
        let folder_id = schedule
            .folder_id
            .clone()
            .filter(|f| self.store.folders(&project.id).iter().any(|k| &k.id == f));
        let thread_schedule = Schedule {
            prompt: schedule.prompt.clone(),
            trigger: vec![ScheduleCondition::At { time: due }],
            state: ScheduleState::Fired,
            blocked_reason: None,
            base: ScheduleBase {
                thread_id: None,
                branch: base.as_ref().map(|(name, _)| name.clone()),
            },
            scheduled_by: None,
            payer: schedule.payer.clone(),
            recurring: Some(RecurringOrigin {
                schedule_id: schedule.id.clone(),
                title: schedule.title.clone(),
            }),
        };
        let info = AgentInfo {
            id: id.clone(),
            parent_id: None,
            root_id: id.clone(),
            project_id: project.id.clone(),
            kind: AgentKind::Thread,
            title,
            color: self.next_color(),
            options: schedule.options.clone(),
            cwd: workspace.cwd.to_string_lossy().into_owned(),
            branch: workspace.branch,
            forked_from: None,
            created_at: now_ms(),
            updates_context: false,
            runner: None,
            started_by: schedule.payer.clone(),
        };
        let conversation = Conversation {
            base_sha: workspace.base_sha,
            title_locked: true,
            folder_id: folder_id.clone(),
            folder_locked: folder_id.is_some(),
            schedule: Some(thread_schedule.clone()),
            ..Conversation::default()
        };
        let thread = self.start_thread(info.clone(), conversation);
        thread.emit(&self.emitter, AgentEvent::Spawned { agent: info });
        if let Some(reason) = workspace.in_place {
            let message = reason.notice().to_owned();
            thread.emit(&self.emitter, AgentEvent::Notice { message });
        }
        thread.emit(
            &self.emitter,
            AgentEvent::Scheduled {
                schedule: thread_schedule,
            },
        );
        if folder_id.is_some() {
            thread.emit(&self.emitter, AgentEvent::MovedToFolder { folder_id });
        }
        thread.emit(&self.emitter, AgentEvent::ScheduleFired { reason });
        self.save(&thread).await;
        self.leave_note(&id, note(schedule, &zone, due, base.as_ref()));
        // The run is its payer's turn: in a shared project, their Muon runs it.
        let message = UserMessage {
            by: schedule.payer.clone(),
            ..UserMessage::from(schedule.prompt.clone())
        };
        thread.queue_message(message, None)?;
        Ok(id)
    }

    /// Check a request from the user or an agent.
    pub(super) fn template(
        &self,
        project: &ProjectId,
        request: RecurringRequest,
    ) -> Result<Template> {
        let prompt = request.prompt.trim().to_owned();
        if prompt.is_empty() {
            bail!("Say what each run should do");
        }
        let title = match request.title.trim() {
            "" => title_from(&prompt),
            title => title.to_owned(),
        };
        let recurrence = recurrence::check(request.recurrence).map_err(anyhow::Error::msg)?;
        let time_zone = request
            .time_zone
            .filter(|z| !z.trim().is_empty())
            .unwrap_or_else(recurrence::system_time_zone);
        let zone = recurrence::time_zone(&time_zone).map_err(anyhow::Error::msg)?;
        let base = request
            .base
            .map(|b| b.trim().to_owned())
            .filter(|b| !b.is_empty());
        if base.as_deref().is_some_and(|b| b.starts_with('-')) {
            bail!("{base:?} isn't a branch");
        }
        let folder_id = request.folder_id.filter(|f| !f.is_empty());
        if let Some(folder) = &folder_id
            && !self.store.folders(project).iter().any(|f| &f.id == folder)
        {
            bail!("There's no folder {folder} in this project");
        }
        Ok(Template {
            title,
            prompt,
            recurrence,
            time_zone,
            zone,
            base,
            fetch_first: request.fetch_first,
            options: request.options,
            folder_id,
        })
    }

    /// Save a new schedule made from `template`, on from now.
    pub(super) fn add_recurring(
        &self,
        project: &ProjectId,
        template: Template,
    ) -> Result<RecurringSchedule> {
        let now = self.schedules.now();
        let schedule = RecurringSchedule {
            id: new_id("r"),
            project_id: project.clone(),
            next_run: recurrence::next_after(&template.recurrence, &template.zone, now),
            title: template.title,
            prompt: template.prompt,
            recurrence: template.recurrence,
            time_zone: template.time_zone,
            base: template.base,
            fetch_first: template.fetch_first,
            options: template.options,
            folder_id: template.folder_id,
            enabled: true,
            payer: acting_member(),
            last_run: None,
            runner: None,
            created_at: now_ms(),
        };
        let added = schedule.clone();
        self.change_recurring(project, move |list| {
            list.push(added);
            Ok(())
        })?;
        self.schedules.wake();
        Ok(schedule)
    }

    fn recurring(&self, project: &str, id: &str) -> Result<RecurringSchedule> {
        self.store
            .recurring(&project.to_owned())
            .into_iter()
            .find(|s| s.id == id)
            .ok_or_else(|| anyhow!("There's no recurring schedule {id}"))
    }

    /// Change one schedule and tell the UI.
    fn change_schedule<T>(
        &self,
        project: &ProjectId,
        id: &str,
        change: impl FnOnce(&mut RecurringSchedule) -> Result<T>,
    ) -> Result<T> {
        self.change_recurring(project, |list| {
            let schedule = list
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or_else(|| anyhow!("There's no recurring schedule {id}"))?;
            change(schedule)
        })
    }

    /// Edit a project's recurring schedules and tell the UI. Nothing is saved when `change` fails.
    fn change_recurring<T>(
        &self,
        project: &ProjectId,
        change: impl FnOnce(&mut Vec<RecurringSchedule>) -> Result<T>,
    ) -> Result<T> {
        let (out, schedules) = self.store.update_recurring(project, change)?;
        self.emitter
            .engine_event(EngineEvent::RecurringSchedulesChanged {
                project_id: project.clone(),
                schedules,
            });
        Ok(out)
    }
}

/// The schedule's time zone; UTC if it's no longer known.
fn zone_of(schedule: &RecurringSchedule) -> TimeZone {
    recurrence::time_zone(&schedule.time_zone).unwrap_or(TimeZone::UTC)
}

/// What a run starts from, by name and commit: the schedule's base, or
/// the project's main branch, which after a fetch is the remote's.
/// Fetching updates only remote-tracking branches, never the checkout.
async fn run_base(repo: &Path, schedule: &RecurringSchedule) -> Result<(String, String)> {
    if schedule.fetch_first {
        browse::fetch(repo).await.context("git fetch failed")?;
    }
    let name = match &schedule.base {
        Some(base) => base.clone(),
        None => main_branch(repo, schedule.fetch_first).await,
    };
    let sha = browse::resolve(repo, &name).await?;
    Ok((name, sha))
}

async fn main_branch(repo: &Path, fetched: bool) -> String {
    let Some(main) = browse::default_branch(repo).await else {
        return "HEAD".into();
    };
    let remote = format!("{}/{main}", browse::ORIGIN);
    if fetched && !main.contains('/') && git::rev_parse(repo, &remote).await.is_ok() {
        return remote;
    }
    main
}

/// What a run is told after its prompt.
fn note(
    schedule: &RecurringSchedule,
    zone: &TimeZone,
    due: Millis,
    base: Option<&(String, String)>,
) -> String {
    let mut lines = vec![format!(
        "[Recurring schedule] This thread is one run of the recurring schedule “{}”, which \
         starts a new thread {} ({}). This run was due {}. Earlier runs were threads of their own.",
        schedule.title,
        describe(&schedule.recurrence),
        schedule.time_zone,
        recurrence::run_time(due, zone),
    )];
    if let Some((name, sha)) = base {
        let short = sha.get(..7).unwrap_or(sha);
        let fetched = match schedule.fetch_first {
            true => ", fetched just now",
            false => "",
        };
        lines.push(format!(
            "Your worktree starts from `{name}` at {short}{fetched}."
        ));
    }
    lines.push(problems::UNATTENDED_NOTE.to_owned());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{AgentOptions, Effort, PermissionMode, Recurrence, TimeOfDay};

    #[test]
    fn the_note_says_which_schedule_and_where_it_starts() {
        let schedule = RecurringSchedule {
            id: "r_1".into(),
            project_id: "p_1".into(),
            title: "Weekly dependency check".into(),
            prompt: "Update the dependencies".into(),
            recurrence: Recurrence::Weekly {
                days: vec![1],
                at: TimeOfDay { hour: 9, minute: 0 },
            },
            time_zone: "UTC".into(),
            base: Some("origin/main".into()),
            fetch_first: true,
            options: AgentOptions {
                model: "test".into(),
                effort: Effort::Low,
                mode: PermissionMode::FullAuto,
            },
            folder_id: None,
            enabled: true,
            payer: None,
            last_run: None,
            next_run: None,
            runner: None,
            created_at: 0,
        };
        let monday = 1_796_634_000_000; // 2026-12-07T09:00:00Z
        let base = ("origin/main".to_owned(), "0123456789abcdef".to_owned());
        let note = note(&schedule, &TimeZone::UTC, monday, Some(&base));
        assert!(note.contains(
            "“Weekly dependency check”, which starts a new thread every Monday at 9:00 (UTC)"
        ));
        assert!(note.contains("due Mon Dec 7, 9:00"));
        assert!(note.contains("starts from `origin/main` at 0123456, fetched just now."));
        assert!(note.ends_with(problems::UNATTENDED_NOTE));
    }
}
