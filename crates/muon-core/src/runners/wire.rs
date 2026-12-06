//! What the hub and a runner say to each other (docs/remote-runners.md §5).
//! The in-process transport passes these values as they are; the HTTP one
//! sends them as JSON.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::protocol::{
    AgentId, AgentOptions, AttachmentUpload, EngineEvent, Envelope, McpServerAdd, MessageMode,
    PermissionDecision, ProjectId, QuestionAnswer, ScheduleEdit, ScheduleRequest, SearchOptions,
    TaskOp,
};

/// The version of this protocol; a runner refuses clients of another.
pub const PROTOCOL: u32 = 1;

/// One item of a runner's stream.
// Envelopes are nearly every frame; boxing them would allocate per event.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Frame {
    /// `n` is the envelope's position in the runner's stream: 1, 2, 3, …,
    /// never reused. The client's cursor is the last `n` it applied.
    Event { n: u64, envelope: Envelope },
    /// Engine-wide news; live only, never replayed.
    Engine { event: EngineEvent },
}

/// What `GET /v1/hello` answers.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    pub protocol: u32,
    pub version: String,
    pub identity: super::auth::Identity,
    /// The last `n` in the runner's stream, so a client whose cursor is
    /// beyond it (the runner's data was reset) starts over.
    pub stream_end: u64,
}

/// Every command a runner takes. Thread commands carry the same arguments
/// as the Tauri commands of the same name.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "method",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Command {
    CreateThread {
        project_id: ProjectId,
        prompt: String,
        options: AgentOptions,
        #[serde(default)]
        attachments: Vec<AttachmentUpload>,
        #[serde(default)]
        share_with: Vec<String>,
        #[serde(default)]
        focus_file: Option<String>,
        /// The commit to start from, sent beforehand as a bundle; `None`
        /// for the project's HEAD (a runner that shares the desktop's disk).
        #[serde(default)]
        base: Option<String>,
    },
    SendMessage {
        agent_id: AgentId,
        text: String,
        mode: MessageMode,
        #[serde(default)]
        attachments: Vec<AttachmentUpload>,
        #[serde(default)]
        share_with: Vec<String>,
        #[serde(default)]
        focus_file: Option<String>,
    },
    CancelQueuedMessage {
        agent_id: AgentId,
        message_id: String,
    },
    /// "Interrupt now": stop the current turn and run this waiting message next.
    InterruptWith {
        agent_id: AgentId,
        message_id: String,
    },
    RetryTurn {
        agent_id: AgentId,
    },
    ResumeTurn {
        agent_id: AgentId,
    },
    Configure {
        agent_id: AgentId,
        options: AgentOptions,
    },
    Cancel {
        agent_id: AgentId,
    },
    Archive {
        agent_id: AgentId,
        archived: bool,
    },
    Delete {
        agent_id: AgentId,
    },
    Pin {
        agent_id: AgentId,
        pinned: bool,
    },
    Rename {
        agent_id: AgentId,
        title: String,
    },
    MoveToFolder {
        agent_id: AgentId,
        folder_id: Option<String>,
    },
    Fork {
        agent_id: AgentId,
        turn: u32,
    },
    ResolvePermission {
        request_id: String,
        decision: PermissionDecision,
    },
    AnswerQuestion {
        request_id: String,
        answers: Option<Vec<QuestionAnswer>>,
    },
    ScheduleThread {
        project_id: ProjectId,
        request: ScheduleRequest,
        /// As for `CreateThread`.
        #[serde(default)]
        base: Option<String>,
    },
    UpdateSchedule {
        thread_id: AgentId,
        edit: ScheduleEdit,
    },
    CancelSchedule {
        thread_id: AgentId,
    },
    CancelReminder {
        thread_id: AgentId,
        reminder_id: String,
    },
    RunNow {
        thread_id: AgentId,
    },
    ResolveScheduleProposal {
        proposal_id: String,
        edit: Option<ScheduleEdit>,
    },
    /// `add: None` cancels an agent's `add_mcp_server`.
    ResolveMcpServerProposal {
        proposal_id: String,
        add: Option<McpServerAdd>,
    },
    EditTasks {
        agent_id: AgentId,
        ops: Vec<TaskOp>,
    },
    SubmitWidget {
        agent_id: AgentId,
        widget_id: String,
        values: Map<String, Value>,
    },
    DismissWidget {
        agent_id: AgentId,
        widget_id: String,
    },
    RunWidgetCommand {
        agent_id: AgentId,
        widget_id: String,
        command: String,
    },
    Changes {
        agent_id: AgentId,
    },
    FileVersions {
        agent_id: AgentId,
        path: String,
    },
    TurnChanges {
        agent_id: AgentId,
        turn: u32,
    },
    TurnFileVersions {
        agent_id: AgentId,
        turn: u32,
        path: String,
    },
    DiscardFileChanges {
        agent_id: AgentId,
        path: String,
    },
    ListFiles {
        agent_id: AgentId,
    },
    ReadFile {
        agent_id: AgentId,
        path: String,
    },
    SearchCode {
        agent_id: AgentId,
        query: String,
        options: SearchOptions,
    },
    ReadAsset {
        agent_id: AgentId,
        path: String,
    },
    ListArtifacts {
        agent_id: AgentId,
    },
    DeleteArtifact {
        agent_id: AgentId,
        path: String,
    },
    Commit {
        agent_id: AgentId,
        message: String,
    },
    Merge {
        agent_id: AgentId,
    },
    ListProcesses {
        thread_id: Option<AgentId>,
    },
    ProcessOutput {
        process_id: String,
    },
    StopProcess {
        process_id: String,
    },
    WriteProcessInput {
        process_id: String,
        text: String,
    },
    ResizeProcess {
        process_id: String,
        cols: u16,
        rows: u16,
    },
    OpenTerminal {
        thread_id: AgentId,
    },
    /// The runner's threads, for the desktop to drop mirrored ones that are gone.
    ListThreads,
}

