//! Task lists as text: for the model, for tool-call titles, and for notes.

use super::ops::Change;
use crate::protocol::{Task, TaskStatus};

/// Done tasks out of those still planned (cancelled ones don't count).
pub(crate) fn progress(tasks: &[Task]) -> (usize, usize) {
    let planned = tasks.iter().filter(|t| t.status != TaskStatus::Cancelled);
    let done = planned
        .clone()
        .filter(|t| t.status == TaskStatus::Done)
        .count();
    (done, planned.count())
}

/// The short result shown on the tool call's row, e.g. "3/7".
pub(crate) fn summary(tasks: &[Task]) -> String {
    if tasks.is_empty() {
        return "empty".into();
    }
    let (done, total) = progress(tasks);
    format!("{done}/{total}")
}

/// The whole list, compactly, as the tool returns it to the model.
pub(crate) fn for_model(tasks: &[Task]) -> String {
    if tasks.is_empty() {
        return "The task list is empty.".into();
    }
    let (done, total) = progress(tasks);
    let mut text = format!("Tasks ({done}/{total} done):");
    for task in tasks {
        text.push_str(&format!(
            "\n#{} [{}] {}",
            task.id,
            wire_name(task.status),
            task.title
        ));
        if let Some(note) = &task.note {
            text.push_str(&format!(" — note: {note}"));
        }
    }
    let in_progress = tasks
        .iter()
        .filter(|t| t.status == TaskStatus::InProgress)
        .count();
    if in_progress > 1 {
        text.push_str(&format!(
            "\n\n{in_progress} tasks are in_progress. Keep exactly one in_progress, and mark the others pending or done."
        ));
    }
    text
}

/// One line on how an agent's plan is going, e.g. "3/7 done, now: Write tests". `None` without tasks.
pub(crate) fn progress_line(tasks: &[Task]) -> Option<String> {
    if tasks.is_empty() {
        return None;
    }
    let (done, total) = progress(tasks);
    let mut line = format!("{done}/{total} done");
    let with = |status| tasks.iter().filter(move |t| t.status == status);
    if let Some(current) = with(TaskStatus::InProgress).next() {
        line.push_str(&format!(", now: {}", current.title));
    }
    for blocked in with(TaskStatus::Blocked) {
        line.push_str(&format!(", blocked: {}", blocked.title));
    }
    Some(line)
}

/// The tool call's title in the transcript: what moved forward, else what changed.
pub(crate) fn headline(changes: &[Change]) -> String {
    if let Some(count) = changes.iter().rev().find_map(|c| match c {
        Change::Planned { count } => Some(*count),
        _ => None,
    }) {
        return match count {
            0 => "Cleared the task list".into(),
            1 => "Planned 1 task".into(),
            n => format!("Planned {n} tasks"),
        };
    }
    let progress: Vec<String> = changes
        .iter()
        .filter_map(|c| match c {
            Change::Status { title, status, .. } => match status {
                TaskStatus::Done => Some(format!("Done: {title}")),
                TaskStatus::InProgress => Some(format!("Started: {title}")),
                TaskStatus::Blocked => Some(format!("Blocked: {title}")),
                _ => None,
            },
            _ => None,
        })
        .collect();
    if !progress.is_empty() {
        return progress.join(" · ");
    }
    match changes {
        [] => "Checked tasks".into(),
        [only] => capitalized(&sentence(only)),
        [first, rest @ ..] => format!("{} (+{} more)", capitalized(&sentence(first)), rest.len()),
    }
}

/// What the agent is told after the user edits its list. `None` if nothing changed.
pub(crate) fn user_note(changes: &[Change]) -> Option<String> {
    if changes.is_empty() {
        return None;
    }
    let said: Vec<String> = changes.iter().map(sentence).collect();
    Some(format!(
        "[Muon] The user changed your task list: {}. Follow the updated plan.",
        said.join("; ")
    ))
}

