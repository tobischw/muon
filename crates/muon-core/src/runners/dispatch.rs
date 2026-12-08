//! Running a [`Command`] on a runner's engine. Both transports end here:
//! the in-process one directly, the HTTP one through the runner host; and a
//! shared host's members through the Chamber session loop.

use anyhow::Result;
use serde::Serialize;
use serde_json::Value;

use super::auth::{Caller, Identity, Role, authorize, looseness, not_found};
use super::wire::{Action, Command, Subject};
use crate::chamber::{ChamberError, ErrorCode};
use crate::engine::{Engine, NewMessage, NewThread, as_actor};
use crate::protocol::{MemoryScope, ProcessInfo, ProjectMemory};

/// Check that `identity` may run `command`, then run it as them.
pub async fn dispatch(engine: &Engine, identity: &Identity, command: Command) -> Result<Value> {
    dispatch_as(engine, &Caller::Client(identity), command).await
}

/// Check that `caller` may run `command`, then run it as them. A member's
/// lists hold only their projects' threads and processes, and no one
/// else's terminals.
pub async fn dispatch_as(engine: &Engine, caller: &Caller<'_>, command: Command) -> Result<Value> {
    check(engine, caller, &command)?;
    let (threads, processes) = (
        matches!(command, Command::ListThreads),
        matches!(command, Command::ListProcesses { .. }),
    );
    let value = as_actor(caller.actor(), run(engine, command)).await?;
    Ok(match caller {
        Caller::Member { .. } if threads => visible_threads(caller, value),
        Caller::Member { .. } if processes => visible_processes(engine, caller, value)?,
        _ => value,
    })
}

/// The project `command` is about: for an answer to a permission request,
/// question or proposal, the project of the agent that asked.
pub fn project_of(engine: &Engine, command: &Command) -> Option<String> {
    match command.subject() {
        Subject::Project(id) => Some(id.to_owned()),
        Subject::Agent(id) => engine.project_of(id),
        Subject::Pending(id) => engine.project_of_pending(id),
        Subject::NewThread => match command {
            Command::CreateThread { project_id, .. }
            | Command::ScheduleThread { project_id, .. } => Some(project_id.clone()),
            _ => None,
        },
        Subject::Everyone => None,
    }
}

/// Whether `caller` may run `command`, in the project it's about.
pub fn check(engine: &Engine, caller: &Caller, command: &Command) -> Result<()> {
    if let (Caller::Member { .. }, Command::Pin { .. }) = (caller, command) {
        // One person's sidebar: kept on each client (protocol §4.2).
        return Err(ChamberError::new(
            ErrorCode::Unsupported,
            "Pins are kept on your own computer.",
        )
        .into());
    }
    let project = project_of(engine, command);
    // Seeing the project comes first, so the ownership rules below can't
    // tell a member anything about a project they aren't in. Something
    // that doesn't exist looks the same as something hidden.
    match &project {
        Some(project) => authorize(caller, Some(project), Action::View)?,
        None if caller.member().is_some() && command.subject() != Subject::Everyone => {
            return Err(not_found().into());
        }
        None => {}
    }
    if caller.member().is_some()
        && let Some(process) = process_named(engine, command)
        && !sees_process(engine, caller, &process)
    {
        return Err(not_found().into());
    }
    authorize(caller, project.as_deref(), action(engine, caller, command))
}

/// The process `command` is about, if it's about one.
fn process_named(engine: &Engine, command: &Command) -> Option<ProcessInfo> {
    use Command::*;
    match command {
        ProcessOutput { process_id }
        | StopProcess { process_id }
        | WriteProcessInput { process_id, .. }
        | ResizeProcess { process_id, .. }
        | ShareTerminal { process_id, .. } => engine.process(process_id),
        _ => None,
    }
}

/// Whether `caller` may know of `process`: one in a project they're in,
/// unless it's a terminal someone else opened (protocol §4.4). The owner's
/// computer runs every one, so the owner sees them all.
fn sees_process(engine: &Engine, caller: &Caller, process: &ProcessInfo) -> bool {
    let Some(member) = caller.member() else {
        return true;
    };
    let role = engine
        .project_of(&process.thread_id)
        .and_then(|project| caller.role_in(&project));
    match role {
        None => false,
        Some(Role::Owner) => true,
        Some(_) => !process.terminal || process.opened_by.as_ref() == Some(member),
    }
}

