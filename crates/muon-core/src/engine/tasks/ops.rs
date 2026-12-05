//! Applying task ops to a list: pure, validated, all or nothing.

use crate::protocol::{NewTask, Task, TaskId, TaskOp, TaskStatus};

/// Longest list an agent may keep; a plan longer than this isn't a plan.
const MAX_TASKS: usize = 50;
const MAX_TITLE_CHARS: usize = 200;
const MAX_TEXT_CHARS: usize = 2000;

/// What one op did: it titles the tool call and tells the agent about user edits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Change {
    Planned {
        count: usize,
    },
    Added {
        id: TaskId,
        title: String,
    },
    Status {
        id: TaskId,
        title: String,
        status: TaskStatus,
    },
    Renamed {
        id: TaskId,
        title: String,
    },
    /// Its detail or note changed.
    Edited {
        id: TaskId,
        title: String,
    },
    Removed {
        id: TaskId,
        title: String,
    },
    Moved {
        id: TaskId,
        title: String,
        before: Option<TaskId>,
    },
}

pub(crate) struct Applied {
    pub tasks: Vec<Task>,
    pub changes: Vec<Change>,
}

/// Apply `ops` in order to a copy of `tasks`. Any invalid op rejects the whole batch.
pub(crate) fn apply(tasks: &[Task], ops: &[TaskOp]) -> Result<Applied, String> {
    let mut list = tasks.to_vec();
    let mut changes = Vec::new();
    for (i, op) in ops.iter().enumerate() {
        if let Err(error) = apply_op(&mut list, op, &mut changes) {
            let which = if ops.len() > 1 {
                format!("Op {} ({}): ", i + 1, op_name(op))
            } else {
                String::new()
            };
            return Err(format!("{which}{error} Nothing was changed."));
        }
    }
    if list.len() > MAX_TASKS {
        return Err(format!(
            "A list holds at most {MAX_TASKS} tasks; group smaller steps into one. Nothing was changed."
        ));
    }
    Ok(Applied {
        tasks: list,
        changes,
    })
}

fn apply_op(list: &mut Vec<Task>, op: &TaskOp, changes: &mut Vec<Change>) -> Result<(), String> {
    match op {
        TaskOp::Set { tasks } => {
            *list = (1..)
                .zip(tasks)
                .map(|(id, task)| new_task(id, task))
                .collect::<Result<_, _>>()?;
            changes.push(Change::Planned { count: list.len() });
        }
        TaskOp::Add {
            title,
            detail,
            status,
            before,
        } => {
            let task = Task {
                id: list.iter().map(|t| t.id).max().unwrap_or(0) + 1,
                title: clean_title(title)?,
                detail: clean_text(detail.as_deref(), "detail")?,
                status: status.unwrap_or(TaskStatus::Pending),
                note: None,
            };
            let at = match before {
                Some(before) => position(list, *before)?,
                None => list.len(),
            };
            changes.push(Change::Added {
                id: task.id,
                title: task.title.clone(),
            });
            list.insert(at, task);
        }
        TaskOp::Update {
            id,
            title,
            detail,
            status,
            note,
        } => {
            if title.is_none() && detail.is_none() && status.is_none() && note.is_none() {
                return Err(format!(
                    "Nothing to update on task {id}: give a title, detail, status or note."
                ));
            }
            let at = position(list, *id)?;
            let task = &mut list[at];
            if let Some(title) = title {
                let title = clean_title(title)?;
                if title != task.title {
                    task.title = title;
                    changes.push(Change::Renamed {
                        id: *id,
                        title: task.title.clone(),
                    });
                }
            }
            if let Some(status) = *status
                && status != task.status
            {
                task.status = status;
                changes.push(Change::Status {
                    id: *id,
                    title: task.title.clone(),
                    status,
                });
            }
            let mut edited = false;
            if let Some(detail) = detail {
                let detail = clean_text(Some(detail), "detail")?;
                edited |= detail != task.detail;
                task.detail = detail;
            }
            if let Some(note) = note {
                let note = clean_text(Some(note), "note")?;
                edited |= note != task.note;
                task.note = note;
            }
            if edited {
                changes.push(Change::Edited {
                    id: *id,
                    title: task.title.clone(),
                });
            }
        }
        TaskOp::Remove { id } => {
            let task = list.remove(position(list, *id)?);
            changes.push(Change::Removed {
                id: task.id,
                title: task.title,
            });
        }
        TaskOp::Move { id, before } => {
            if *before == Some(*id) {
                return Err(format!("Task {id} can't move before itself."));
            }
            let from = position(list, *id)?;
            if let Some(before) = before {
                position(list, *before)?;
            }
            let task = list.remove(from);
            let to = match before {
                Some(before) => position(list, *before)?,
                None => list.len(),
            };
            if to != from {
                changes.push(Change::Moved {
                    id: task.id,
                    title: task.title.clone(),
                    before: *before,
                });
            }
            list.insert(to, task);
        }
    }
    Ok(())
}