fn sentence(change: &Change) -> String {
    match change {
        Change::Planned { count: 0 } => "cleared the list".into(),
        Change::Planned { count } => format!("replaced the plan with {count} tasks"),
        Change::Added { id, title } => format!("added task {id} \"{title}\""),
        Change::Status { id, title, status } => {
            format!("marked task {id} \"{title}\" {}", label(*status))
        }
        Change::Renamed { id, title } => format!("renamed task {id} to \"{title}\""),
        Change::Edited { id, title } => format!("edited the details of task {id} \"{title}\""),
        Change::Removed { id, title } => format!("removed task {id} \"{title}\""),
        Change::Moved {
            id,
            title,
            before: Some(before),
        } => format!("moved task {id} \"{title}\" before task {before}"),
        Change::Moved { id, title, .. } => format!("moved task {id} \"{title}\" to the end"),
    }
}

fn label(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::InProgress => "in progress",
        other => wire_name(other),
    }
}

/// The status as the model writes it.
fn wire_name(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Pending => "pending",
        TaskStatus::InProgress => "in_progress",
        TaskStatus::Done => "done",
        TaskStatus::Blocked => "blocked",
        TaskStatus::Cancelled => "cancelled",
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: u32, title: &str, status: TaskStatus) -> Task {
        Task {
            id,
            title: title.into(),
            detail: None,
            status,
            note: None,
        }
    }

    #[test]
    fn lists_tasks_with_progress_and_notes() {
        let mut tasks = vec![
            task(1, "Read", TaskStatus::Done),
            task(2, "Write", TaskStatus::InProgress),
            task(3, "Ship", TaskStatus::Blocked),
            task(4, "Gold-plate", TaskStatus::Cancelled),
        ];
        tasks[2].note = Some("needs a token".into());
        assert_eq!(
            for_model(&tasks),
            "Tasks (1/3 done):\n#1 [done] Read\n#2 [in_progress] Write\n#3 [blocked] Ship — note: needs a token\n#4 [cancelled] Gold-plate"
        );
        assert_eq!(summary(&tasks), "1/3");
        assert_eq!(
            progress_line(&tasks).unwrap(),
            "1/3 done, now: Write, blocked: Ship"
        );
        assert_eq!(progress_line(&[]), None);
    }

    #[test]
    fn warns_about_several_tasks_in_progress() {
        let tasks = [
            task(1, "A", TaskStatus::InProgress),
            task(2, "B", TaskStatus::InProgress),
        ];
        assert!(for_model(&tasks).contains("Keep exactly one in_progress"));
    }

    #[test]
    fn headlines_lead_with_progress() {
        let done = Change::Status {
            id: 1,
            title: "Read".into(),
            status: TaskStatus::Done,
        };
        let started = Change::Status {
            id: 2,
            title: "Write".into(),
            status: TaskStatus::InProgress,
        };
        assert_eq!(headline(&[done, started]), "Done: Read · Started: Write");
        assert_eq!(headline(&[Change::Planned { count: 4 }]), "Planned 4 tasks");
        let added = Change::Added {
            id: 5,
            title: "Test".into(),
        };
        let removed = Change::Removed {
            id: 3,
            title: "Old".into(),
        };
        assert_eq!(
            headline(&[added, removed]),
            "Added task 5 \"Test\" (+1 more)"
        );
        assert_eq!(headline(&[]), "Checked tasks");
    }

    #[test]
    fn notes_say_what_the_user_changed() {
        let changes = [
            Change::Added {
                id: 4,
                title: "Docs".into(),
            },
            Change::Status {
                id: 2,
                title: "Write".into(),
                status: TaskStatus::Cancelled,
            },
        ];
        assert_eq!(
            user_note(&changes).unwrap(),
            "[Muon] The user changed your task list: added task 4 \"Docs\"; marked task 2 \"Write\" cancelled. Follow the updated plan."
        );
        assert_eq!(user_note(&[]), None);
    }
}
