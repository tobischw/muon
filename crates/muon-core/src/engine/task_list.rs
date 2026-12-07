//! The task list as the model reads it.

use crate::protocol::{Task, TaskStatus};

/// Done tasks out of those still planned (cancelled ones don't count).
pub fn progress(tasks: &[Task]) -> (usize, usize) {
    let planned = tasks.iter().filter(|t| t.status != TaskStatus::Cancelled);
    let done = planned
        .clone()
        .filter(|t| t.status == TaskStatus::Done)
        .count();
    (done, planned.count())
}

/// The whole list, compactly, as the tool returns it to the model.
pub fn for_model(tasks: &[Task]) -> String {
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

/// The status as the model writes it.
pub fn wire_name(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Pending => "pending",
        TaskStatus::InProgress => "in_progress",
        TaskStatus::Done => "done",
        TaskStatus::Blocked => "blocked",
        TaskStatus::Cancelled => "cancelled",
    }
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
    }

    #[test]
    fn warns_about_several_tasks_in_progress() {
        let tasks = [
            task(1, "A", TaskStatus::InProgress),
            task(2, "B", TaskStatus::InProgress),
        ];
        assert!(for_model(&tasks).contains("Keep exactly one in_progress"));
    }
}
