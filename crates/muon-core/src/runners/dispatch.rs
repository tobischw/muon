//! Running a [`Command`] on a runner's engine. Both transports end here:
//! the in-process one directly, the HTTP one through the runner host.

use anyhow::Result;
use serde::Serialize;
use serde_json::Value;

use super::auth::{Identity, authorize};
use super::wire::{Command, Subject};
use crate::chamber::ChamberError;
use crate::engine::{Engine, NewMessage, NewThread, as_actor};

/// Check that `identity` may run `command`, then run it as them.
pub async fn dispatch(engine: &Engine, identity: &Identity, command: Command) -> Result<Value> {
    check(engine, identity, &command)?;
    as_actor(identity.actor(), run(engine, command)).await
}

/// Whether `identity` may run `command`, in the project it's about.
pub fn check(engine: &Engine, identity: &Identity, command: &Command) -> Result<()> {
    let project = match command.subject() {
        Subject::Project(id) => Some(id.to_owned()),
        Subject::Agent(id) => engine.project_of(id),
        Subject::Pending(id) => engine.project_of_pending(id),
        Subject::NewThread => match command {
            Command::CreateThread { project_id, .. }
            | Command::ScheduleThread { project_id, .. } => Some(project_id.clone()),
            _ => None,
        },
        Subject::Everyone => None,
    };
    authorize(identity, project.as_deref(), command.action())
}

fn json(value: impl Serialize) -> Result<Value> {
    Ok(serde_json::to_value(value)?)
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
        ListThreads => json(engine.hosted_threads()),
        // Shared projects (docs/multiplayer/plan.md): WP2 routes these to
        // the members directory, the turn commands to `Engine::serve_turn`.
        ListMembers { .. }
        | CreateInvite { .. }
        | ListInvites { .. }
        | RevokeInvite { .. }
        | Admit { .. }
        | Deny { .. }
        | SetRole { .. }
        | RemoveMember { .. }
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
        | MoveQueuedToEnd { .. }
        | Turn(_) => Err(ChamberError::unsupported("Shared projects").into()),
    }
}