/// The command's action, with protocol §4.2's rules about whose thing it
/// is: acting on what another person started, loosening an agent's
/// permissions, or answering a question addressed to someone else needs
/// `approve`.
fn action(engine: &Engine, caller: &Caller, command: &Command) -> Action {
    use Command::*;
    let me = caller.actor();
    let unless_mine = |owner: Option<String>| {
        if owner == me {
            Action::Send
        } else {
            Action::Approve
        }
    };
    match command {
        CancelQueuedMessage {
            agent_id,
            message_id,
        }
        | InterruptWith {
            agent_id,
            message_id,
        } => unless_mine(engine.queued_by(agent_id, message_id)),
        Rename { agent_id, .. } | Archive { agent_id, .. } => {
            unless_mine(engine.thread_starter(agent_id))
        }
        UpdateSchedule { thread_id, .. }
        | CancelSchedule { thread_id }
        | CancelReminder { thread_id, .. }
        | RunNow { thread_id } => unless_mine(engine.thread_starter(thread_id)),
        // Someone else's schedule runs on their account: changing it is an approver's call.
        UpdateRecurring {
            project,
            schedule_id,
            ..
        }
        | SetRecurringEnabled {
            project,
            schedule_id,
            ..
        }
        | DeleteRecurring {
            project,
            schedule_id,
        }
        | RunRecurringNow {
            project,
            schedule_id,
        }
        | SkipNextRecurring {
            project,
            schedule_id,
        } => unless_mine(engine.recurring_payer(project, schedule_id)),
        Configure { agent_id, options } => {
            let now = engine.permission_mode(agent_id);
            match now {
                Some(now) if looseness(options.mode) > looseness(now) => Action::Approve,
                _ => Action::Send,
            }
        }
        AnswerQuestion { request_id, .. } => {
            let to = engine.question_to(request_id);
            if to.is_empty() || me.as_ref().is_some_and(|m| to.contains(m)) {
                Action::Send
            } else {
                Action::Approve
            }
        }
        Usage { member, .. } => match member {
            Some(member) if Some(member) == me.as_ref() => Action::View,
            _ => Action::Admin,
        },
        _ => command.action(),
    }
}

/// A list of threads, without those of projects `caller` isn't in.
fn visible_threads(caller: &Caller, mut value: Value) -> Value {
    if let Value::Array(items) = &mut value {
        items.retain(|item| {
            let project = item.get("projectId").and_then(Value::as_str);
            project.is_some_and(|p| caller.sees(p))
        });
    }
    value
}

/// A list of processes, of only those `caller` may know of.
fn visible_processes(engine: &Engine, caller: &Caller, value: Value) -> Result<Value> {
    let processes: Vec<ProcessInfo> = serde_json::from_value(value)?;
    let seen: Vec<ProcessInfo> = processes
        .into_iter()
        .filter(|p| sees_process(engine, caller, p))
        .collect();
    json(seen)
}

fn json(value: impl Serialize) -> Result<Value> {
    Ok(serde_json::to_value(value)?)
}

/// A project's memory as it may leave the host: `MEMORY.md`'s entries.
/// Private memory is its owner's alone (protocol §4.4).
fn shared_only(memory: ProjectMemory) -> ProjectMemory {
    ProjectMemory {
        shared: memory.shared,
        private: Vec::new(),
    }
}