fn new_task(id: TaskId, task: &NewTask) -> Result<Task, String> {
    Ok(Task {
        id,
        title: clean_title(&task.title)?,
        detail: clean_text(task.detail.as_deref(), "detail")?,
        status: task.status.unwrap_or(TaskStatus::Pending),
        note: clean_text(task.note.as_deref(), "note")?,
    })
}

fn position(list: &[Task], id: TaskId) -> Result<usize, String> {
    list.iter().position(|t| t.id == id).ok_or_else(|| {
        let ids: Vec<String> = list.iter().map(|t| t.id.to_string()).collect();
        if ids.is_empty() {
            format!("There's no task {id}: the list is empty.")
        } else {
            format!("There's no task {id}. The ids are {}.", ids.join(", "))
        }
    })
}

/// Titles are one line: whitespace (including newlines) collapses to single spaces.
fn clean_title(title: &str) -> Result<String, String> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        return Err("A task needs a title.".into());
    }
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(format!(
            "Keep titles under {MAX_TITLE_CHARS} characters; put the rest in `detail`."
        ));
    }
    Ok(title)
}

/// Optional text; empty means none.
fn clean_text(text: Option<&str>, field: &str) -> Result<Option<String>, String> {
    let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(format!(
            "Keep the {field} under {MAX_TEXT_CHARS} characters."
        ));
    }
    Ok(Some(text.to_owned()))
}