/// What a command is about, which decides the runner it goes to.
#[derive(Debug, PartialEq, Eq)]
pub enum Subject<'a> {
    /// A new thread or schedule in a project, on the target the caller picks.
    NewThread,
    /// An agent (or the thread it belongs to).
    Agent(&'a str),
    /// A permission request, question, schedule proposal or process, which
    /// the runner that announced it owns.
    Pending(&'a str),
    /// Every runner: the answers are combined.
    Everyone,
}

/// What a command may do, for role checks (docs/remote-runners.md §10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    View,
    Send,
    Approve,
    Admin,
}

impl Command {
    pub fn subject(&self) -> Subject<'_> {
        use Command::*;
        match self {
            CreateThread { .. } | ScheduleThread { .. } => Subject::NewThread,
            SendMessage { agent_id, .. }
            | CancelQueuedMessage { agent_id, .. }
            | InterruptWith { agent_id, .. }
            | RetryTurn { agent_id }
            | ResumeTurn { agent_id }
            | Configure { agent_id, .. }
            | Cancel { agent_id }
            | Archive { agent_id, .. }
            | Delete { agent_id }
            | Pin { agent_id, .. }
            | Rename { agent_id, .. }
            | MoveToFolder { agent_id, .. }
            | Fork { agent_id, .. }
            | EditTasks { agent_id, .. }
            | SubmitWidget { agent_id, .. }
            | DismissWidget { agent_id, .. }
            | RunWidgetCommand { agent_id, .. }
            | Changes { agent_id }
            | FileVersions { agent_id, .. }
            | TurnChanges { agent_id, .. }
            | TurnFileVersions { agent_id, .. }
            | DiscardFileChanges { agent_id, .. }
            | ListFiles { agent_id }
            | ReadFile { agent_id, .. }
            | SearchCode { agent_id, .. }
            | ReadAsset { agent_id, .. }
            | ListArtifacts { agent_id }
            | DeleteArtifact { agent_id, .. }
            | Commit { agent_id, .. }
            | Merge { agent_id } => Subject::Agent(agent_id),
            UpdateSchedule { thread_id, .. }
            | CancelSchedule { thread_id }
            | CancelReminder { thread_id, .. }
            | RunNow { thread_id }
            | OpenTerminal { thread_id } => Subject::Agent(thread_id),
            ListProcesses {
                thread_id: Some(thread_id),
            } => Subject::Agent(thread_id),
            ResolvePermission { request_id, .. } | AnswerQuestion { request_id, .. } => {
                Subject::Pending(request_id)
            }
            ResolveScheduleProposal { proposal_id, .. }
            | ResolveMcpServerProposal { proposal_id, .. } => Subject::Pending(proposal_id),
            ProcessOutput { process_id }
            | StopProcess { process_id }
            | WriteProcessInput { process_id, .. }
            | ResizeProcess { process_id, .. } => Subject::Pending(process_id),
            ListProcesses { thread_id: None } | ListThreads => Subject::Everyone,
        }
    }

    pub fn action(&self) -> Action {
        use Command::*;
        match self {
            Changes { .. }
            | FileVersions { .. }
            | TurnChanges { .. }
            | TurnFileVersions { .. }
            | ListFiles { .. }
            | ReadFile { .. }
            | SearchCode { .. }
            | ReadAsset { .. }
            | ListArtifacts { .. }
            | ListProcesses { .. }
            | ProcessOutput { .. }
            | ListThreads => Action::View,
            ResolvePermission { .. }
            | AnswerQuestion { .. }
            | ResolveScheduleProposal { .. }
            | ResolveMcpServerProposal { .. } => Action::Approve,
            // A shell is as much as the runner's own account can do.
            Delete { .. }
            | DiscardFileChanges { .. }
            | DeleteArtifact { .. }
            | Commit { .. }
            | Merge { .. }
            | OpenTerminal { .. } => Action::Admin,
            _ => Action::Send,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_tagged_and_camel_cased() {
        let command = Command::Cancel {
            agent_id: "t_1".into(),
        };
        let json = serde_json::to_value(&command).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "method": "cancel", "agentId": "t_1" })
        );
        let back: Command = serde_json::from_value(json).unwrap();
        assert_eq!(back.subject(), Subject::Agent("t_1"));
    }
}