async fn run(engine: &Engine, command: Command) -> Result<Value> {
    use Command::*;
    match command {
        // `base` was checked out by the runner host before this runs.
        CreateThread {
            project_id,
            prompt,
            options,
            attachments,
            share_with,
            focus_file,
            base: _,
        } => {
            let thread = NewThread {
                project_id,
                prompt,
                options,
                attachments,
                share_with,
                focus_file,
            };
            json(engine.create_thread(thread).await?)
        }
        SendMessage {
            agent_id,
            text,
            mode,
            attachments,
            share_with,
            focus_file,
        } => {
            let message = NewMessage {
                text,
                mode,
                attachments,
                share_with,
                focus_file,
            };
            json(engine.send_message(&agent_id, message)?)
        }
        CancelQueuedMessage {
            agent_id,
            message_id,
        } => json(engine.cancel_queued_message(&agent_id, &message_id)?),
        InterruptWith {
            agent_id,
            message_id,
        } => json(engine.interrupt_with(&agent_id, &message_id)?),
        RetryTurn { agent_id } => json(engine.retry_turn(&agent_id).await?),
        ResumeTurn { agent_id } => json(engine.resume_turn(&agent_id).await?),
        Configure { agent_id, options } => json(engine.configure(&agent_id, options).await?),
        Cancel { agent_id } => json(engine.cancel(&agent_id)?),
        Archive { agent_id, archived } => json(engine.archive_thread(&agent_id, archived).await?),
        Delete { agent_id } => json(engine.delete_thread(&agent_id).await?),
        Pin { agent_id, pinned } => json(engine.pin_thread(&agent_id, pinned).await?),
        Rename { agent_id, title } => json(engine.rename_thread(&agent_id, &title).await?),
        MoveToFolder {
            agent_id,
            folder_id,
        } => json(
            engine
                .move_thread_to_folder(&agent_id, folder_id.as_deref())
                .await?,
        ),
        CreateFolder {
            project,
            name,
            parent_id,
        } => json(engine.create_folder(&project, &name, parent_id.as_deref())?),
        RenameFolder {
            project,
            folder_id,
            name,
        } => json(engine.rename_folder(&project, &folder_id, &name)?),
        MoveFolder {
            project,
            folder_id,
            parent_id,
            index,
        } => json(engine.move_folder(&project, &folder_id, parent_id.as_deref(), index)?),
        DeleteFolder { project, folder_id } => {
            json(engine.delete_folder(&project, &folder_id).await?)
        }
        Fork { agent_id, turn } => json(engine.fork(&agent_id, turn).await?),
        ResolvePermission {
            request_id,
            decision,
        } => json(engine.resolve_permission(&request_id, decision)?),
        AnswerQuestion {
            request_id,
            answers,
        } => json(engine.answer_question(&request_id, answers)?),
        ScheduleThread {
            project_id,
            request,
            base: _,
        } => json(engine.schedule_thread(&project_id, request).await?),
        UpdateSchedule { thread_id, edit } => json(engine.update_schedule(&thread_id, edit).await?),
        CancelSchedule { thread_id } => json(engine.cancel_schedule(&thread_id).await?),
        CancelReminder {
            thread_id,
            reminder_id,
        } => json(engine.cancel_reminder(&thread_id, &reminder_id).await?),
        RunNow { thread_id } => json(engine.run_now(&thread_id).await?),
        ResolveScheduleProposal { proposal_id, edit } => {
            json(engine.resolve_schedule_proposal(&proposal_id, edit).await?)
        }
        RecurringSchedules { project } => json(engine.recurring_schedules(&project)?),
        CreateRecurring { project, request } => json(engine.create_recurring(&project, request)?),
        UpdateRecurring {
            project,
            schedule_id,
            request,
        } => json(engine.update_recurring(&project, &schedule_id, request)?),
        SetRecurringEnabled {
            project,
            schedule_id,
            enabled,
        } => json(engine.set_recurring_enabled(&project, &schedule_id, enabled)?),
        DeleteRecurring {
            project,
            schedule_id,
        } => json(engine.delete_recurring(&project, &schedule_id)?),
        RunRecurringNow {
            project,
            schedule_id,
        } => json(engine.run_recurring_now(&project, &schedule_id).await?),
        SkipNextRecurring {
            project,
            schedule_id,
        } => json(engine.skip_next_recurring(&project, &schedule_id)?),
        ResolveMcpServerProposal { proposal_id, add } => {
            json(engine.resolve_mcp_server_proposal(&proposal_id, add)?)
        }
        EditTasks { agent_id, ops } => json(engine.edit_tasks(&agent_id, ops)?),
        SubmitWidget {
            agent_id,
            widget_id,
            values,
        } => json(engine.submit_widget(&agent_id, &widget_id, values)?),
        DismissWidget {
            agent_id,
            widget_id,
        } => json(engine.dismiss_widget(&agent_id, &widget_id)?),
        RunWidgetCommand {
            agent_id,
            widget_id,
            command,
        } => json(
            engine
                .run_widget_command(&agent_id, &widget_id, &command)
                .await?,
        ),
        Changes { agent_id } => json(engine.changes(&agent_id).await?),
        FileVersions { agent_id, path } => json(engine.file_versions(&agent_id, &path).await?),
        TurnChanges { agent_id, turn } => json(engine.turn_changes(&agent_id, turn).await?),
        TurnFileVersions {
            agent_id,
            turn,
            path,
        } => json(engine.turn_file_versions(&agent_id, turn, &path).await?),
        DiscardFileChanges { agent_id, path } => {
            json(engine.discard_file_changes(&agent_id, &path).await?)
        }
        ListFiles { agent_id } => json(engine.list_files(&agent_id).await?),
        ReadFile { agent_id, path } => json(engine.read_file(&agent_id, &path).await?),
        SearchCode {
            agent_id,
            query,
            options,
        } => json(engine.search_code(&agent_id, &query, options).await?),
        ReadAsset { agent_id, path } => json(engine.read_asset(&agent_id, &path).await?),
        ListArtifacts { agent_id } => json(engine.list_artifacts(&agent_id).await?),
        DeleteArtifact { agent_id, path } => json(engine.delete_artifact(&agent_id, &path).await?),
        Commit { agent_id, message } => json(engine.commit(&agent_id, &message).await?),
        Merge { agent_id } => json(engine.merge(&agent_id).await?),
        MergeNow { agent_id } => json(engine.merge_now(&agent_id).await?),
        CancelMerge { agent_id } => json(engine.cancel_merge(&agent_id)?),
        UpdateThread { agent_id } => json(engine.update_thread(&agent_id).await?),
        ListProcesses { thread_id } => json(engine.list_processes(thread_id.as_deref())),
        ProcessOutput { process_id } => json(engine.process_output(&process_id)?),
        StopProcess { process_id } => json(engine.stop_process(&process_id).await?),
        WriteProcessInput { process_id, text } => {
            json(engine.write_process_input(&process_id, &text).await?)
        }
        ResizeProcess {
            process_id,
            cols,
            rows,
        } => json(engine.resize_process(&process_id, cols, rows)?),
        OpenTerminal { thread_id } => json(engine.open_terminal(&thread_id)?),
        ShareTerminal { process_id, shared } => json(engine.share_terminal(&process_id, shared)?),
        ShareLayout {
            agent_id,
            title,
            spec,
        } => json(engine.share_layout(&agent_id, &title, spec)?),
        ListThreads => json(engine.hosted_threads()),
        // The turn waiting for its offline author goes to the end (§9.7).
        MoveQueuedToEnd { agent_id, .. } => json(engine.move_waiting_turn_to_end(&agent_id)?),
        ProjectContext { project } => json(engine.project_context(&project)),
        SetProjectContext { project, text } => json(engine.set_project_context(&project, &text)?),
        ProjectMemory { project } => json(shared_only(engine.project_memory(&project)?)),
        ProjectSkills { project } => json(engine.shared_skills(&project)?),
        SaveMemory {
            project,
            text,
            replaces,
        } => json(shared_only(engine.save_memory(
            &project,
            MemoryScope::Shared,
            &text,
            replaces.as_deref(),
        )?)),
        RemoveMemory { project, text } => json(shared_only(engine.remove_memory(
            &project,
            MemoryScope::Shared,
            &text,
        )?)),
        // Shared projects (docs/multiplayer/plan.md): WP2 routes these to
        // the members directory, the turn commands to `Engine::serve_turn`.
        ListMembers { .. }
        | ListJoinable
        | CreateInvite { .. }
        | ListInvites { .. }
        | RevokeInvite { .. }
        | Admit { .. }
        | Deny { .. }
        | SetRole { .. }
        | RemoveMember { .. }
        | DisconnectMember { .. }
        | RevokeDevice { .. }
        | RotateDeviceKey { .. }
        | SetProjectPolicy { .. }
        | SetBudget { .. }
        | Usage { .. }
        | AuditLog { .. }
        | AddComment { .. }
        | RemoveComment { .. }
        | AcquireLease { .. }
        | RenewLease { .. }
        | ReleaseLease { .. }
        | SaveFile { .. }
        | FetchBranch { .. }
        | Turn(_) => Err(ChamberError::unsupported("Shared projects").into()),
    }
}
