//! What the hub and a runner say to each other (docs/remote-runners.md §5).
//! The in-process transport passes these values as they are; the HTTP one
//! sends them as JSON. A Chamber host speaks it to its members' devices too.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::protocol::{
    AdmitMode, AgentId, AgentOptions, AttachmentUpload, CommentTarget, DeviceId, EngineEvent,
    Envelope, InviteId, LayoutSpec, McpServerAdd, MemberId, MessageMode, Millis,
    PermissionDecision, ProjectEnvelope, ProjectId, ProjectPolicy, QuestionAnswer,
    RecurringRequest, Role, ScheduleEdit, ScheduleRequest, SearchOptions, TaskOp,
};
use crate::turn::TurnCommand;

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
    /// A shared project's item (docs/multiplayer/protocol.md §12.5), in
    /// the same numbering as `Event`.
    Project { n: u64, envelope: ProjectEnvelope },
}

/// What `GET /v1/hello` answers.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    pub protocol: u32,
    pub version: String,
    pub identity: Identity,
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
    /// A sidebar folder in the project, last among `parent_id`'s (the top
    /// level for `None`). Answers the folder.
    CreateFolder {
        project: ProjectId,
        name: String,
        #[serde(default)]
        parent_id: Option<String>,
    },
    RenameFolder {
        project: ProjectId,
        folder_id: String,
        name: String,
    },
    /// Into `parent_id`, at `index` among its new siblings: also how
    /// folders are reordered.
    MoveFolder {
        project: ProjectId,
        folder_id: String,
        #[serde(default)]
        parent_id: Option<String>,
        index: usize,
    },
    /// Its threads and subfolders move up to its parent; no thread is deleted.
    DeleteFolder {
        project: ProjectId,
        folder_id: String,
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
    /// The project's recurring schedules (docs/scheduled-threads.md §9).
    RecurringSchedules {
        project: ProjectId,
    },
    /// Answers the new schedule.
    CreateRecurring {
        project: ProjectId,
        request: RecurringRequest,
    },
    /// Replaces what it does and when. Answers the schedule.
    UpdateRecurring {
        project: ProjectId,
        schedule_id: String,
        request: RecurringRequest,
    },
    SetRecurringEnabled {
        project: ProjectId,
        schedule_id: String,
        enabled: bool,
    },
    /// The threads it started stay.
    DeleteRecurring {
        project: ProjectId,
        schedule_id: String,
    },
    /// Starts a run now, leaving the next one as it was. Answers the thread.
    RunRecurringNow {
        project: ProjectId,
        schedule_id: String,
    },
    SkipNextRecurring {
        project: ProjectId,
        schedule_id: String,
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
    /// Ask the thread's agent to get its branch ready to merge; Muon merges
    /// it into the project's checkout once that turn ends cleanly.
    Merge {
        agent_id: AgentId,
    },
    /// "Merge anyway": merge the thread's branch into the project's
    /// checkout now, without its agent. Refused when it would conflict.
    MergeNow {
        agent_id: AgentId,
    },
    /// Drop the thread's pending merge request.
    CancelMerge {
        agent_id: AgentId,
    },
    /// Ask the thread's agent to bring the project branch's new commits into
    /// its branch, in its own worktree, resolving any conflicts.
    UpdateThread {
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
    /// Share one of the user's terminals with its thread's agents, or stop.
    ShareTerminal {
        process_id: String,
        shared: bool,
    },
    /// The runner's threads, for the desktop to drop mirrored ones that are gone.
    ListThreads,

    // ---- Shared projects (docs/multiplayer/protocol.md §12.6) ----
    ListMembers {
        project: ProjectId,
    },
    /// The projects the host lists for its members to ask to join, that
    /// the caller isn't in: name and description, nothing else.
    ListJoinable,
    CreateInvite {
        project: ProjectId,
        role: Role,
        label: String,
        #[serde(default)]
        expires_in: Option<Millis>,
        #[serde(default)]
        uses: Option<u32>,
        #[serde(default)]
        admit: Option<AdmitMode>,
        /// Adds a device to this existing member instead (§2.7).
        #[serde(default)]
        member: Option<MemberId>,
    },
    ListInvites {
        project: ProjectId,
    },
    RevokeInvite {
        invite: InviteId,
    },
    Admit {
        device: DeviceId,
    },
    Deny {
        device: DeviceId,
    },
    SetRole {
        project: ProjectId,
        member: MemberId,
        role: Role,
    },
    RemoveMember {
        project: ProjectId,
        member: MemberId,
    },
    /// Close a member's sessions now; they stay a member and reconnect when
    /// they choose (close 4005).
    DisconnectMember {
        project: ProjectId,
        member: MemberId,
    },
    RevokeDevice {
        device: DeviceId,
    },
    /// The new Ed25519 key and its signature over the old one, base64url.
    RotateDeviceKey {
        new_key: String,
        sig: String,
    },
    SetProjectPolicy {
        project: ProjectId,
        policy: ProjectPolicy,
    },
    /// US dollars; `member: None` sets the project's limits.
    SetBudget {
        project: ProjectId,
        #[serde(default)]
        member: Option<MemberId>,
        #[serde(default)]
        daily: Option<f64>,
        #[serde(default)]
        monthly: Option<f64>,
    },
    Usage {
        project: ProjectId,
        #[serde(default)]
        member: Option<MemberId>,
    },
    AuditLog {
        project: ProjectId,
        #[serde(default)]
        before: Option<u64>,
        #[serde(default)]
        limit: Option<u32>,
    },
    /// The project's context document, which every agent in it starts
    /// with; `null` until one is built or written.
    ProjectContext {
        project: ProjectId,
    },
    SetProjectContext {
        project: ProjectId,
        text: String,
    },
    /// The entries of `MEMORY.md` in the project's checkout. Private
    /// memory is each person's own and never crosses the wire.
    ProjectMemory {
        project: ProjectId,
    },
    /// The skills the project's turns use: its own and its extensions'.
    /// Personal skills aren't used in a shared project's turns (§9.5).
    ProjectSkills {
        project: ProjectId,
    },
    /// Add an entry to the project's shared memory, or put it in place of
    /// the entry `replaces`.
    SaveMemory {
        project: ProjectId,
        text: String,
        #[serde(default)]
        replaces: Option<String>,
    },
    RemoveMemory {
        project: ProjectId,
        text: String,
    },
    AddComment {
        agent_id: AgentId,
        target: CommentTarget,
        text: String,
    },
    RemoveComment {
        agent_id: AgentId,
        comment_id: String,
    },
    /// Suggest a layout to everyone in the thread's project, recorded in
    /// the thread. Nobody's layout changes until they apply it.
    ShareLayout {
        agent_id: AgentId,
        title: String,
        spec: LayoutSpec,
    },
    AcquireLease {
        agent_id: AgentId,
        path: String,
    },
    RenewLease {
        lease_id: String,
    },
    ReleaseLease {
        lease_id: String,
    },
    /// `content`, or the blob it was sent as.
    SaveFile {
        agent_id: AgentId,
        path: String,
        base: String,
        #[serde(default)]
        content: Option<String>,
        #[serde(default)]
        blob: Option<u32>,
        lease_id: String,
        #[serde(default)]
        if_at: Option<u64>,
    },
    /// A thread's branch, without the commits in `have`.
    FetchBranch {
        agent_id: AgentId,
        have: Vec<String>,
    },
    /// An approver moves a queued turn whose author is offline to the end of
    /// the queue (protocol §9.7).
    MoveQueuedToEnd {
        agent_id: AgentId,
        message_id: String,
    },
    /// The turn commands of a loop owner's Muon, under their own methods
    /// (`claimTurn`, `step`, `toolCall`, …). Last, so every method above is
    /// tried first.
    #[serde(untagged)]
    Turn(TurnCommand),
}

/// What a command is about, which decides the runner it goes to.
#[derive(Debug, PartialEq, Eq)]
pub enum Subject<'a> {
    /// A new thread or schedule in a project, on the target the caller picks.
    NewThread,
    /// A shared project as a whole: its members, invites and policy.
    Project(&'a str),
    /// An agent (or the thread it belongs to).
    Agent(&'a str),
    /// A permission request, question, schedule proposal or process, which
    /// the runner that announced it owns. Also a shared host's invites,
    /// waiting devices, file leases and turn leases.
    Pending(&'a str),
    /// Every runner: the answers are combined.
    Everyone,
}

/// What a command may do, for role checks: the actions of
/// docs/multiplayer/protocol.md §4.2, each allowed from one role up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    View,
    Comment,
    Send,
    Approve,
    Admin,
    /// A terminal, or typing into a process: owner only.
    Shell,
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
            | Merge { agent_id }
            | MergeNow { agent_id }
            | CancelMerge { agent_id }
            | UpdateThread { agent_id } => Subject::Agent(agent_id),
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
            | ResizeProcess { process_id, .. }
            | ShareTerminal { process_id, .. } => Subject::Pending(process_id),
            ListProcesses { thread_id: None } | ListThreads | ListJoinable => Subject::Everyone,
            ListMembers { project }
            | CreateInvite { project, .. }
            | ListInvites { project }
            | SetRole { project, .. }
            | RemoveMember { project, .. }
            | DisconnectMember { project, .. }
            | SetProjectPolicy { project, .. }
            | SetBudget { project, .. }
            | Usage { project, .. }
            | AuditLog { project, .. }
            | ProjectContext { project }
            | SetProjectContext { project, .. }
            | ProjectMemory { project }
            | ProjectSkills { project }
            | SaveMemory { project, .. }
            | RemoveMemory { project, .. }
            | CreateFolder { project, .. }
            | RenameFolder { project, .. }
            | MoveFolder { project, .. }
            | DeleteFolder { project, .. }
            | RecurringSchedules { project }
            | CreateRecurring { project, .. }
            | UpdateRecurring { project, .. }
            | SetRecurringEnabled { project, .. }
            | DeleteRecurring { project, .. }
            | RunRecurringNow { project, .. }
            | SkipNextRecurring { project, .. } => Subject::Project(project),
            AddComment { agent_id, .. }
            | RemoveComment { agent_id, .. }
            | ShareLayout { agent_id, .. }
            | AcquireLease { agent_id, .. }
            | SaveFile { agent_id, .. }
            | FetchBranch { agent_id, .. }
            | MoveQueuedToEnd { agent_id, .. } => Subject::Agent(agent_id),
            RevokeInvite { invite } => Subject::Pending(invite),
            Admit { device } | Deny { device } | RevokeDevice { device } => {
                Subject::Pending(device)
            }
            RenewLease { lease_id } | ReleaseLease { lease_id } => Subject::Pending(lease_id),
            // A device's key is the same on every host it's on.
            RotateDeviceKey { .. } => Subject::Everyone,
            Turn(turn) => match turn {
                TurnCommand::ClaimTurn { agent_id, .. }
                | TurnCommand::TakeOverTurn { agent_id, .. }
                | TurnCommand::ResumeTurn { agent_id } => Subject::Agent(agent_id),
                TurnCommand::TurnContext { lease, .. }
                | TurnCommand::Step { lease, .. }
                | TurnCommand::ToolCall { lease, .. }
                | TurnCommand::RefuseCall { lease, .. }
                | TurnCommand::GoesOn { lease, .. }
                | TurnCommand::PauseTurn { lease, .. }
                | TurnCommand::EndTurn { lease, .. }
                | TurnCommand::Stream { lease, .. } => Subject::Pending(lease),
            },
        }
    }

    /// The action of docs/multiplayer/protocol.md §4.2's table. Its
    /// ownership and question rules (\*, ‡) are the caller's.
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
            | ListThreads
            | ListMembers { .. }
            | ProjectContext { .. }
            | ProjectMemory { .. }
            | ProjectSkills { .. }
            | RecurringSchedules { .. }
            // Any member of the host; it lists no project's contents.
            | ListJoinable
            | FetchBranch { .. }
            // Your own; everyone's needs `Admin` (the caller checks `member`).
            | Usage { .. }
            // Any member may rotate their own device's key.
            | RotateDeviceKey { .. } => Action::View,
            // A note for people, like a comment: no agent sees it.
            AddComment { .. } | RemoveComment { .. } | ShareLayout { .. } => Action::Comment,
            ResolvePermission { .. }
            | ResolveScheduleProposal { .. }
            | RunWidgetCommand { .. }
            | DiscardFileChanges { .. }
            | Commit { .. }
            | Merge { .. }
            | MergeNow { .. }
            | CancelMerge { .. }
            | UpdateThread { .. }
            | DeleteArtifact { .. }
            | MoveQueuedToEnd { .. } => Action::Approve,
            Delete { .. }
            | ResolveMcpServerProposal { .. }
            | CreateInvite { .. }
            | ListInvites { .. }
            | RevokeInvite { .. }
            | Admit { .. }
            | Deny { .. }
            | SetRole { .. }
            | RemoveMember { .. }
            | DisconnectMember { .. }
            // Your own device: any role (the caller checks).
            | RevokeDevice { .. }
            | SetProjectPolicy { .. }
            | SetBudget { .. }
            | AuditLog { .. }
            // What every agent in the project reads, the owner's included.
            | SetProjectContext { .. }
            | SaveMemory { .. }
            | RemoveMemory { .. } => Action::Admin,
            // A shell is as much as the host's own account can do.
            OpenTerminal { .. }
            | WriteProcessInput { .. }
            | ResizeProcess { .. }
            | ShareTerminal { .. } => Action::Shell,
            _ => Action::Send,
        }
    }
}