fn op_name(op: &TaskOp) -> &'static str {
    match op {
        TaskOp::Set { .. } => "set",
        TaskOp::Add { .. } => "add",
        TaskOp::Update { .. } => "update",
        TaskOp::Remove { .. } => "remove",
        TaskOp::Move { .. } => "move",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn ops(value: Value) -> Vec<TaskOp> {
        serde_json::from_value(value).unwrap()
    }

    fn planned(titles: &[&str]) -> Vec<Task> {
        let tasks: Vec<Value> = titles.iter().map(|t| json!({ "title": t })).collect();
        apply(&[], &ops(json!([{ "op": "set", "tasks": tasks }])))
            .unwrap()
            .tasks
    }

    fn titles(tasks: &[Task]) -> Vec<&str> {
        tasks.iter().map(|t| t.title.as_str()).collect()
    }

    #[test]
    fn set_replaces_the_list_with_fresh_ids() {
        let tasks = planned(&["Read", "Write", "Test"]);
        assert_eq!(tasks.iter().map(|t| t.id).collect::<Vec<_>>(), [1, 2, 3]);
        assert!(tasks.iter().all(|t| t.status == TaskStatus::Pending));

        let applied = apply(
            &tasks,
            &ops(json!([{ "op": "set", "tasks": [{ "title": "Only" }] }])),
        )
        .unwrap();
        assert_eq!(titles(&applied.tasks), ["Only"]);
        assert_eq!(applied.tasks[0].id, 1);
        assert_eq!(applied.changes, [Change::Planned { count: 1 }]);
    }

    #[test]
    fn adds_at_the_end_or_before_a_task_with_the_next_id() {
        let tasks = planned(&["Read", "Write"]);
        let applied = apply(
            &tasks,
            &ops(json!([
                { "op": "add", "title": "Ship" },
                { "op": "add", "title": "Plan", "before": 1, "status": "in_progress" },
            ])),
        )
        .unwrap();
        assert_eq!(titles(&applied.tasks), ["Plan", "Read", "Write", "Ship"]);
        assert_eq!(applied.tasks[0].id, 4);
        assert_eq!(applied.tasks[0].status, TaskStatus::InProgress);
    }

    #[test]
    fn updates_report_only_what_changed() {
        let tasks = planned(&["Read", "Write"]);
        let applied = apply(
            &tasks,
            &ops(json!([
                { "op": "update", "id": 1, "status": "done", "note": "  Found 3 callers  " },
                { "op": "update", "id": "#2", "status": "pending", "title": "Write  it\nall" },
            ])),
        )
        .unwrap();
        assert_eq!(applied.tasks[0].note.as_deref(), Some("Found 3 callers"));
        assert_eq!(applied.tasks[1].title, "Write it all");
        assert_eq!(
            applied.changes,
            [
                Change::Status {
                    id: 1,
                    title: "Read".into(),
                    status: TaskStatus::Done
                },
                Change::Edited {
                    id: 1,
                    title: "Read".into()
                },
                Change::Renamed {
                    id: 2,
                    title: "Write it all".into()
                },
            ]
        );

        let cleared = apply(
            &applied.tasks,
            &ops(json!([{ "op": "update", "id": 1, "note": "" }])),
        )
        .unwrap();
        assert_eq!(cleared.tasks[0].note, None);
    }

    #[test]
    fn accepts_common_status_spellings() {
        let tasks = planned(&["Read"]);
        let applied = apply(
            &tasks,
            &ops(json!([{ "op": "update", "id": 1, "status": "completed" }])),
        )
        .unwrap();
        assert_eq!(applied.tasks[0].status, TaskStatus::Done);
    }

    #[test]
    fn removes_and_moves() {
        let tasks = planned(&["A", "B", "C", "D"]);
        let applied = apply(
            &tasks,
            &ops(json!([
                { "op": "remove", "id": 2 },
                { "op": "move", "id": 4, "before": 1 },
                { "op": "move", "id": 1 },
            ])),
        )
        .unwrap();
        assert_eq!(titles(&applied.tasks), ["D", "C", "A"]);
        assert_eq!(applied.changes.len(), 3);

        // Moving to where it already is changes nothing.
        let unchanged = apply(&applied.tasks, &ops(json!([{ "op": "move", "id": 1 }]))).unwrap();
        assert!(unchanged.changes.is_empty());
    }

    #[test]
    fn a_bad_op_rejects_the_whole_batch() {
        let tasks = planned(&["A", "B"]);
        let error = apply(
            &tasks,
            &ops(json!([
                { "op": "update", "id": 1, "status": "done" },
                { "op": "remove", "id": 9 },
            ])),
        )
        .err()
        .unwrap();
        assert_eq!(
            error,
            "Op 2 (remove): There's no task 9. The ids are 1, 2. Nothing was changed."
        );
    }

    #[test]
    fn validates_input() {
        let tasks = planned(&["A"]);
        let fails = |value: Value| apply(&tasks, &ops(value)).err().unwrap();
        assert!(fails(json!([{ "op": "add", "title": "   " }])).contains("needs a title"));
        assert!(fails(json!([{ "op": "add", "title": "x".repeat(201) }])).contains("under 200"));
        assert!(fails(json!([{ "op": "update", "id": 1 }])).contains("Nothing to update"));
        assert!(fails(json!([{ "op": "move", "id": 1, "before": 1 }])).contains("before itself"));
        assert!(fails(json!([{ "op": "add", "title": "B", "before": 7 }])).contains("no task 7"));
        let many: Vec<Value> = (0..51)
            .map(|i| json!({ "title": format!("T{i}") }))
            .collect();
        assert!(fails(json!([{ "op": "set", "tasks": many }])).contains("at most 50"));
        assert!(
            apply(&[], &ops(json!([{ "op": "remove", "id": 1 }])))
                .err()
                .unwrap()
                .contains("the list is empty")
        );
    }

    #[test]
    fn ids_must_be_numbers() {
        let parsed: Result<Vec<TaskOp>, _> =
            serde_json::from_value(json!([{ "op": "remove", "id": "first" }]));
        assert!(parsed.unwrap_err().to_string().contains("not a task id"));
    }
}