/// Who a token connection is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub id: String,
    pub name: String,
    pub role: Role,
    /// On a shared host: the hash of this member's picture there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
}

impl Identity {
    /// The user of the desktop the runner runs inside.
    pub fn local_user() -> Self {
        Self {
            id: "local".into(),
            name: "This computer".into(),
            role: Role::Owner,
            avatar: None,
        }
    }

    /// The id that events this identity causes carry as `by`; none for the local user.
    pub fn actor(&self) -> Option<String> {
        (self.id != "local").then(|| self.id.clone())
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

    #[test]
    fn turn_commands_go_by_their_own_methods() {
        let json = serde_json::json!({ "method": "claimTurn", "agentId": "t_1", "turn": 3 });
        let command: Command = serde_json::from_value(json.clone()).unwrap();
        assert!(matches!(
            command,
            Command::Turn(TurnCommand::ClaimTurn { turn: 3, .. })
        ));
        assert_eq!(serde_json::to_value(&command).unwrap(), json);
        // The thread command keeps its own variant.
        let resume: Command =
            serde_json::from_value(serde_json::json!({ "method": "resumeTurn", "agentId": "t_1" }))
                .unwrap();
        assert!(matches!(resume, Command::ResumeTurn { .. }));
    }

    #[test]
    fn folder_commands_are_about_their_project_and_need_send() {
        let json = serde_json::json!({
            "method": "moveFolder", "project": "p_shop", "folderId": "f_1", "index": 2
        });
        let command: Command = serde_json::from_value(json).unwrap();
        assert!(matches!(
            command,
            Command::MoveFolder {
                parent_id: None,
                index: 2,
                ..
            }
        ));
        assert_eq!(command.subject(), Subject::Project("p_shop"));
        assert_eq!(command.action(), Action::Send);
    }
}
