//! The wire protocol between the engine and any UI.
//!
//! Everything an agent does is published as an [`Envelope`] carrying one
//! [`AgentEvent`]. The UI never asks "what is agent X doing?" — it folds the
//! event stream into its own state. The same events are appended to disk, so
//! replaying a thread's log reproduces exactly what the user saw live.
//!
//! The UI's TypeScript types are generated from these (ts-rs, `#[derive(TS)]`)
//! into `src/lib/protocol.generated.ts`: run `pnpm gen:protocol` after a change.
//! Annotate a field with `#[ts(optional)]` when serde skips it while `None`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub type AgentId = String;

/// Paths starting with this prefix are session artifacts: files kept with the
/// thread (outside the worktree), never committed.
pub const ARTIFACT_PREFIX: &str = "artifact:";
pub type ProjectId = String;

/// A person in a shared project, as the host names them: `m_` and 16
/// base32 characters (docs/multiplayer/protocol.md §2.1).
pub type MemberId = String;

/// One of a person's devices: `d_` and the first 26 base32 characters of
/// the SHA-256 of its Ed25519 public key.
pub type DeviceId = String;

/// Milliseconds since the Unix epoch.
pub type Millis = u64;

pub fn now_ms() -> Millis {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as Millis)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Envelope {
    /// Monotonic across the whole engine; lets the UI order and de-duplicate.
    pub seq: u64,
    pub agent_id: AgentId,
    pub at: Millis,
    /// Who caused it, when that was a person on a runner rather than the
    /// local user (docs/remote-runners.md §12): their client id. Absent for
    /// the local user and for what agents do on their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub by: Option<String>,
    /// Whose Muon called the model for this event, in a shared project's
    /// `members` mode (docs/multiplayer/protocol.md §9.6). Absent for steps
    /// the host's own loop ran.
    #[serde(rename = "loop", default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub loop_owner: Option<MemberId>,
    pub event: AgentEvent,
}

/// The history the UI starts from, and the last `seq` the engine handed out when it was taken.
/// `last_seq` can exceed every event's own `seq`: merged streaming deltas keep their first `seq`.
/// Live events at or below it are already in `events`, so the UI drops them.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub events: Vec<Envelope>,
    pub last_seq: u64,
    /// Shared hosts' project items (membership, roles, policy), oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub project_events: Vec<ProjectEnvelope>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AgentEvent {
    /// A new agent exists. Always the first event for an agent.
    Spawned {
        agent: AgentInfo,
    },
    /// Lifecycle change, with a one-line description of what it is doing now.
    Status {
        status: AgentStatus,
        activity: Option<String>,
    },
    /// Agent settings changed (model, effort, permission mode).
    Configured {
        options: AgentOptions,
    },
    UserMessage {
        turn: u32,
        text: String,
        /// Files sent with the message. Absent from older logs.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<Attachment>,
        /// Members the message mentions, in a shared project.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        mentions: Vec<MemberId>,
        /// Skills the message starts with `/name`, whose instructions the
        /// agent got with it (docs/skills.md).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        skills: Vec<String>,
    },
    /// Streamed reasoning summary. Deltas; concatenate per turn.
    ThinkingDelta {
        text: String,
    },
    /// Streamed assistant text. Deltas; concatenate until the next non-text event.
    TextDelta {
        text: String,
    },
    ToolStarted {
        call: ToolCall,
    },
    ToolFinished {
        result: ToolResult,
    },
    /// The text just streamed cites these sources (from a provider's web search).
    Cited {
        sources: Vec<WebSource>,
    },
    PermissionRequested {
        request: PermissionRequest,
    },
    PermissionResolved {
        request_id: String,
        decision: PermissionDecision,
    },
    /// Cumulative token usage for this agent.
    Usage {
        usage: Usage,
    },
    /// The worktree state at the end of a turn, saved as a git commit.
    Checkpoint {
        turn: u32,
        sha: String,
    },
    /// A recoverable problem, e.g. a retried API call.
    Notice {
        message: String,
    },
    /// The agent's turn was cut off when Muon closed. Recorded once, at the
    /// next launch; on a thread, the UI offers to resume from it.
    TurnInterrupted {
        message: String,
    },
    /// A model call failed and is tried again at `retry_at`. Shown as one
    /// notice that each further retry of the step updates. `offline`: it's
    /// waiting for the network to come back, not for the server.
    Retrying {
        message: String,
        retry_at: Millis,
        offline: bool,
    },
    /// The model's reply broke off part way and is requested again: the
    /// step's streamed output in `discarded` (its last parts, oldest first)
    /// is void. It never reached the history.
    StepRestarted {
        reason: String,
        discarded: Vec<StreamedPart>,
    },
    /// A notice that the project has MCP servers or hook files waiting for
    /// the user's approval. The UI links it to where they're approved.
    ApprovalsPending {
        message: String,
    },
    /// The thread and everything under it were deleted. Never persisted.
    Deleted,
    /// A note the agent reads at its next step, e.g. that the user talked to
    /// one of its subagents. Recorded so a restart doesn't lose it; not shown.
    NoteLeft {
        note: String,
    },
    /// The agent read every note left for it into its conversation.
    NotesRead,
    /// An agent showed a widget, or updated one (same id, higher version).
    WidgetShown {
        widget: Widget,
    },
    /// The user submitted a widget's inputs.
    WidgetSubmitted {
        widget_id: String,
        values: serde_json::Map<String, serde_json::Value>,
    },
    /// A widget button's `run` command finished.
    WidgetCommandRan {
        widget_id: String,
        command: String,
        ok: bool,
        summary: String,
    },
    /// A widget is gone: the user dismissed it from the pinned bar, or its
    /// agent removed it. It shows nowhere any more.
    WidgetDismissed {
        widget_id: String,
    },
    /// The user sent a message while the agent was working. `steer`: delivered at
    /// its next step; `queue`: delivered as a new turn once the current one ends.
    MessageQueued {
        message_id: String,
        text: String,
        mode: MessageMode,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<Attachment>,
        /// Members the message mentions, in a shared project.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        mentions: Vec<MemberId>,
    },
    /// A queued message reached the agent (a `userMessage` follows).
    MessageDelivered {
        message_id: String,
    },
    /// The user withdrew a queued message before it was delivered.
    MessageCancelled {
        message_id: String,
    },
    /// The agent asked the user multiple-choice questions and waits for answers.
    QuestionAsked {
        request: QuestionRequest,
    },
    /// The user answered (`answers`), or skipped the questions (`None`).
    QuestionAnswered {
        request_id: String,
        answers: Option<Vec<QuestionAnswer>>,
    },
    /// The user deleted one of the thread's artifacts. Cards and tabs showing it close or
    /// say so; a later write to the same path brings it back.
    ArtifactDeleted {
        path: String,
    },
    /// A conversation about one file started (or continued) in this thread. The UI shows
    /// that file's changes from where the thread started.
    FileFocused {
        path: String,
    },
    /// The user discarded a file's changes, restoring it to where the thread started.
    FileDiscarded {
        path: String,
    },
    /// A thread was pinned or unpinned. Pinned threads stay on top and are never auto-archived.
    Pinned {
        pinned: bool,
    },
    /// A thread got a new title: named by a model (`automatic`), or renamed
    /// by the user, which stops automatic titles for it.
    Retitled {
        title: String,
        automatic: bool,
    },
    /// A thread moved to Done (archived) or back. `automatic` when it was
    /// archived for inactivity.
    Archived {
        archived: bool,
        automatic: bool,
    },
    /// A thread moved into one of its project's folders, or out to the top
    /// level (`None`). Only changes where the sidebar shows it.
    MovedToFolder {
        folder_id: Option<String>,
    },
    /// Earlier context was summarized to stay within the window: server-side
    /// for Claude, by Muon for other models (`engine/compaction`).
    Compacted {
        summary: Option<String>,
        /// Why now. Absent from older events.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        reason: Option<CompactionReason>,
        /// Old tool outputs cleared from what the model sees (Muon's own
        /// clearing, for models without server-side context editing).
        #[serde(default, skip_serializing_if = "is_zero")]
        cleared_outputs: u32,
        /// About how many prompt tokens it saved, when known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        saved_tokens: Option<u64>,
    },
    /// How full the agent's context is: after each model reply, and after a
    /// compaction. The latest one is current.
    ContextUsed {
        context: ContextUsage,
    },
    /// One model call finished: how long it took, what it used, and whether
    /// it failed. Emitted after every reply, a success or an error.
    ModelCall {
        /// `provider:model`, the request's.
        model: String,
        /// What one call of it took, in milliseconds.
        duration_ms: u64,
        /// This call's tokens. Empty when the call failed.
        usage: Usage,
        /// Why the call failed, when it did. Retries are not included here;
        /// the engine counts those separately.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        error: Option<String>,
    },
    /// The agent's task list after an edit by it or the user: the whole list, in order.
    TasksChanged {
        tasks: Vec<Task>,
        by: TaskEditor,
    },
    /// The agent folded a run of its earlier tool calls, `from_call_id`
    /// through `to_call_id`, into one line labeled `summary`. Display only.
    StepsCollapsed {
        from_call_id: String,
        to_call_id: String,
        summary: String,
    },
    /// What the user might do after the thread's turn `turn`: up to two
    /// short follow-up requests a cheap model suggested, in the user's voice,
    /// and the project's test command when it has an obvious one. Display
    /// only: the model never sees them.
    NextStepsSuggested {
        turn: u32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        prompts: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        test_command: Option<String>,
    },
    /// A hook ran for this agent. The transcript shows a line when it
    /// blocked, denied, allowed, rewrote or added context.
    HookRan {
        /// `None` for a project hook (`.muon/hooks.json`, `.claude/settings.json`).
        extension_id: Option<String>,
        event: HookEvent,
        /// It ran and its output parsed. A failed hook never blocks.
        ok: bool,
        decision: Option<HookDecision>,
        reason: Option<String>,
        /// It changed the tool input or the prompt.
        rewrote: bool,
        added_context: bool,
        ms: u64,
    },
    /// A command the agent ran started, found a listening port, or ended.
    /// The whole record each time; its output streams as `ProcessOutput`.
    ProcessUpdated {
        process: ProcessInfo,
    },
    /// The user shared one of their terminals with the thread's agents, or
    /// stopped sharing it. The transcript shows a quiet line.
    TerminalShared {
        process_id: ProcessId,
        shared: bool,
    },
    /// Someone joined the thread: so far, an external agent the user agreed
    /// to share the conversation with (docs/external-agents.md).
    ParticipantJoined {
        participant: Participant,
    },
    /// The user stopped sharing the thread with a participant.
    ParticipantLeft {
        participant_id: String,
    },
    /// A user message that went only to external participants, not to the
    /// thread's agent.
    MentionSent {
        message_id: String,
        text: String,
        to: Vec<String>,
        /// Files the user attached; each agent gets them per its file access.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<Attachment>,
    },
    /// An external participant began replying. Its text streams as
    /// [`EngineEvent::ExternalDelta`]; `ExternalMessage` ends it.
    ExternalReplyStarted {
        message_id: String,
        participant_id: String,
        /// `agent` when the thread's agent (or a subagent) asked with
        /// `ask_external_agent`, not the user (docs/external-agents.md §9).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        initiated_by: Option<Initiator>,
        /// With `initiated_by`: who asked, and what.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        question: Option<AgentQuestion>,
    },
    /// An external participant's reply, whole. Carries the agent's own ids so
    /// the next mention continues the same conversation.
    ExternalMessage {
        message_id: String,
        participant_id: String,
        text: String,
        status: ExternalReplyStatus,
        error: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        context_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        task_id: Option<String>,
        /// Files it sent, saved as thread artifacts.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<ReceivedFile>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        initiated_by: Option<Initiator>,
    },
    /// Muon asks before sending files to an external agent: files the user
    /// named in a message, or that the agent asked for (docs/external-agents.md §8).
    ExternalFilesRequested {
        message_id: String,
        request: FileShareRequest,
    },
    ExternalFilesResolved {
        message_id: String,
        request_id: String,
        decision: FileShareDecision,
        /// The glob "Always allow" saved for the agent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        rule: Option<String>,
    },
    /// Files went to an external agent with a message (paths, never contents),
    /// and those that were held back.
    ExternalFilesSent {
        message_id: String,
        participant_id: String,
        files: Vec<SharedFile>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        skipped: Vec<SkippedFile>,
    },
    /// This thread is scheduled: it waits for its trigger before running its
    /// prompt, and makes no model calls until then (docs/scheduled-threads.md).
    Scheduled {
        schedule: Schedule,
    },
    /// The schedule was edited, unblocked, or lost a deleted dependency. The whole schedule.
    ScheduleChanged {
        schedule: Schedule,
    },
    /// A dependency failed or was stopped, or its time passed long ago:
    /// it waits for the user to run it anyway or cancel it.
    ScheduleBlocked {
        reason: String,
    },
    /// The trigger was met (or the user ran it now) and the thread started,
    /// e.g. "UI refactor finished".
    ScheduleFired {
        reason: String,
    },
    /// The agent proposed a scheduled thread; the user confirms, edits or cancels it.
    ScheduleProposed {
        proposal: ScheduleProposal,
    },
    /// The user answered a proposal: the thread it created, or `None` if
    /// cancelled; for a recurring proposal, the schedule in `recurring_id`.
    ScheduleProposalResolved {
        proposal_id: String,
        thread_id: Option<AgentId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        recurring_id: Option<String>,
    },
    /// The thread's agent set a reminder (`schedule_reminder`), or it changed:
    /// blocked, unblocked, or a deleted thread dropped from it. The whole reminder.
    ReminderSet {
        reminder: Reminder,
    },
    /// A reminder's trigger was met: the user is notified with its message,
    /// and nothing runs. `reason` says why, e.g. "UI refactor finished".
    ReminderFired {
        reminder_id: String,
        message: String,
        reason: String,
    },
    /// The user cancelled a reminder before it fired.
    ReminderCancelled {
        reminder_id: String,
    },
    /// The agent reported a problem with its task or its environment
    /// (`report_problem`, offered in unattended runs): a missing file, a
    /// credential that doesn't work, a tool that failed silently.
    ProblemReported {
        report: ProblemReport,
    },
    /// The agent proposed adding an MCP server (`add_mcp_server`); the user
    /// adds it, edits it first, or cancels.
    McpServerProposed {
        proposal: McpServerProposal,
    },
    /// The user answered: the name the server was added under, or `None` if cancelled.
    McpServerProposalResolved {
        proposal_id: String,
        added_as: Option<String>,
    },
    /// The agent suggested a dock layout (`suggest_layout`). Nothing is
    /// applied: the UI offers it, and the user applies it or not.
    LayoutSuggested {
        suggestion: LayoutSuggestion,
    },
    /// A person suggested a layout to everyone in a shared project
    /// (`shareLayout`); the envelope's `by` says who, absent for the host's
    /// own user. Layouts are per person: each Muon offers it, nothing more.
    LayoutShared {
        suggestion: LayoutSuggestion,
    },
    /// A project memory entry was saved, updated or removed by this agent
    /// (`remember`, `forget`). `text` is the entry now (`None` when removed),
    /// `previous` what it replaced (`None` when new), so Undo can restore it.
    MemoryChanged {
        scope: MemoryScope,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        previous: Option<String>,
    },
    // ---- Shared projects (docs/multiplayer/protocol.md §12.5) ----
    /// A person commented on a transcript item, a diff line or a file line.
    /// Comments are for people: the agent never sees them.
    Commented {
        comment: Comment,
    },
    CommentRemoved {
        comment_id: String,
    },
    /// A person saved a file in the thread's worktree (§6.2). No content.
    FileEdited {
        path: String,
        sha: String,
    },
    /// The turn stopped at a step because `member`'s budget on the host's
    /// keys is used up (`host` mode, §9.11). It goes on once it's raised.
    WaitingForBudget {
        member: MemberId,
    },
    /// The turn is paused: its loop owner's Muon went away, ran out of
    /// budget, or they left the project (§9.7).
    TurnPaused {
        turn: u32,
        reason: PauseReason,
        #[serde(rename = "loop")]
        loop_owner: MemberId,
    },
    /// The loop owner resumed their paused turn.
    TurnResumed {
        turn: u32,
        #[serde(rename = "loop")]
        loop_owner: MemberId,
    },
    /// `to` continues `from`'s paused turn on their own account.
    TurnTakenOver {
        turn: u32,
        from: MemberId,
        to: MemberId,
    },
    /// A queued or scheduled turn waits for its author or payer to come
    /// online (§9.7, §9.9).
    TurnWaiting {
        turn: u32,
        #[serde(rename = "for")]
        waiting_for: MemberId,
    },
    /// This scheduled thread's run, due at `due`, was missed: its payer
    /// stayed offline for longer than 12 hours (§9.9).
    ScheduleRunMissed {
        due: Millis,
    },
    /// Terminal for subagents. Threads emit this only when cancelled or failed;
    /// a thread that finished its turn goes `Idle` and can continue.
    Finished {
        outcome: Outcome,
    },
    /// The thread's branch compared with the project's branch: after a turn,
    /// a commit or a merge, and when the project's branch moves. Sent only
    /// when it changed; the latest one is current. `None` when there's
    /// nothing to compare with (the project's checkout is on a detached HEAD).
    MergeChecked {
        state: Option<MergeState>,
    },
    /// Only in older logs: Muon asked the thread's agent to resolve conflicts
    /// on its own. Conflicts are now part of a merge request
    /// (`MergeRequested`). `message` is the line the thread shows.
    ConflictsSentToAgent {
        target_head: String,
        message: String,
    },
    /// The user clicked Merge: the thread's agent was asked to merge its
    /// branch into `target` in the project's checkout. Pending until
    /// `MergeRequestEnded`, when Muon checks whether it did. `by`: who
    /// clicked, in a shared project; the merge's git commands run without
    /// asking only while they may still merge there.
    MergeRequested {
        target: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        by: Option<MemberId>,
    },
    /// The pending merge request is over: merged, left unmerged, or dropped.
    MergeRequestEnded {
        end: MergeRequestEnd,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    pub id: AgentId,
    pub parent_id: Option<AgentId>,
    /// The thread this agent belongs to (its own id for threads).
    pub root_id: AgentId,
    pub project_id: ProjectId,
    pub kind: AgentKind,
    pub title: String,
    /// Index into the UI's agent palette, so an agent keeps its color everywhere.
    pub color: u8,
    pub options: AgentOptions,
    /// Directory the agent works in (a git worktree for threads in a repo).
    pub cwd: String,
    pub branch: Option<String>,
    pub forked_from: Option<ForkOrigin>,
    pub created_at: Millis,
    /// A context agent updating the document from recent changes, rather than building it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub updates_context: bool,
    /// The runner the thread runs on (docs/remote-runners.md); `None` for
    /// this machine. Set by the desktop's hub, never by an engine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub runner: Option<RunnerId>,
    /// Who started the thread, in a shared project. Absent in older logs,
    /// and for threads that aren't shared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub started_by: Option<MemberId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum AgentKind {
    Thread,
    Subagent,
    Fork,
    /// Explores a project (read-only) and writes its context document.
    Context,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ForkOrigin {
    pub agent_id: AgentId,
    pub turn: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum AgentStatus {
    /// The model is generating.
    Thinking,
    /// A tool is running.
    Working,
    /// Blocked on the user (a permission prompt).
    Waiting,
    /// A thread finished its turn and is ready for the next message.
    Idle,
    /// A subagent completed its task.
    Done,
    Failed,
    Cancelled,
    /// Was running when Muon last quit.
    Interrupted,
}

impl AgentStatus {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Thinking | Self::Working | Self::Waiting)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentOptions {
    pub model: String,
    pub effort: Effort,
    pub mode: PermissionMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Effort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum PermissionMode {
    /// Ask before edits and before any command that is not known to be safe.
    Ask,
    /// Edit files freely; ask before commands that are not known to be safe.
    AutoEdit,
    /// Never ask.
    FullAuto,
}

/// A run of streamed text or thinking, by its length in UTF-16 code units
/// (how the UI counts string length).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StreamedPart {
    pub kind: StreamedKind,
    pub length: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum StreamedKind {
    Text,
    Thinking,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// Human summary of the call, e.g. "Read src/main.rs".
    pub title: String,
    /// Optional longer detail (a command line, a search pattern).
    pub detail: Option<String>,
    /// Set when this call spawned a subagent.
    pub child_agent_id: Option<AgentId>,
    /// What the call is for, in the agent's own few words ("Check repo
    /// status"), from tools that ask for it (`bash`). Shown in place of
    /// `title`, which stays what the call literally does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ToolResult {
    pub call_id: String,
    pub ok: bool,
    /// Very short result, e.g. "+12 −3", "42 lines", "exit 1".
    pub summary: String,
    /// Output shown when the row is expanded. Truncated.
    pub output: String,
    /// Set for file edits, so the transcript can show the change inline.
    pub patch: Option<Patch>,
    /// Image files (worktree-relative) the call produced or read.
    pub images: Vec<String>,
    /// Pages the call found or read, e.g. a web search's results.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<WebSource>,
}

/// A web page an agent drew on: a search result, a page it read, a citation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct WebSource {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Patch {
    pub path: String,
    /// Text before the edit (the replaced snippet, or the old file). Empty for new files.
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequest {
    pub id: String,
    pub tool: String,
    pub title: String,
    pub detail: Option<String>,
    /// The rule "Always allow" would save, e.g. `pnpm test *`.
    pub suggested_rule: Option<String>,
    /// The rule allows a build or test, which runs code from the project
    /// that the agent can change; the prompt says so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rule_runs_project_code: bool,
    /// Set when an agent wants to ask an external agent (docs/external-agents.md §9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub external_ask: Option<ExternalAskRequest>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct QuestionRequest {
    pub id: String,
    pub questions: Vec<Question>,
    /// The members the agent addressed (`ask_user` with `to`); empty: anyone who may answer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub to: Vec<MemberId>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub question: String,
    /// A very short label for the question, e.g. "Database".
    pub header: Option<String>,
    pub options: Vec<QuestionOption>,
    pub multi_select: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct QuestionOption {
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct QuestionAnswer {
    pub question: String,
    /// Labels of the chosen options.
    pub selected: Vec<String>,
    /// The user's own answer instead of, or in addition to, the options.
    pub other: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum PermissionDecision {
    AllowOnce,
    AllowAlways,
    Deny,
}

/// A problem an agent reported with its task or its environment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProblemReport {
    /// One line: what's wrong.
    pub summary: String,
    /// What it tried and what it saw.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub details: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kind: Option<ProblemKind>,
}

/// What a reported problem is with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ProblemKind {
    /// The task is unclear, contradictory or can't be done as asked.
    Task,
    /// Something the task needs is missing or broken: a file, a dependency,
    /// a service, a credential.
    Environment,
    /// A tool failed or gave wrong results without saying so.
    Tool,
}

/// Why earlier context was compacted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum CompactionReason {
    /// The prompt reached `context.compactAtTokens` (or 80% of the window).
    Threshold,
    /// At the start of a turn, close to the threshold: before the turn
    /// rather than in the middle of it.
    TurnStart,
    /// After a pause longer than the prompt cache lasts, when the next
    /// request would miss the cache anyway.
    Idle,
    /// Several tasks were finished since the last compaction.
    PhaseDone,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// How full an agent's context is, for the model it runs on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ContextUsage {
    /// The model it was measured for.
    pub model: String,
    /// The prompt's size now: what the last reply reported (input, cache
    /// reads and writes), plus an estimate of what was added since.
    pub prompt_tokens: u64,
    /// The part of the last request's prompt that was read from the cache.
    pub cached_tokens: u64,
    /// Output tokens of the current turn so far.
    pub turn_output_tokens: u64,
    /// The model's context window and output limit; `None` when unknown.
    pub context_window: Option<u64>,
    pub max_output_tokens: Option<u32>,
    /// The prompt size compaction happens at: `context.compactAtTokens`,
    /// lowered to 80% of the window when that's smaller.
    pub compact_at: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
}

impl Usage {
    pub fn add(&mut self, other: &Usage) {
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.cache_read_tokens += other.cache_read_tokens;
        self.cache_write_tokens += other.cache_write_tokens;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Outcome {
    Done { summary: String },
    Failed { error: String },
    Cancelled,
}

// ---- Non-event types returned by commands --------------------------------

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: ProjectId,
    pub name: String,
    pub path: String,
    pub is_git: bool,
    /// The model for new threads in this project, as `provider:model`.
    /// Their subagents take it from the thread. `None` uses the global default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub default_model: Option<String>,
}

/// A project Muon created from a prompt, and the thread it started on it.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct NewProject {
    pub project: Project,
    pub thread_id: AgentId,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    /// Qualified as `<providerId>:<modelId>`.
    pub id: String,
    pub label: String,
    /// The provider's display name.
    pub provider: String,
    pub provider_id: String,
    pub note: String,
    /// Its provider has a usable key, or needs none.
    pub available: bool,
    pub context_window: Option<u64>,
    pub pricing: Option<ModelPricing>,
}

/// USD per million tokens. Cost of a turn: each `Usage` count times its price.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelPricing {
    #[serde(default)]
    pub input: Option<f64>,
    #[serde(default)]
    pub output: Option<f64>,
    #[serde(default)]
    pub cache_read: Option<f64>,
    #[serde(default)]
    pub cache_write: Option<f64>,
}

/// The wire protocol a provider speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderApi {
    AnthropicMessages,
    OpenaiResponses,
    OpenaiChat,
    Gemini,
    /// Amazon Bedrock: Claude through InvokeModel, other models through Converse.
    Bedrock,
}

/// Where a provider's key comes from: the keychain, an environment variable,
/// a command, nowhere, or not needed (local models).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum KeyStatus {
    Saved,
    /// Read from the environment variable the provider names.
    Env,
    /// Printed by a command the user or their organization set
    /// (`auth.command`), used instead of a saved key.
    Command,
    Missing,
    NotNeeded,
}

/// A command that prints a provider's key, as Settings shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct KeyCommandInfo {
    pub command: String,
    /// The setting that holds it: `auth.command` (Anthropic's, like Claude
    /// Code's `apiKeyHelper`) or `auth.commands` (every other provider's).
    pub setting: String,
    /// The organization's managed.json sets it.
    pub by_organization: bool,
    /// The organization locked it, so it can't be changed here.
    pub locked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSummary {
    pub id: String,
    pub name: String,
    pub api: ProviderApi,
    pub built_in: bool,
    /// The user's file, for user providers and overrides of built-in ones.
    pub path: Option<String>,
    pub key_status: KeyStatus,
    pub key_env: Option<String>,
    /// The command its key comes from, when `key_status` is `command`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub key_command: Option<KeyCommandInfo>,
    /// Why the file couldn't be used. A broken override of a built-in
    /// provider is reported here while the built-in definition stays in use.
    pub error: Option<String>,
    pub models: Vec<ModelInfo>,
    /// The extension that contributes this provider; `None` for core and
    /// user providers.
    pub extension_id: Option<String>,
    /// Its server runs on this machine (a loopback base URL), so its models
    /// are local.
    pub local: bool,
    /// The model families of each tier it lists now, for building model
    /// profiles.
    #[serde(default)]
    pub tiers: ProviderTierModels,
}

/// A provider's model families per tier, best first, as its `tiers` order
/// them. A family with no listed model is left out.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProviderTierModels {
    pub frontier: Vec<TierModel>,
    pub standard: Vec<TierModel>,
    pub fast: Vec<TierModel>,
}

/// One model family of a provider's tier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TierModel {
    /// The model profile entry that names the family, `<providerId>:<glob>`,
    /// so a profile follows its new releases.
    pub entry: String,
    /// Qualified: the newest model of the family the provider lists now.
    pub model: String,
}

/// A model profile for the picker, with the model each tier resolves to now
/// (docs/model-routing.md).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ModelProfileSummary {
    /// `<extensionId>/<profileId>`, or `user/<id>` for the user's own: the
    /// value `agent.modelProfile` takes.
    pub id: String,
    pub title: String,
    pub description: String,
    pub frontier: ProfileTierChoice,
    pub standard: ProfileTierChoice,
    pub fast: ProfileTierChoice,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProfileTierChoice {
    /// Qualified. `None` when none of the tier's entries resolves now, so
    /// the thread's own provider serves it.
    pub model: Option<String>,
    /// Providers the tier names that have no key, when none resolves.
    pub needs_keys: Vec<String>,
}

/// One rate limit, as the provider's last reply reported it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RateLimit {
    /// From the provider file, e.g. "Tokens".
    pub name: String,
    pub limit: Option<u64>,
    pub remaining: Option<u64>,
    pub resets_at: Option<Millis>,
}

/// The credit a provider's key has, in USD. `None` means the provider
/// doesn't say.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Balance {
    pub remaining: Option<f64>,
    pub limit: Option<f64>,
    pub used: Option<f64>,
}

/// What a provider last said about the room that is left.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProviderLimits {
    pub provider_id: String,
    /// From the headers of the latest reply; empty until one arrives.
    pub rate_limits: Vec<RateLimit>,
    /// When that reply arrived.
    pub rate_limits_at: Option<Millis>,
    pub balance: Option<Balance>,
    pub balance_at: Option<Millis>,
    /// Why the latest balance request failed.
    pub balance_error: Option<String>,
}

/// Engine-wide news that isn't about any agent. Never persisted.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum EngineEvent {
    /// Providers or their model lists changed (a key was set, a provider
    /// installed or removed, or a live model list arrived).
    ModelsChanged {
        providers: Vec<ProviderSummary>,
        /// Every provider's models, as `models()` returns them.
        models: Vec<ModelInfo>,
    },
    /// The installed set, enablement or a dev extension changed. The UI
    /// refetches what it shows; frames reload when `generation` moves.
    ExtensionsChanged { generation: u64 },
    /// A provider reported new rate limits or credit.
    ProviderLimitsChanged { limits: ProviderLimits },
    /// Progress of `extension_install`, keyed by the plan it installs.
    ExtensionInstallProgress {
        plan_id: String,
        phase: InstallPhase,
        received: u64,
        total: u64,
        /// Set when `phase` is `failed`.
        error: Option<String>,
    },
    /// A contribution failed at runtime (an MCP server crashed, a frame
    /// didn't load); also recorded in the extension's `runtimeProblems`.
    ExtensionProblem { id: String, message: String },
    /// A project's MCP servers changed: one started, stopped or failed, an
    /// approval changed. The UI refetches `mcp_servers`.
    McpServersChanged { project_id: ProjectId },
    /// A project's memory changed: saved by an agent or the user, or its
    /// files edited by hand. The UI refetches `project_memory`.
    MemoryChanged { project_id: ProjectId },
    /// Skills were added, changed, removed or turned on or off: in
    /// `project_id`'s folders, or with `None` in the personal folders or
    /// extensions every project has. The UI refetches `list_skills`.
    SkillsChanged {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        project_id: Option<ProjectId>,
    },
    /// A project's context document was saved: built by an agent or written
    /// by someone. The UI refetches `project_context`.
    ContextChanged { project_id: ProjectId },
    /// Marketplace sources were added, removed, toggled or refetched.
    MarketplacesChanged {
        sources: Vec<MarketplaceSourceSummary>,
    },
    /// New output from a tracked process, batched (about every 50 ms).
    /// `offset..end` are byte offsets into everything it printed, so a view
    /// that loaded `process_output` up to `end` skips what it already has and
    /// notices a gap (then reloads).
    ProcessOutput {
        process_id: ProcessId,
        thread_id: AgentId,
        offset: u64,
        end: u64,
        text: String,
    },
    /// A project's thread folders were created, renamed, moved or deleted:
    /// the whole list, in no particular order.
    FoldersChanged {
        project_id: ProjectId,
        folders: Vec<ThreadFolder>,
    },
    /// A project's recurring schedules changed (created, edited, run,
    /// skipped, missed or deleted): the whole list.
    RecurringSchedulesChanged {
        project_id: ProjectId,
        schedules: Vec<RecurringSchedule>,
    },
    /// Files changed on disk in a folder the UI watches (`watch_files`), by
    /// anyone: an agent, another editor, git, a build. Exactly one of
    /// `thread_id` (its worktree) and `project_id` (the project's checkout)
    /// is set. A burst of changes arrives as one event.
    FilesChanged {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        thread_id: Option<AgentId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        project_id: Option<ProjectId>,
        /// What changed, relative to the folder; `.git/HEAD` when its
        /// branch moved. Absent when there were too many to list.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        paths: Option<Vec<String>>,
    },
    /// A code hook must run in an extension's `main` page. The UI hands
    /// `input` to the frame and answers with `extension_hook_result`.
    ExtensionHookCall {
        call_id: String,
        extension_id: String,
        /// The [`CodeHookRegistration`] to run.
        registration_id: String,
        // Boxed: it's far larger than the other variants.
        input: Box<HookInput>,
    },
    /// More of an external participant's reply. `replace`: `text` is the
    /// whole reply so far (the agent rewrote it), not an addition.
    ExternalDelta {
        thread_id: AgentId,
        message_id: String,
        text: String,
        replace: bool,
    },
    /// Muon is setting up a runtime it manages (uv) because an extension
    /// needs it and it isn't on PATH. Sent once per waiting extension per
    /// change; `failed` is also one of the extension's runtime problems.
    RuntimeSetup {
        /// e.g. `uv`.
        runtime: String,
        /// Who needs it; `None` for a project's own hook or a retry from Settings.
        extension_id: Option<String>,
        phase: RuntimeSetupPhase,
        received: u64,
        /// 0 when unknown.
        total: u64,
        /// Set when `phase` is `failed`.
        error: Option<String>,
    },
    /// A runner's connection changed (docs/remote-runners.md §4).
    RunnerStatus { runner: RunnerSummary },
    /// Who is in a shared host's projects now, and where they're looking:
    /// the whole list for `runner` each time (docs/multiplayer/protocol.md §7).
    Presence {
        runner: RunnerId,
        entries: Vec<PresenceEntry>,
    },
    /// A project item from a shared host: membership, roles, policy (§12.5).
    ProjectEvent {
        runner: RunnerId,
        envelope: ProjectEnvelope,
    },
    /// Someone is in a shared project's waiting room (§2.5). An admin
    /// compares `code` with them, then admits or denies `device`.
    Waiting {
        runner: RunnerId,
        project_id: ProjectId,
        device: DeviceId,
        /// The invite's label for them.
        label: String,
        /// The role the invite grants.
        role: Role,
        /// The six-digit verification code, as `482 913`.
        code: String,
        /// When the entry lapses.
        expires: Millis,
        /// For another device of an existing member: whose it is.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        member: Option<MemberId>,
        /// That member is you: one of your own devices, which you expect.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        yours: bool,
    },
    /// Someone is no longer in a waiting room: let in or denied, here or by
    /// another admin. An entry that lapses says nothing; `expires` covers it.
    WaitingEnded {
        runner: RunnerId,
        project_id: ProjectId,
        device: DeviceId,
    },
    /// A shared host offers this device a turn to run on its account (§9.4).
    TurnOffer {
        runner: RunnerId,
        agent_id: AgentId,
        turn: u32,
        reason: TurnOfferReason,
    },
    /// A shared host removed this device's person from a project, stopped
    /// sharing it, or disconnected them (docs/multiplayer/ux.md §11). The
    /// names are the host's, for the one line the window shows.
    HostNotice {
        runner: RunnerId,
        kind: HostNoticeKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        project_id: Option<ProjectId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        project_name: Option<String>,
        /// Who did it, by their label on the host.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        by: Option<String>,
    },
}

/// What a shared host did that ended this device's access, or its session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum HostNoticeKind {
    /// Out of the project; reconnecting is refused.
    Removed,
    /// The project isn't shared any more; still a member, so sharing it
    /// again brings them back.
    Unshared,
    /// Sessions closed; still a member, back when they reconnect.
    Disconnected,
}

/// Names a runner: `local` for this machine, or an id from `runners.list`.
pub type RunnerId = String;

/// The id of the runner inside the desktop app.
pub const LOCAL_RUNNER: &str = "local";

/// A runner threads can run on, and how the desktop's link to it is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RunnerSummary {
    pub id: RunnerId,
    pub name: String,
    /// Empty for the local runner.
    pub url: String,
    pub local: bool,
    /// New threads go here unless told otherwise.
    pub is_default: bool,
    pub state: RunnerState,
    /// Why it's unreachable or refused us.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
    /// A runner of your own, or a host someone shared projects from.
    #[serde(default)]
    pub kind: RunnerKind,
    /// Who you are on a shared host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub you: Option<MemberInfo>,
    /// The projects shared on it: with you, on a shared host; by you, on
    /// this Mac or a runner of your own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<SharedProjectRef>,
    /// The runner profile it was set up with, as the runner names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub profile: Option<String>,
    /// `true` when the host says it runs in a container or VM used for
    /// nothing else; absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub sandboxed: Option<bool>,
}

/// A shared project, as the runner list names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SharedProjectRef {
    pub id: ProjectId,
    pub name: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum RunnerKind {
    /// Paired with a token or a device key of your own: you're its owner.
    #[default]
    Own,
    /// Someone else's host, joined with an invite (docs/multiplayer/).
    Shared,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum RunnerState {
    Connected,
    Connecting,
    Unreachable,
    /// The runner refused the token; retried only once it's re-added.
    AuthFailed,
    /// This device's company sign-in to a team's server ran out; signing in
    /// again brings it back (docs/multiplayer/sso.md §6).
    SignInAgain,
    /// A shared host's owner or an admin disconnected this device. It's
    /// still a member, and reconnects only when the person asks.
    Disconnected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum RuntimeSetupPhase {
    Downloading,
    Ready,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    pub path: String,
    pub status: FileStatus,
    pub additions: u32,
    pub deletions: u32,
}

/// How a file changed; copies count as added and type changes as modified.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum FileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FileVersions {
    pub path: String,
    /// Content at the thread's base commit; empty for new files.
    pub original: String,
    /// Content in the working tree; empty for deleted files.
    pub modified: String,
}

/// A folder in the threads sidebar, for grouping a project's threads. Nests
/// through `parent_id`; `order` sorts it among its siblings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ThreadFolder {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub order: u32,
}

/// Outcome of an on-demand auto-group pass on a project's threads.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AutoGroupResult {
    pub moved: usize,
    pub folders_created: usize,
}

/// What every agent in a project knows about it up front.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProjectContext {
    pub text: String,
    pub updated_at: Millis,
    /// The agent that last built it; `None` when the user wrote it.
    pub agent_id: Option<AgentId>,
    /// The project commit it describes; changes since then may call for an update.
    #[serde(default)]
    pub base_sha: Option<String>,
    /// Why it was last updated automatically, fitting "Updated after …":
    /// "merging `muon/fix-tabs`". `None` for builds and the user's edits.
    #[serde(default)]
    pub reason: Option<String>,
    /// Who wrote it by hand in a shared project: their member id there.
    /// Absent for agents' builds and outside shared projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub by: Option<MemberId>,
}

/// Where a project memory entry is kept: `MEMORY.md` in the project's
/// checkout, which teammates see, or this user's own copy under `~/.muon`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum MemoryScope {
    Shared,
    Private,
}

/// A project's memory: facts and preferences people or agents chose to keep.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMemory {
    /// The entries of `MEMORY.md` in the project's checkout, in file order.
    pub shared: Vec<String>,
    /// This user's own entries for the project.
    pub private: Vec<String>,
}

/// Where a skill comes from. Earlier wins a name clash, except that an
/// installed extension's skill that loses one stays as `<extension>:<name>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum SkillOrigin {
    /// The project's `.muon/skills` or `.claude/skills`.
    Project,
    /// The user's `~/.muon/skills` or `~/.claude/skills`.
    Personal,
    /// An extension's `contributes.skills`.
    Extension,
}

/// Where a skill is turned off (`skills.disabled`, `skills.disabledInProjects`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum SkillDisabled {
    Project,
    Everywhere,
}

/// One skill, as the Skills panel and the composer's `/` menu show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SkillInfo {
    /// What agents and `/` call it: `<extension>:<name>` for an extension's
    /// skill that lost a name clash.
    pub name: String,
    pub description: String,
    pub origin: SkillOrigin,
    /// The folder it's in, for people: `.muon/skills`, `~/.claude/skills`,
    /// or for an extension's skill the extension's name.
    pub folder: String,
    /// The extension it comes with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub extension_id: Option<String>,
    /// Its `SKILL.md`, absolute.
    pub path: String,
    /// The `SKILL.md` of the skill of the same name that agents get instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub shadowed_by: Option<String>,
    /// Turned off, and where.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub disabled: Option<SkillDisabled>,
    /// Its folder holds scripts an agent can run.
    pub has_scripts: bool,
    /// Only people start it, with `/name` (`disable-model-invocation`).
    pub user_only: bool,
    /// Offered after `/` (`user-invocable`, on unless the skill says otherwise).
    pub slash: bool,
    /// What to type after `/name`, e.g. `[issue-number]` (`argument-hint`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub argument_hint: Option<String>,
}

/// The skills of a project: its own, the user's and its extensions', in
/// that order, with the ones that lose a name clash included and marked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SkillList {
    pub skills: Vec<SkillInfo>,
    /// A shared project: its turns use the host's project and extension
    /// skills, never anyone's personal ones (multiplayer protocol §9.5).
    pub shared: bool,
    /// Where new project skills go (`.muon/skills` in the checkout); absent
    /// for a project someone else shares.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project_folder: Option<String>,
    /// Where new personal skills go (`~/.muon/skills`).
    pub personal_folder: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactFile {
    /// Always starts with [`ARTIFACT_PREFIX`].
    pub path: String,
    pub bytes: u64,
    pub modified_at: Millis,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub path: String,
    pub line: u32,
    pub text: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SearchOptions {
    pub regex: bool,
    pub case_sensitive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub has_api_key: bool,
    pub defaults: AgentOptions,
    /// The user has confirmed their defaults (first-run onboarding is done).
    pub onboarded: bool,
}

// ---- Preferences (~/.muon/settings.json) ---------------------------------

/// One setting, declared once in `preferences.rs`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SettingSpec {
    /// Dotted key as written in settings.json, e.g. `agent.defaultMode`.
    pub key: String,
    pub category: String,
    pub title: String,
    pub description: String,
    pub kind: SettingKind,
    pub default: serde_json::Value,
    pub applies_to: AppliesTo,
    /// The extension that declares this setting; `None` for core settings.
    /// Its `category` is then the extension's display name.
    pub extension_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SettingKind {
    Boolean,
    Integer {
        min: Option<i64>,
        max: Option<i64>,
    },
    Number {
        min: Option<f64>,
        max: Option<f64>,
    },
    String {
        multiline: bool,
    },
    /// One of `options`. With `open`, the options are suggestions and any
    /// text is accepted.
    Enum {
        options: Vec<EnumOption>,
        #[serde(default)]
        open: bool,
    },
    StringList,
    /// Structured JSON whose shape the engine checks, such as
    /// `extensions.marketplaces`. Edited in settings.json or a dedicated view.
    Json,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EnumOption {
    pub value: String,
    pub label: String,
    pub description: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum AppliesTo {
    Engine,
    Ui,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Preferences {
    pub path: String,
    /// The file's raw text, for the JSON editor.
    pub text: String,
    /// Effective value of every known setting.
    pub values: serde_json::Map<String, serde_json::Value>,
    pub specs: Vec<SettingSpec>,
    /// Ignored entries in the file, as readable messages.
    pub problems: Vec<String>,
    /// Settings the organization locked (managed.json): shown with a lock,
    /// and refused by `set_preference`.
    #[serde(default)]
    pub locked: Vec<String>,
}

// ---- Messages sent while an agent works -----------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum MessageMode {
    /// Delivered at the agent's next step, without stopping it.
    Steer,
    /// Delivered as a new turn once the current one ends.
    Queue,
}

// ---- Attachments ----------------------------------------------------------

/// A file the user attached to a message, as the UI sends it.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentUpload {
    pub name: String,
    /// The file, base64. Saved unchanged.
    pub data: String,
    /// Images only: the copy the model sees, base64. The UI fits every image it
    /// can decode to the model's limits (long edge ≤ 2000 px, ≤ 5 MB of base64);
    /// an image without one is attached as a plain file.
    #[serde(default)]
    pub model_image: Option<String>,
}

/// A file attached to a user message, saved with the thread's artifacts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    /// The file's name as the user attached it.
    pub name: String,
    /// Where it was saved, e.g. `artifact:attachments/logo.png`.
    pub path: String,
    pub kind: AttachmentKind,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum AttachmentKind {
    Image,
    Pdf,
    Text,
    /// Anything else: the model is only told where it was saved.
    File,
}

// ---- Widgets --------------------------------------------------------------
//
// A small, fixed vocabulary agents use to show interactive UI in a thread
// (the `show_widget` tool). Field names are single words so the JSON is the
// same for the model and the UI.

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Widget {
    pub id: String,
    pub title: Option<String>,
    /// Shown in the thread's pinned bar instead of the transcript.
    pub pinned: bool,
    /// The agent is waiting for the user to submit it.
    pub waiting: bool,
    pub body: Vec<WidgetNode>,
    /// Increases with every update of the same widget.
    pub version: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum WidgetSize {
    Sm,
    Md,
    Lg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum WidgetTone {
    Default,
    Muted,
    Success,
    Warning,
    Danger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ButtonStyle {
    Primary,
    Secondary,
    Ghost,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct WidgetChoiceOption {
    pub label: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WidgetNode {
    Row {
        gap: Option<WidgetSize>,
        children: Vec<WidgetNode>,
    },
    Column {
        gap: Option<WidgetSize>,
        children: Vec<WidgetNode>,
    },
    Card {
        title: Option<String>,
        children: Vec<WidgetNode>,
    },
    Divider,
    Text {
        text: String,
        size: Option<WidgetSize>,
        tone: Option<WidgetTone>,
    },
    Stat {
        label: String,
        value: String,
        change: Option<String>,
    },
    Badge {
        text: String,
        tone: Option<WidgetTone>,
    },
    List {
        items: Vec<String>,
        ordered: Option<bool>,
    },
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Code {
        text: String,
        language: Option<String>,
    },
    /// `value` is 0 to 1.
    Progress {
        value: f64,
        label: Option<String>,
    },
    /// `src`: a worktree path, an `artifact:` path, or an http(s) URL.
    Image {
        src: String,
        alt: Option<String>,
    },
    /// A live view of a URL, HTML file or HTML artifact.
    Preview {
        target: String,
        height: Option<u32>,
    },
    Choice {
        id: String,
        label: Option<String>,
        options: Vec<WidgetChoiceOption>,
        multiple: Option<bool>,
        value: Option<Vec<String>>,
    },
    Toggle {
        id: String,
        label: String,
        value: Option<bool>,
    },
    Slider {
        id: String,
        label: String,
        min: f64,
        max: f64,
        step: Option<f64>,
        value: Option<f64>,
        unit: Option<String>,
    },
    Select {
        id: String,
        label: String,
        options: Vec<String>,
        value: Option<String>,
    },
    TextInput {
        id: String,
        label: String,
        placeholder: Option<String>,
        multiline: Option<bool>,
        value: Option<String>,
    },
    Button {
        label: String,
        style: Option<ButtonStyle>,
        icon: Option<String>,
        action: WidgetAction,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WidgetAction {
    OpenUrl {
        url: String,
    },
    OpenFile {
        path: String,
        line: Option<u32>,
    },
    OpenArtifact {
        path: String,
    },
    /// Runs in the thread's worktree, under the user's permission mode.
    Run {
        command: String,
    },
    Copy {
        text: String,
    },
    /// Sends `message` to the agent as if the user typed it.
    Send {
        message: String,
    },
    /// Sends the widget's current input values to the agent.
    Submit,
}

// ---- Tasks -----------------------------------------------------------------
//
// Each agent's own plan (the `tasks` tool), editable by the user too. The same
// ops come from the model and from the UI, so field names are single words.

/// Task ids are small numbers, unique within one agent's list.
pub type TaskId = u32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct Task {
    pub id: TaskId,
    pub title: String,
    pub detail: Option<String>,
    pub status: TaskStatus,
    /// The outcome, or what it's blocked on.
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Pending,
    #[serde(alias = "in-progress", alias = "active")]
    InProgress,
    #[serde(alias = "completed", alias = "complete")]
    Done,
    Blocked,
    #[serde(alias = "canceled")]
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum TaskEditor {
    User,
    Agent,
}

/// One edit to a task list. A batch applies in order, all or nothing.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "op", rename_all = "snake_case")]
#[ts(optional_fields)]
pub enum TaskOp {
    /// Replace the whole list; ids start again from 1.
    Set { tasks: Vec<NewTask> },
    /// Add a task at the end, or before `before`.
    Add {
        title: String,
        detail: Option<String>,
        status: Option<TaskStatus>,
        #[serde(default, deserialize_with = "task_ids::optional")]
        before: Option<TaskId>,
    },
    /// Change some fields; an empty `detail` or `note` clears it.
    Update {
        #[serde(deserialize_with = "task_ids::required")]
        id: TaskId,
        title: Option<String>,
        detail: Option<String>,
        status: Option<TaskStatus>,
        note: Option<String>,
    },
    Remove {
        #[serde(deserialize_with = "task_ids::required")]
        id: TaskId,
    },
    /// Move a task before `before`, or to the end.
    Move {
        #[serde(deserialize_with = "task_ids::required")]
        id: TaskId,
        #[serde(default, deserialize_with = "task_ids::optional")]
        before: Option<TaskId>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(optional_fields)]
pub struct NewTask {
    pub title: String,
    pub detail: Option<String>,
    pub status: Option<TaskStatus>,
    pub note: Option<String>,
}

/// Models write task ids as `3`, `"3"` or `"#3"`; all mean task 3.
mod task_ids {
    use serde::de::Error;
    use serde::{Deserialize, Deserializer};

    use super::TaskId;

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        Number(TaskId),
        Text(String),
    }

    pub fn required<'de, D: Deserializer<'de>>(deserializer: D) -> Result<TaskId, D::Error> {
        match Raw::deserialize(deserializer)? {
            Raw::Number(id) => Ok(id),
            Raw::Text(text) => text.trim().trim_start_matches('#').parse().map_err(|_| {
                D::Error::custom(format!("\"{text}\" is not a task id (ids are numbers)"))
            }),
        }
    }

    pub fn optional<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<TaskId>, D::Error> {
        #[derive(Deserialize)]
        struct Wrapped(#[serde(deserialize_with = "required")] TaskId);
        Ok(Option::<Wrapped>::deserialize(deserializer)?.map(|Wrapped(id)| id))
    }
}

// ---- Extensions -------------------------------------------------------------
// docs/extensions-design.md describes these; §18 lists the contract as built.
// Extension ids are `publisher.name`. A contribution's qualified id is
// `<extensionId>.<id>` for commands and `<extensionId>/<id>` for themes and
// writing styles (the form settings store).

/// Where an installed extension came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ExtensionSource {
    /// Ships inside the app; the id starts with `muon.`.
    Bundled,
    /// From a marketplace. Updates are checked against this source only.
    Marketplace {
        /// The [`MarketplaceSource`] id.
        source_id: String,
        /// The source's URL at install time, kept in case the source is removed.
        url: String,
        sha256: String,
    },
    /// From a local `.tgz`.
    File { path: String, sha256: String },
    /// Copied from a folder: a Muon extension, or a converted Claude Code plugin.
    Folder { path: String },
    /// A linked development folder, reloaded whenever it changes.
    Dev { path: String },
    /// Written and kept by Muon: `user.mcp`, the MCP servers the user added
    /// for all projects.
    Managed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ExtensionStatus {
    Active,
    Disabled,
    /// The manifest or a file it names is invalid; nothing it contributes is active.
    Error,
    /// `engines.muon` doesn't match this version of Muon.
    Incompatible,
    /// A dev folder that no longer exists.
    Missing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ProjectOverride {
    Enabled,
    Disabled,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeProblem {
    pub at: Millis,
    /// e.g. `mcpServers.fetch` or `panels.meter`.
    pub contribution: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionUpdate {
    pub version: String,
    /// Permission ids the update adds; non-empty means it needs consent.
    pub new_permissions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionSummary {
    pub id: String,
    pub version: String,
    pub display_name: String,
    pub description: String,
    /// `lucide:<name>`, or the icon file as a `data:` URL.
    pub icon: Option<String>,
    pub categories: Vec<String>,
    pub source: ExtensionSource,
    pub status: ExtensionStatus,
    pub enabled_globally: bool,
    /// The asked-about project's override, if it has one.
    pub project_override: Option<ProjectOverride>,
    /// Load errors, each naming the field, e.g. `contributes.themes[0].id: …`.
    pub problems: Vec<String>,
    /// The last 20 runtime failures, oldest first.
    pub runtime_problems: Vec<RuntimeProblem>,
    pub update: Option<ExtensionUpdate>,
    /// When a dev extension was last (re)loaded; `None` for other sources.
    pub reloaded_at: Option<Millis>,
    /// A dev extension's capability ids the user hasn't approved; it's off
    /// until they are (`InstallRequest::Dev` asks again).
    #[serde(default)]
    pub pending_permissions: Vec<String>,
    /// Listed in the organization's managed.json: installed for the user,
    /// and not uninstallable while listed.
    #[serde(default)]
    pub by_organization: bool,
    /// The kinds of contribution it makes, by their manifest `contributes`
    /// keys (`externalAgents`, `themes`, …), for the Contributes filter.
    pub contributes: Vec<String>,
    /// Set while one of its guard hooks can't run, until one runs again.
    #[serde(default)]
    pub guard_off: Option<GuardOff>,
}

/// Why an extension's guard hooks (hooks with `failClosed`) can't run.
/// Meanwhile the calls they guard are blocked and the rest run unchecked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GuardOff {
    /// Short, for a one-line notice: "node isn't installed".
    pub reason: String,
    /// The managed runtime that would fix it (`setup_runtime`), if any.
    pub runtime: Option<String>,
}

/// Everything the Extensions view lists, for one project or none.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionList {
    pub generation: u64,
    /// Only bundled extensions are loaded.
    pub safe_mode: bool,
    /// Installed, dev and bundled extensions, sorted by display name.
    pub extensions: Vec<ExtensionSummary>,
    /// Ids the project's `.muon/extensions.json` recommends, installed or not.
    pub recommended: Vec<String>,
}

/// How far a capability reaches, for grouping consent by risk. Every group
/// but `low` is high risk and gets the "Install it only if you trust …" notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum CapabilityGroup {
    /// Can change what agents do: hooks that block, rewrite or auto-approve;
    /// skills, instructions and writing styles, which agents act on.
    Agents,
    /// Can run code on your computer: command hooks, MCP servers, shell.
    Code,
    /// Can read or send your data: transcripts, files, network origins.
    Data,
    /// Can change Muon: `agents:control`, `settings:write`.
    Muon,
    /// Themes, settings, previews and the like.
    Low,
}

/// One thing an extension can do, in plain words, e.g. "Runs before every
/// `bash` command and can block it or change it".
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Capability {
    /// The permission id it comes from (see §18), e.g. `mcp:fetch`,
    /// `hooks:PreToolUse` or `network:https://api.acme.dev`.
    pub id: String,
    pub group: CapabilityGroup,
    pub text: String,
    /// Exact command lines, matchers or hosts, shown under the sentence.
    pub detail: Option<String>,
    /// In an update's plan, for a capability the installed version has
    /// with other details: what `detail` was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub previous_detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionDetail {
    #[serde(flatten)]
    pub summary: ExtensionSummary,
    /// Markdown.
    pub readme: Option<String>,
    /// Markdown.
    pub changelog: Option<String>,
    /// What it can do, as the consent dialog showed it.
    pub capabilities: Vec<Capability>,
    pub contributions: ContributionSummary,
}

/// Everything an extension contributes, for its Contributions tab.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ContributionSummary {
    pub skills: Vec<SkillContribution>,
    pub instructions: Vec<InstructionContribution>,
    pub writing_styles: Vec<WritingStyleContribution>,
    pub providers: Vec<ProviderContribution>,
    pub mcp_servers: Vec<McpServerContribution>,
    pub commands: Vec<CommandContribution>,
    pub settings: Vec<SettingSpec>,
    pub themes: Vec<ThemeContribution>,
    pub editor_themes: Vec<EditorThemeContribution>,
    pub previews: Vec<PreviewContribution>,
    pub panels: Vec<PanelContribution>,
    pub permission_presets: Vec<PresetContribution>,
    pub layout_profiles: Vec<LayoutProfileContribution>,
    pub sharing_presets: Vec<SharingPreset>,
    pub teams: Vec<TeamInfo>,
    pub runner_profiles: Vec<RunnerProfile>,
    pub composer_actions: Vec<ComposerAction>,
    pub task_list_actions: Vec<TaskListAction>,
    pub status_items: Vec<StatusItem>,
    pub menus: Vec<MenuContribution>,
    pub thread_marks: Vec<ThreadMarkContribution>,
    pub hooks: Vec<HookContribution>,
    pub external_agents: Vec<ExternalAgentContribution>,
    pub main: Option<MainContribution>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SkillContribution {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum InstructionRole {
    Thread,
    Subagent,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct InstructionContribution {
    pub id: String,
    pub roles: Vec<InstructionRole>,
    /// The condition in words, e.g. "when Accessibility notes is on".
    pub when: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct WritingStyleContribution {
    /// Qualified: `<extensionId>/<styleId>`, the `building.writingStyle` value.
    pub id: String,
    pub title: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProviderContribution {
    pub id: String,
    pub name: String,
    /// Model labels from the definition file.
    pub models: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum McpTransport {
    Stdio,
    Http,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct McpServerContribution {
    /// The server key, after any rename for a clash (`<extName>_<server>`).
    pub name: String,
    pub transport: McpTransport,
    /// The full command line for stdio, or the URL for HTTP.
    pub target: String,
    pub read_only_tools: Vec<String>,
}

/// An agent outside Muon that the extension lets the user @-mention
/// (docs/external-agents.md §5), with its URL as written.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ExternalAgentContribution {
    /// Its own id, without the extension's.
    pub id: String,
    pub name: String,
    pub description: String,
    pub url: String,
    /// The host shared conversations are sent to.
    pub source: String,
    pub share: ShareMode,
}

/// One MCP server a project's threads get, from an active extension or the
/// project's own `.mcp.json`, for the project overview and extension pages.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct McpServerStatus {
    /// The server key; tools are `mcp__<name>__<tool>`.
    pub name: String,
    /// `None` for a server from the project's own files.
    pub extension_id: Option<String>,
    pub transport: McpTransport,
    /// The full command line for stdio, or the URL for HTTP: what approval covers.
    pub target: String,
    /// For a project server, the rest of what approval covers: every header
    /// and env entry, naming the environment variables it sends and where.
    #[serde(default)]
    pub details: Vec<McpServerDetail>,
    pub state: McpServerState,
}

/// One line of what a project MCP server's approval covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct McpServerDetail {
    /// E.g. "Header Authorization: Bearer ${API_KEY}: sends the value of $API_KEY to example.com".
    pub text: String,
    /// It sends one of Muon's own credentials (a provider key).
    pub warning: bool,
}

/// Where an added MCP server goes: the project's `.mcp.json`, or `user.mcp`,
/// the extension Muon keeps for servers every project gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum McpScope {
    Project,
    AllProjects,
}

/// An MCP server to add (`add_mcp_server`). `server` is a Claude Code
/// `.mcp.json` entry; its env and header values may name secrets as
/// `${secret:NAME}`, whose values are in `secrets` and are saved only in
/// `config.json`.
#[derive(Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct McpServerAdd {
    pub name: String,
    pub server: serde_json::Value,
    pub scope: McpScope,
    #[serde(default)]
    pub secrets: BTreeMap<String, String>,
}

/// Names only: `secrets` holds keys, and the entry's env and header values,
/// arguments and URL may hold keys typed in directly.
impl std::fmt::Debug for McpServerAdd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let names = |field: &str| -> Vec<String> {
            self.server[field]
                .as_object()
                .map(|values| values.keys().cloned().collect())
                .unwrap_or_default()
        };
        f.debug_struct("McpServerAdd")
            .field("name", &self.name)
            .field("scope", &self.scope)
            .field("env", &names("env"))
            .field("headers", &names("headers"))
            .field("secrets", &self.secrets.keys().collect::<Vec<_>>())
            .finish()
    }
}

#[cfg(test)]
#[test]
fn mcp_server_add_debug_shows_no_values() {
    let add = McpServerAdd {
        name: "linear".into(),
        server: serde_json::json!({
            "url": "https://mcp.example.com/?key=url-secret",
            "headers": {"Authorization": "Bearer typed-secret"},
        }),
        scope: McpScope::AllProjects,
        secrets: BTreeMap::from([("LINEAR_KEY".into(), "saved-secret".into())]),
    };
    let shown = format!("{add:?}");
    assert!(shown.contains("Authorization") && shown.contains("LINEAR_KEY"));
    assert!(!shown.contains("-secret"), "{shown}");
}

/// An agent's `add_mcp_server` call. It never carries secret values: the
/// user types those into the card.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct McpServerProposal {
    pub id: String,
    pub name: String,
    pub server: serde_json::Value,
    pub scope: McpScope,
    /// Why the agent wants it, in its words.
    pub reason: String,
    /// Each header and env entry, naming the variables and secrets it sends and where.
    #[serde(default)]
    pub details: Vec<McpServerDetail>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum McpServerState {
    /// From the project's files and not yet approved (`set_mcp_server_approval`).
    NeedsApproval,
    /// The user said no; it never runs unless approved later.
    Denied,
    /// The definition can't be used, e.g. a variable it names isn't set.
    Invalid {
        message: String,
    },
    /// Starts when a thread needs it.
    Stopped,
    Running {
        tools: Vec<String>,
    },
    /// Couldn't start, or crashed too often. Tried again a minute later.
    Failed {
        message: String,
        /// The end of what it printed to stderr.
        stderr: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CommandContribution {
    /// Qualified: `<extensionId>.<id>`.
    pub id: String,
    pub extension_id: String,
    pub title: String,
    /// Defaults to the extension's display name. ⌘K shows "<category>: <title>".
    pub category: String,
    /// `lucide:<name>`.
    pub icon: Option<String>,
    pub action: CommandAction,
    /// Shown only while this holds: a `when` clause over context keys like
    /// `thread.hasBranch` (`src/features/extensions/contributions/when.ts`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub when: Option<String>,
    /// For a `prompt` command: the name the composer offers it under after
    /// `/`, next to skills. Picking it puts its text in the composer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub slash: Option<String>,
}

/// The context menus an extension may add items to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum MenuKind {
    /// A thread's row and tab. The command gets `{ agentId }`.
    Thread,
    /// A file in a worktree. The command gets `{ threadId, path }`.
    File,
    /// A dock tab. The command gets `{ kind }`, plus `agentId` and `path`
    /// when the tab has them.
    Tab,
    /// A folder of threads. The command gets `{ projectId, folderId, name }`.
    Folder,
}

/// An item in one of Muon's context menus. Muon draws it; choosing it runs
/// the extension's command for what was right-clicked.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MenuContribution {
    pub extension_id: String,
    pub menu: MenuKind,
    /// A qualified command id.
    pub command: String,
    /// The command's title and icon.
    pub title: String,
    pub icon: Option<String>,
    /// Shown only while this holds, and the command's own `when`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub when: Option<String>,
}

/// A mark an extension may show on thread rows (`muon.ui.setThreadMark`),
/// drawn by Muon from a declared icon.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ThreadMarkContribution {
    pub extension_id: String,
    pub id: String,
    /// `lucide:<name>`.
    pub icon: String,
    pub tooltip: String,
}

/// What choosing a command does. Only `shell` goes through the engine
/// (`extension_run_command`); the UI handles the others itself.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CommandAction {
    Shell {
        command: String,
        cwd: CommandCwd,
        /// Show the command line and ask before running it.
        confirm: bool,
    },
    Prompt {
        text: String,
        /// `false` puts the text in the composer for editing instead.
        send: bool,
    },
    /// Opens one of the extension's own panels.
    Panel { panel: String },
    /// Delivered to the extension's `main` page (`muon.onCommand(name)`).
    Code { name: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum CommandCwd {
    /// The active thread's worktree.
    Thread,
    Project,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ThemeContribution {
    /// Qualified: `<extensionId>/<themeId>`, the `appearance.colorTheme` value.
    pub id: String,
    pub extension_id: String,
    pub title: String,
    pub light: Option<ThemeVariant>,
    pub dark: Option<ThemeVariant>,
}

/// Validated colors. A token that's missing falls back to Muon's own.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ThemeVariant {
    /// CSS color tokens (`background`, `status-working`, `agent-3`, …).
    pub colors: BTreeMap<String, String>,
    /// Monaco palette entries, hex only.
    pub editor: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ThemeAppearance {
    Light,
    Dark,
}

/// How an editor theme file is written, detected by the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum EditorThemeFormat {
    /// Monaco's `IStandaloneThemeData`: `base`, `inherit`, `rules`, `colors`.
    Monaco,
    /// A VS Code color theme: `colors` and TextMate `tokenColors`; the UI
    /// converts it.
    Vscode,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EditorThemeContribution {
    /// Qualified: `<extensionId>/<themeId>`, an `editor.theme` value.
    pub id: String,
    pub extension_id: String,
    pub title: String,
    pub appearance: ThemeAppearance,
    pub format: EditorThemeFormat,
    /// The validated file without comments, reduced to the keys its format
    /// uses (Monaco: base, inherit, rules, colors; VS Code: type, colors,
    /// tokenColors).
    pub theme: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ComposerAction {
    pub extension_id: String,
    /// A qualified command id.
    pub command: String,
    /// `lucide:<name>`; defaults to the command's icon.
    pub icon: Option<String>,
}

/// A button next to an agent's task list, above its composer. It runs a
/// `panel` or `code` command for that agent: the panel opens with
/// `params: { agentId }`, the code command gets `args: { agentId }`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TaskListAction {
    pub extension_id: String,
    /// A qualified command id.
    pub command: String,
    /// The button's text; defaults to the command's title.
    pub title: String,
    /// `lucide:<name>`; defaults to the command's icon.
    pub icon: Option<String>,
}

/// Text in the title bar, set at runtime with `muon.ui.setStatus`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct StatusItem {
    pub extension_id: String,
    pub id: String,
    pub tooltip: String,
    /// A qualified command id, run on click.
    pub command: Option<String>,
}

/// The built-in renderers a mapping can point a file type at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum BuiltinPreview {
    Markdown,
    Html,
    Svg,
    Mermaid,
    Image,
    Code,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum PreviewPriority {
    /// The default renderer for its file types, ahead of built-ins.
    Default,
    /// Listed under the preview's "Open with" menu.
    Option,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(
    tag = "form",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PreviewContribution {
    /// Shows more file types with a built-in renderer.
    Mapping {
        extension_id: String,
        /// Matched against the end of the file name, e.g. `mdc` or `stats.json`.
        extensions: Vec<String>,
        #[serde(rename = "as")]
        renderer: BuiltinPreview,
        /// For `code`: the Monaco language id.
        language: Option<String>,
    },
    /// Renders files in a sandboxed frame.
    Code {
        extension_id: String,
        id: String,
        title: String,
        extensions: Vec<String>,
        /// A `muon-ext:` URL.
        entry: String,
        priority: PreviewPriority,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum PanelScope {
    Global,
    /// Follows the tab's project.
    Project,
    /// Follows the workspace's active thread.
    Thread,
}

/// Where a panel belongs in the workspace, besides wherever the user drags it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum PanelPlacement {
    /// One of the activity bar's views, shown in the primary sidebar.
    Sidebar,
    /// In the strip under the main content, with terminals.
    Bottom,
    /// In the main content, beside or in place of the thread. Where panels open without a placement.
    Center,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PanelContribution {
    pub extension_id: String,
    pub id: String,
    pub title: String,
    /// `lucide:<name>`.
    pub icon: Option<String>,
    /// A `muon-ext:` URL.
    pub entry: String,
    pub scope: PanelScope,
    pub placement: Option<PanelPlacement>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Activation {
    /// Created when one of the extension's `code` commands first runs.
    Lazy,
    /// Created at app start.
    Startup,
}

/// An extension's hidden background page.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MainContribution {
    pub extension_id: String,
    /// A `muon-ext:` URL.
    pub entry: String,
    pub activation: Activation,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PresetContribution {
    pub id: String,
    pub title: String,
    pub description: String,
    /// "Always allow" command patterns.
    pub commands: Vec<String>,
    pub allow_edits: bool,
    /// The project overview suggests the preset when this file exists.
    pub detect_file: Option<String>,
}

/// A preset whose `detect` file exists in the asked-about project.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PresetSuggestion {
    pub extension_id: String,
    pub preset_id: String,
    pub title: String,
    pub description: String,
}

/// The effective set's UI contributions for one project (or none), as the
/// UI consumes them. Engine-side contributions (skills, instructions,
/// providers, MCP servers, settings) don't appear here.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct UiContributions {
    pub generation: u64,
    pub themes: Vec<ThemeContribution>,
    pub editor_themes: Vec<EditorThemeContribution>,
    pub commands: Vec<CommandContribution>,
    pub composer_actions: Vec<ComposerAction>,
    pub task_list_actions: Vec<TaskListAction>,
    pub status_items: Vec<StatusItem>,
    pub previews: Vec<PreviewContribution>,
    pub panels: Vec<PanelContribution>,
    pub mains: Vec<MainContribution>,
    pub preset_suggestions: Vec<PresetSuggestion>,
    pub layout_profiles: Vec<LayoutProfileContribution>,
    /// Ids of the profiles whose `detect` files exist in the asked-about
    /// project, in the order the profiles are listed.
    pub layout_suggestions: Vec<String>,
    /// Presets for the share dialog, in the order extensions list them.
    pub sharing_presets: Vec<SharingPreset>,
    pub menus: Vec<MenuContribution>,
    pub thread_marks: Vec<ThreadMarkContribution>,
    /// Extension id to its granted permission ids, for the frame bridge.
    pub granted: BTreeMap<String, Vec<String>>,
}

/// What to install, for `extension_plan_install`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum InstallRequest {
    Marketplace {
        id: String,
        /// A [`MarketplaceSource`] id. `None`: the installed extension's own
        /// source, or else the first enabled source that has it.
        source: Option<String>,
        /// `None`: the newest version compatible with this Muon.
        version: Option<String>,
    },
    /// A local `.tgz`.
    File { path: String },
    /// A folder to copy: a Muon extension or a Claude Code plugin.
    Folder { path: String },
    /// A Muon extension folder to link for development, reloaded whenever
    /// it changes. Asked again when a reload adds capabilities.
    Dev { path: String },
}

/// What an install would do, for the consent dialog. Valid for 10 minutes.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct InstallPlan {
    pub plan_id: String,
    pub id: String,
    pub display_name: String,
    /// Who the consent dialog asks the user to trust. `id` is the part of
    /// the extension id before the dot; `verified` comes from the
    /// marketplace and is false for files and folders.
    pub publisher: MarketplacePublisher,
    pub version: String,
    /// Bytes to download (or copy).
    pub size: u64,
    /// The source it will be recorded with; carries the sha256 to show.
    pub source: ExtensionSource,
    /// Everything it can do, grouped by risk in the dialog.
    pub capabilities: Vec<Capability>,
    /// Capability ids not granted to an installed version, to highlight.
    /// Empty means no dialog.
    pub new_permissions: Vec<String>,
    /// The installed version this replaces.
    pub replaces: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum InstallPhase {
    Downloading,
    Verifying,
    Installing,
    Done,
    Failed,
}

/// The outcome of a `shell` command.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionCommandOutput {
    /// `None` when it was killed (timeout or signal).
    pub exit_code: Option<i32>,
    /// Stdout and stderr, interleaved, truncated from the front.
    pub output: String,
    pub timed_out: bool,
}

/// A code extension's storage call (`muon.storage`), at most 1 MB per extension.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum StorageOp {
    Get {
        key: String,
    },
    Set {
        key: String,
        value: serde_json::Value,
    },
    Delete {
        key: String,
    },
    Keys,
}

/// A code extension's `muon.net.fetch`, allowed only to granted origins.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct FetchRequest {
    pub url: String,
    /// Defaults to GET.
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FetchResponse {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub text: String,
}

/// A code extension's call that reads or acts on agents (`muon.agents.*`),
/// for `extension_agents`. The engine checks the permission each one needs:
/// `tasks` needs `agents:read`, `send` and `startThread` need
/// `agents:write`, `rename`, `archive`, `moveToFolder` and `pin` need
/// `threads:organize`, the rest `agents:control`. None of them deletes, and
/// none puts an agent in Full auto.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(
    tag = "method",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ExtensionAgentCall {
    Send {
        agent_id: AgentId,
        text: String,
        #[serde(default)]
        #[ts(optional = nullable)]
        mode: Option<MessageMode>,
    },
    /// Returns the new thread's id.
    StartThread {
        project_id: ProjectId,
        prompt: String,
        /// Defaults to the user's default model.
        #[serde(default)]
        #[ts(optional = nullable)]
        model: Option<String>,
        /// A branch or commit its worktree starts at, instead of the
        /// project's checkout.
        #[serde(default)]
        #[ts(optional = nullable)]
        base: Option<String>,
        /// The folder it goes in, as names from the top level; found
        /// (ignoring case) or made.
        #[serde(default)]
        #[ts(optional = nullable)]
        folder: Option<Vec<String>>,
        /// Ask or Auto-edit; Full auto is refused. Defaults to the
        /// project's default mode.
        #[serde(default)]
        #[ts(optional = nullable)]
        mode: Option<PermissionMode>,
    },
    Stop {
        agent_id: AgentId,
    },
    /// Reopens a stopped or archived thread.
    Resume {
        agent_id: AgentId,
    },
    /// Returns the fork's id.
    Fork {
        agent_id: AgentId,
        turn: u32,
    },
    AnswerQuestion {
        request_id: String,
        answers: Option<Vec<QuestionAnswer>>,
    },
    ResolvePermission {
        request_id: String,
        decision: PermissionDecision,
    },
    /// Changes only the given fields of the agent's options.
    Configure {
        agent_id: AgentId,
        /// Only the fields to change.
        #[ts(type = "Partial<AgentOptions>")]
        options: serde_json::Map<String, serde_json::Value>,
    },
    /// Returns the agent's task list.
    Tasks {
        agent_id: AgentId,
    },
    EditTasks {
        agent_id: AgentId,
        ops: Vec<TaskOp>,
    },
    /// Names a thread, as renaming it by hand does: it's never named
    /// automatically again.
    Rename {
        agent_id: AgentId,
        title: String,
    },
    /// Moves a thread to Done (stopping it), or back.
    Archive {
        agent_id: AgentId,
        archived: bool,
    },
    /// Puts a thread in a folder, named from the top level and found
    /// (ignoring case) or made, or at the top level (`None`).
    MoveToFolder {
        agent_id: AgentId,
        folder: Option<Vec<String>>,
    },
    Pin {
        agent_id: AgentId,
        pinned: bool,
    },
}

// ---- Marketplaces -------------------------------------------------------------
// Any number of sources speak the open `muon-marketplace/1` protocol
// (docs/schemas/marketplace-index.schema.json). The list is the
// `extensions.marketplaces` setting.

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceSource {
    pub id: String,
    pub name: String,
    /// The base URL that `index.json` and relative paths resolve against.
    pub url: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceSourceSummary {
    #[serde(flatten)]
    pub source: MarketplaceSource,
    /// From the last index fetched; `None` before the first fetch.
    pub extension_count: Option<u32>,
    pub fetched_at: Option<Millis>,
    /// Why the last fetch failed; the cached index stays in use.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum MarketplaceSort {
    #[default]
    Relevance,
    Downloads,
    Updated,
    Name,
    /// Best rated first, by a Bayesian average; unrated entries last.
    Rating,
}

/// A source's star rating summary for one extension. Sources differ, so
/// each entry carries its own source's.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceRating {
    /// 1 to 5, to one decimal.
    pub average: f64,
    pub count: u32,
}

/// Another source's rating of the same extension.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SourceRating {
    /// The [`MarketplaceSource`] id.
    pub source: String,
    pub rating: MarketplaceRating,
}

/// A search over every enabled source: static sources' cached indexes and
/// the servers of sources with the search API, merged into one list. Empty
/// text with the default sort lists featured entries first.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(optional_fields = nullable)]
pub struct MarketplaceQuery {
    #[ts(optional = nullable)]
    pub text: String,
    pub category: Option<String>,
    /// Only entries that contribute at least one of these kinds, by their
    /// manifest `contributes` keys (`externalAgents`, `themes`, …). Empty:
    /// no filter.
    #[ts(optional = nullable)]
    pub contributes: Vec<String>,
    /// Only this [`MarketplaceSource`] id.
    pub source: Option<String>,
    #[ts(optional = nullable)]
    pub installed_only: bool,
    #[ts(optional = nullable)]
    pub compatible_only: bool,
    #[ts(optional = nullable)]
    pub sort: MarketplaceSort,
    /// Where to continue: the previous page's
    /// [`MarketplaceResults::next_cursor`]. `None`: the first page.
    pub cursor: Option<String>,
    /// Entries per page: 50 when `None`, at most 200. A refresh can ask for
    /// everything already shown in one page.
    pub page_size: Option<u32>,
}

impl Default for MarketplaceQuery {
    fn default() -> Self {
        Self {
            text: String::new(),
            category: None,
            contributes: Vec::new(),
            source: None,
            installed_only: false,
            compatible_only: true,
            sort: MarketplaceSort::default(),
            cursor: None,
            page_size: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceResults {
    pub entries: Vec<MarketplaceEntry>,
    /// Matches across all pages and sources.
    pub total: u32,
    /// Pass as [`MarketplaceQuery::cursor`] for the next page; `None` on the
    /// last page. Opaque.
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MarketplacePublisher {
    pub id: String,
    pub display_name: String,
    pub verified: bool,
}

/// One extension in one source. The same id in two sources is two entries.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceEntry {
    pub id: String,
    /// The [`MarketplaceSource`] id it's listed in.
    pub source: String,
    pub display_name: String,
    pub description: String,
    pub publisher: MarketplacePublisher,
    pub categories: Vec<String>,
    pub keywords: Vec<String>,
    /// `lucide:<name>`, or the cached icon as a `data:` URL.
    pub icon: Option<String>,
    pub downloads: u64,
    /// RFC 3339.
    pub updated_at: String,
    /// The newest version this Muon can run, else the newest version.
    pub latest: String,
    /// Whether any version can run on this Muon.
    pub compatible: bool,
    /// The installed version, if any.
    pub installed: Option<String>,
    /// The source lists it under `featured`.
    pub featured: bool,
    /// `latest`'s permission ids.
    pub permissions: Vec<String>,
    /// `latest`'s contribution counts, e.g. `{"themes": 1}`.
    pub contributes: BTreeMap<String, u32>,
    /// `latest`'s skills, when the source lists them (marketplace protocol
    /// §3.3 `skills`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<SkillContribution>,
    /// The source's star rating; `None` when it has none or doesn't rate.
    pub rating: Option<MarketplaceRating>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceVersion {
    pub version: String,
    /// The `engines.muon` range.
    pub engines: String,
    pub compatible: bool,
    /// RFC 3339.
    pub published_at: String,
    pub size: u64,
    /// Withdrawn by its publisher: never installed, but still listed.
    pub yanked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceDetail {
    #[serde(flatten)]
    pub entry: MarketplaceEntry,
    /// Newest first.
    pub versions: Vec<MarketplaceVersion>,
    pub readme: Option<String>,
    pub changelog: Option<String>,
    /// What `latest` can do, from its published manifest.
    pub capabilities: Vec<Capability>,
    /// Other enabled sources that list the same id, to install from instead.
    pub also_in: Vec<String>,
    /// The ratings those other sources give it, where they have one.
    pub also_rated: Vec<SourceRating>,
    /// The source takes ratings (`capabilities.ratings`). Muon sends one
    /// only for an extension installed from it, or rated before.
    pub accepts_ratings: bool,
}

// ---- Hooks ---------------------------------------------------------------------
// Lifecycle hooks compatible with Claude Code's: `hooks.json` files import as
// is. Inputs use Claude Code's snake_case field names, so its hook scripts
// read them unchanged; outputs use Muon's flat camelCase shape (Claude Code's
// nested `hookSpecificOutput` is also accepted from command hooks).

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
pub enum HookEvent {
    /// A thread starts or resumes.
    SessionStart,
    /// Before a user message reaches the agent.
    UserPromptSubmit,
    /// Before any tool runs; matched on the tool name.
    PreToolUse,
    /// Before Muon asks the user; an answer here answers for the user.
    PermissionRequest,
    /// After a tool finishes; matched on the tool name.
    PostToolUse,
    /// A thread is about to end its turn.
    Stop,
    SubagentStop,
    /// The agent waits on the user, or finished. Output is ignored.
    Notification,
}

/// What a hook decided. Which ones count depends on the event: `allow`,
/// `deny` and `ask` for `PreToolUse`; `allow` and `deny` for
/// `PermissionRequest`; `block` for `UserPromptSubmit`, `PostToolUse`,
/// `Stop` and `SubagentStop`. The first `deny` or `block` wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum HookDecision {
    Allow,
    Deny,
    Ask,
    Block,
}

/// What a hook receives: JSON on stdin for command hooks, the handler's
/// argument for code hooks.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct HookInput {
    /// The thread (Claude Code's name for it).
    pub session_id: AgentId,
    /// The agent the event is about: the thread or one of its subagents.
    pub agent_id: AgentId,
    pub project_id: ProjectId,
    /// The agent's worktree.
    pub cwd: String,
    #[serde(flatten)]
    pub event: HookEventInput,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "hook_event_name")]
pub enum HookEventInput {
    SessionStart {
        source: SessionSource,
    },
    UserPromptSubmit {
        prompt: String,
        attachments: Vec<Attachment>,
    },
    PreToolUse {
        tool_name: String,
        tool_input: serde_json::Value,
    },
    PermissionRequest {
        tool_name: String,
        tool_input: serde_json::Value,
        /// What the prompt would say.
        title: String,
        detail: Option<String>,
    },
    PostToolUse {
        tool_name: String,
        tool_input: serde_json::Value,
        tool_response: HookToolResponse,
    },
    Stop {
        /// A stop hook already kept this turn going; don't loop forever.
        stop_hook_active: bool,
        last_reply: String,
    },
    SubagentStop {
        stop_hook_active: bool,
        last_reply: String,
    },
    Notification {
        kind: NotificationKind,
        message: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum SessionSource {
    Startup,
    Resume,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum NotificationKind {
    /// Waiting on a permission prompt, a question or a widget.
    Waiting,
    Finished,
    /// The agent reported a problem with its task or environment (`report_problem`).
    Problem,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct HookToolResponse {
    pub is_error: bool,
    /// The one-line summary the transcript shows.
    pub summary: String,
    /// What the model sees.
    pub output: String,
}

/// What a hook returns. Every field is optional; `{}` means proceed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(optional_fields = nullable)]
pub struct HookOutput {
    pub decision: Option<HookDecision>,
    /// Why; shown to the user and, for `block` and `deny`, to the agent.
    pub reason: Option<String>,
    /// Added for the agent (`SessionStart`, `UserPromptSubmit`, `PostToolUse`).
    pub additional_context: Option<String>,
    /// `PreToolUse`: the tool input to use instead. Rewrites chain.
    pub updated_input: Option<serde_json::Value>,
    /// `UserPromptSubmit`: the message to send instead.
    pub updated_prompt: Option<String>,
}

/// A command hook from a manifest's `contributes.hooks`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HookContribution {
    pub event: HookEvent,
    /// A regex over tool names (`bash`, `edit_file|write_file`, `mcp__.*`).
    /// `None` matches everything.
    pub matcher: Option<String>,
    pub command: String,
    pub timeout_seconds: u32,
}

/// A code hook a `main` page registered with `muon.hooks.on`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CodeHookRegistration {
    /// Assigned by the frame bridge; comes back in `ExtensionHookCall`.
    pub id: String,
    pub event: HookEvent,
    pub matcher: Option<String>,
}

/// A project file that defines hooks (`.muon/hooks.json`,
/// `.claude/settings.json`, `.claude/settings.local.json`). Its hooks run
/// only once the user approves them as written.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProjectHookFileStatus {
    /// Relative to the project.
    pub file: String,
    /// With matchers mapped to Muon's tool names.
    pub hooks: Vec<HookContribution>,
    pub state: ProjectHooksState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ProjectHooksState {
    /// New, or changed since the user decided.
    NeedsApproval,
    Approved,
    Denied,
}

pub type ProcessId = String;

/// A shell command an agent (or a widget button) ran, or a terminal the user
/// opened, tracked from start to exit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProcessInfo {
    pub id: ProcessId,
    /// The agent that ran it, and its thread.
    pub agent_id: AgentId,
    pub thread_id: AgentId,
    /// The `bash` call that started it; `None` for a widget's run button.
    pub call_id: Option<String>,
    pub command: String,
    pub cwd: String,
    /// Started in the background: it outlives the call that started it.
    /// Background processes run on a terminal, which takes keyboard input.
    pub background: bool,
    /// A terminal the user opened: their own shell, which agents can't see
    /// unless it's `shared`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub terminal: bool,
    /// A terminal the user shared with the thread's agents: they can read
    /// it, and type into it with the user's approval for each line.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shared: bool,
    /// Who opened this terminal, on a shared host: their member id; `None`
    /// for the host's own user. Nobody else in the project hears of it
    /// (docs/multiplayer/protocol.md §4.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub opened_by: Option<MemberId>,
    /// What runs in a terminal's shell right now, by program name (`vim`,
    /// `npm`); `None` while it waits at its prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub foreground: Option<String>,
    /// The shell's pid, which is also its process group.
    pub pid: Option<u32>,
    pub started_at: Millis,
    pub ended_at: Option<Millis>,
    pub status: ProcessStatus,
    /// Local ports it announced, e.g. 5173 from `http://localhost:5173/`.
    pub ports: Vec<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum ProcessStatus {
    Running,
    Exited {
        code: i32,
    },
    /// Stopped by the user, an agent or Muon, or ended by a signal.
    Killed,
    TimedOut,
}

/// What a process printed (stdout and stderr together), for opening its view.
/// Long output keeps its start and its latest part.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProcessLog {
    pub head: String,
    /// Empty unless bytes were omitted between `head` and `tail`.
    pub tail: String,
    pub omitted: u64,
    /// Byte offset just past the last byte included; live `ProcessOutput`
    /// continues from here.
    pub end: u64,
}

// ---- Participants and external agents (docs/external-agents.md) ------------

/// Someone in a thread besides the user: the thread's agent (implicit), an
/// external agent, or (later) another Muon user.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    pub id: String,
    pub kind: ParticipantKind,
    pub name: String,
    /// `lucide:<name>` or a small `data:` URL.
    pub icon: Option<String>,
    /// `#rgb` or `#rrggbb`, as the agent declares; the UI picks one when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub color: Option<String>,
    /// Where its messages come from, e.g. the agent's host.
    pub source: String,
    pub extension_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ParticipantKind {
    Agent,
    External,
    User,
}

/// What an external agent is sent when mentioned.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ShareMode {
    /// The whole visible conversation.
    #[default]
    Full,
    /// Only what happened since its last reply in the thread.
    SinceLastMention,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ExternalReplyStatus {
    Done,
    /// It answered with a question; mentioning it again continues its task.
    InputRequired,
    Failed,
    Cancelled,
    /// Muon closed while it was replying.
    Interrupted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ExternalAuthStatus {
    /// It needs no credentials.
    None,
    Ready,
    /// A token or environment variable it needs isn't set.
    Missing,
}

/// An external agent the user can mention, for the composer and Settings.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ExternalAgentSummary {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    /// `#rgb` or `#rrggbb`, as declared.
    pub color: Option<String>,
    pub description: String,
    /// The host conversations are sent to.
    pub source: String,
    pub url: String,
    pub share: ShareMode,
    pub extension_id: Option<String>,
    pub auth: ExternalAuthStatus,
    /// Its auth is a secret saved in Settings (none given inline).
    pub takes_token: bool,
    /// What that secret is, e.g. "API key (X-Api-Key header)".
    #[serde(default)]
    pub credential: Option<String>,
    /// May it be sent files, in the project asked about.
    pub files: ExternalFilePolicy,
    /// May the thread's agent ask it on its own, in the project asked about.
    pub agent_initiated: AgentContactPolicy,
    /// Off when listed in `externalAgents.disabled`: it can't be mentioned.
    pub enabled: bool,
    /// The `~/.muon/agents` file that declares it; `None` for an extension's.
    pub file: Option<String>,
    /// Its Agent Card as last read; `None` until Muon has read it.
    #[serde(default)]
    pub card: Option<AgentCardInfo>,
}

// ---- Agent cards (docs/external-agents.md §10) -------------------------------

/// What an agent's card says, as Muon read it and what it makes of it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentCardInfo {
    pub card_url: String,
    pub name: String,
    pub description: String,
    pub version: String,
    pub provider: Option<AgentProviderInfo>,
    pub documentation_url: Option<String>,
    pub icon_url: Option<String>,
    /// The interface Muon talks to; `None` when it offers none Muon speaks.
    pub endpoint: Option<AgentInterfaceInfo>,
    /// Every interface it declares, preferred first.
    pub interfaces: Vec<AgentInterfaceInfo>,
    pub streaming: bool,
    pub push_notifications: bool,
    pub extended_card: ExtendedCardState,
    /// A2A extensions it declares, by URI, and whether it requires them.
    pub extensions: Vec<AgentExtensionInfo>,
    /// What it takes and returns (media types), its skills' own included.
    pub input_modes: Vec<String>,
    pub output_modes: Vec<String>,
    pub skills: Vec<AgentSkillInfo>,
    pub auth: CardAuth,
    pub signature: CardSignature,
    /// Where it falls short of the spec, by field.
    pub problems: Vec<CardProblem>,
    /// What Muon makes of it: unsupported transports, auth it can't do, …
    pub notes: Vec<String>,
    /// When it was read (ms since the epoch).
    pub fetched_at: u64,
    /// Why this is an older copy: the last read failed (e.g. offline).
    pub stale: Option<String>,
    /// The endpoint the card now names, when it moved off the origin the
    /// user agreed to; Muon sends nothing there until the user accepts it.
    #[serde(default)]
    pub moved_endpoint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentProviderInfo {
    pub organization: String,
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentInterfaceInfo {
    pub url: String,
    pub binding: String,
    pub protocol_version: String,
    pub tenant: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentExtensionInfo {
    pub uri: String,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentSkillInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub tags: Vec<String>,
    pub examples: Vec<String>,
    pub input_modes: Vec<String>,
    pub output_modes: Vec<String>,
}

/// The credential a card asks for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CardAuth {
    /// "an API key in the X-Api-Key header"; `None` when it needs none.
    pub needs: Option<String>,
    /// Muon can send it.
    pub supported: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ExtendedCardState {
    /// It has none.
    #[default]
    None,
    /// It has one for signed-in clients, and Muon has no credentials yet.
    NeedsCredentials,
    Fetched,
    Failed,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum SignatureState {
    #[default]
    Unsigned,
    Verified,
    /// Signed, but Muon couldn't check it (no key, an algorithm it lacks, …).
    Unverified,
    /// Signed, and the signature doesn't match the card.
    Invalid,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CardSignature {
    pub state: SignatureState,
    /// Which key, or what's missing.
    pub detail: Option<String>,
}

/// A card field that breaks the spec. Fatal ones keep Muon from using it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CardProblem {
    /// e.g. `skills[2].tags`; empty for the card as a whole.
    pub path: String,
    pub message: String,
    pub fatal: bool,
}

/// An agent found from a URL, before it's added (`discover_external_agent`).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredAgent {
    /// An id for `~/.muon/agents/<id>.json`, free to use.
    pub suggested_id: String,
    pub card: AgentCardInfo,
    /// The agent already added with this card, if any.
    pub existing: Option<String>,
}

// ---- Files and external agents (docs/external-agents.md §8) -----------------

/// Whether an external agent may be sent files from a thread.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum FileAccess {
    /// Ask each time, except for files an "Always allow" glob covers.
    #[default]
    Ask,
    /// Send files matching the agent's globs without asking; ask for the rest.
    AllowReads,
    /// Never send files.
    Never,
}

/// An agent's file access in one project: what its declaration says, the
/// user's own rule (which wins), and the result.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ExternalFilePolicy {
    pub access: FileAccess,
    /// The globs sent without asking.
    pub globs: Vec<String>,
    pub declared_access: FileAccess,
    pub declared_globs: Vec<String>,
    /// Set by the user for this project; `None` follows the declaration.
    pub user_access: Option<FileAccess>,
    /// "Always allow" globs the user saved for this project.
    pub user_globs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FileShareRequest {
    pub id: String,
    pub participant_id: String,
    /// What it asks about, in order.
    pub files: Vec<FileShareEntry>,
    /// Requested paths that won't be sent whatever the answer, and why.
    pub skipped: Vec<SkippedFile>,
    pub by: FileRequester,
    /// The agent's reason, when it asked.
    pub reason: Option<String>,
    /// The glob "Always allow" offers; `None` when only secrets are asked about.
    pub suggested_glob: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct FileShareEntry {
    /// Worktree-relative, or an `artifact:` path.
    pub path: String,
    pub bytes: u64,
    /// Looks like a secret or key file: sent only with `allowWithSecrets`.
    pub secret: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum FileRequester {
    /// Paths the user wrote or attached.
    User,
    /// The agent asked (A2A input-required with a `muonFileRequest`).
    Agent,
    /// The thread's agent named them in `ask_external_agent`.
    ThreadAgent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum FileShareDecision {
    /// The files that aren't secrets, this time.
    AllowOnce,
    /// Those, and save a glob so matching files go without asking.
    AllowAlways,
    /// Every file listed, secrets included, this time only.
    AllowWithSecrets,
    Deny,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SharedFile {
    pub path: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SkippedFile {
    /// A path, or a pattern that matched nothing.
    pub path: String,
    /// Short and plain, e.g. "over 2 MB", "you declined".
    pub reason: String,
}

/// A file an external agent sent, saved with the thread's artifacts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ReceivedFile {
    /// `artifact:external/<agent>/<name>`.
    pub path: String,
    pub bytes: u64,
}

// ---- Agents asking external agents (docs/external-agents.md §9) -------------

/// Whether the thread's agent may ask an external agent on its own, with
/// `ask_external_agent`. Separate from the user's @mentions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum AgentContact {
    /// A card asks the user before each call.
    #[default]
    Ask,
    /// Calls go without asking (once the agent is in the thread).
    Allow,
    /// It's never offered to the agent.
    Never,
}

/// An agent's `agentInitiated` setting in one project: its declaration, the
/// user's choice (which wins), and the result.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentContactPolicy {
    pub contact: AgentContact,
    pub declared: AgentContact,
    pub user: Option<AgentContact>,
}

/// Who started an exchange with an external agent, when it wasn't the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Initiator {
    Agent,
}

/// What an agent asked an external agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentQuestion {
    /// The thread, or the subagent that asked.
    pub agent_id: AgentId,
    pub text: String,
    /// False when only this message was sent, without the conversation.
    pub shares_thread: bool,
}

/// The card shown before an agent asks an external agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ExternalAskRequest {
    pub participant_id: String,
    pub name: String,
    pub icon: Option<String>,
    pub source: String,
    /// Which agent asks: the thread's, or a subagent (by its title).
    pub asked_by: AgentId,
    pub asked_by_name: Option<String>,
    pub message: String,
    pub shares_thread: bool,
    pub files: Vec<String>,
    /// Not in the thread yet: allowing also shares the thread with it.
    pub joins: bool,
}

// ---- Scheduled threads (docs/scheduled-threads.md) ------------------------

/// A thread that waits for its trigger before it runs its prompt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    /// What the thread is asked to do once it starts.
    pub prompt: String,
    /// It starts once every condition holds.
    pub trigger: Vec<ScheduleCondition>,
    pub state: ScheduleState,
    /// Why it waits for the user, while `state` is `blocked`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub blocked_reason: Option<String>,
    /// What its worktree is planned to start from; decided again when it fires.
    pub base: ScheduleBase,
    /// The thread whose agent scheduled it; `None` when the user did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub scheduled_by: Option<AgentId>,
    /// Whose account runs it, in a shared project: whoever created,
    /// confirmed or last changed it (docs/multiplayer/protocol.md §9.9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub payer: Option<MemberId>,
    /// The recurring schedule that started this thread as one of its runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub recurring: Option<RecurringOrigin>,
}

/// Which recurring schedule a thread is a run of, as it was named then.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecurringOrigin {
    pub schedule_id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ScheduleCondition {
    /// Other threads, with their subagents, are done: idle after a turn, or moved to Done.
    AfterThreads {
        thread_ids: Vec<AgentId>,
        when: WaitFor,
    },
    /// A moment (ms since the epoch), picked in the user's local time.
    At { time: Millis },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum WaitFor {
    AllDone,
    AnyDone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum ScheduleState {
    Waiting,
    /// A dependency failed or was stopped: waits for the user.
    Blocked,
    Fired,
}

/// What a scheduled thread's worktree starts from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleBase {
    /// The one dependency whose unmerged branch it builds on; `None`: the
    /// project's checkout as it is when it fires.
    pub thread_id: Option<AgentId>,
    /// That branch, or the project's current branch; `None` outside git.
    pub branch: Option<String>,
}

/// An agent's `schedule_thread` call, waiting for the user to confirm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleProposal {
    pub id: String,
    pub title: String,
    pub prompt: String,
    pub trigger: Vec<ScheduleCondition>,
    pub base: ScheduleBase,
    /// Work that repeats: confirming creates a recurring schedule, and
    /// `trigger` is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub recurring: Option<RecurringPlan>,
}

/// How an agent's proposed recurring schedule repeats.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecurringPlan {
    pub recurrence: Recurrence,
    pub time_zone: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub base: Option<String>,
    pub fetch_first: bool,
    /// Its first run, if confirmed now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub next_run: Option<Millis>,
}

/// A new scheduled thread, from the composer.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleRequest {
    pub prompt: String,
    pub trigger: Vec<ScheduleCondition>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub title: Option<String>,
    pub options: AgentOptions,
}

/// Changes to a schedule or a proposal; absent fields stay as they are.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct ScheduleEdit {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub trigger: Option<Vec<ScheduleCondition>>,
}

/// A message for the user once its trigger is met, set by a thread's agent.
/// The scheduler notifies the user and starts nothing (docs/scheduled-threads.md §8).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    pub id: String,
    pub message: String,
    /// It fires once every condition holds, by the same rules as a scheduled thread.
    pub trigger: Vec<ScheduleCondition>,
    /// `waiting` or `blocked`; one that fired is gone.
    pub state: ScheduleState,
    /// Why it waits for the user, while `state` is `blocked`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub blocked_reason: Option<String>,
    /// Whose turn set it, in a shared project: the one person it notifies
    /// (docs/multiplayer/protocol.md §9.9). `None` outside shared projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub set_by: Option<MemberId>,
}

// ---- Recurring schedules (docs/scheduled-threads.md §9) -------------------

/// A template that starts a new thread in its project each time it comes
/// round: "every Monday at 9:00, update the dependencies".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecurringSchedule {
    pub id: String,
    pub project_id: ProjectId,
    pub title: String,
    pub prompt: String,
    pub recurrence: Recurrence,
    /// The IANA time zone its times are read in, e.g. `Europe/Berlin`:
    /// its author's, wherever it fires.
    pub time_zone: String,
    /// The branch or ref each run's worktree starts from, e.g. `origin/main`;
    /// `None` for the project's main branch as it is then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub base: Option<String>,
    /// Run `git fetch` before each run, which updates only remote-tracking branches.
    #[serde(default)]
    pub fetch_first: bool,
    pub options: AgentOptions,
    /// The sidebar folder its runs go in; `None` for the top level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub folder_id: Option<String>,
    pub enabled: bool,
    /// Whose account runs it, in a shared project: whoever created or last
    /// changed it (docs/multiplayer/protocol.md §9.9).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub payer: Option<MemberId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub last_run: Option<RecurringRun>,
    /// When it runs next; `None` while it's off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub next_run: Option<Millis>,
    /// The runner it lives and fires on; `None` for this machine. Set by
    /// the desktop's hub, never by an engine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub runner: Option<RunnerId>,
    pub created_at: Millis,
}

/// When a recurring schedule comes round. Times of day are in its time zone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Recurrence {
    Daily {
        at: TimeOfDay,
    },
    /// On each of `days`: 0 is Sunday, 6 Saturday.
    Weekly {
        days: Vec<u8>,
        at: TimeOfDay,
    },
    /// Every `hours` hours of real time from `from` (ms since the epoch).
    EveryHours {
        hours: u32,
        from: Millis,
    },
    /// On `day` (1–31) of each month; the last day in a month that's shorter.
    Monthly {
        day: u8,
        at: TimeOfDay,
    },
    /// A 5-field cron expression: minute, hour, day of month, month, day of week.
    Cron {
        expression: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TimeOfDay {
    pub hour: u8,
    pub minute: u8,
}

/// How a recurring schedule's last run went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RecurringRun {
    /// It started `thread_id`, for the run due at `due`.
    Started { due: Millis, thread_id: AgentId },
    /// Muon was closed or asleep at `due` for longer than the grace window.
    Missed { due: Millis },
    /// It couldn't start, e.g. the fetch or the base failed.
    Failed { due: Millis, error: String },
}

/// A new recurring schedule, or the whole of an edited one.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RecurringRequest {
    pub title: String,
    pub prompt: String,
    pub recurrence: Recurrence,
    /// `None` for the engine's own time zone.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub time_zone: Option<String>,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub base: Option<String>,
    #[serde(default)]
    pub fetch_first: bool,
    pub options: AgentOptions,
    #[serde(default)]
    #[ts(optional = nullable)]
    pub folder_id: Option<String>,
}

/// What the running engine was built from (`engine_info`). The UI compares `protocol` with the
/// fingerprint it was served with to notice an engine older than itself.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct EngineInfo {
    /// The protocol fingerprint (`muon_core::build_info::PROTOCOL`).
    pub protocol: String,
    /// The package version, plus `+<short commit>` from a git checkout.
    pub version: String,
    /// `restart_app` can bring up a rebuilt engine: only under `pnpm dev:steady`'s launcher.
    pub can_restart: bool,
}

// ---- Layouts ---------------------------------------------------------------

/// A dock arrangement, independent of dockview (docs/schemas/layout-spec.schema.json). Threads
/// always sit in the left sidebar; the UI skips panel kinds it doesn't know.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LayoutSpec {
    /// Views in the sidebar after Threads, which is always there and first.
    #[serde(default)]
    pub sidebar: Vec<PanelRef>,
    /// Everything right of the sidebar.
    pub main: LayoutNode,
}

/// A split of the space, or one dock group.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(untagged)]
pub enum LayoutNode {
    Split(LayoutSplit),
    Group(LayoutGroup),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LayoutSplit {
    /// `row`: children side by side, left to right. `column`: stacked, top to bottom.
    pub split: SplitDirection,
    pub children: Vec<LayoutNode>,
    /// The fraction of its parent's space, between 0 and 1. Unsized siblings share the rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub size: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum SplitDirection {
    Row,
    Column,
}

/// One dock group: its panels as tabs, the first in front.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct LayoutGroup {
    pub panels: Vec<PanelRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub size: Option<f64>,
}

/// A panel in a layout: a panel kind, or a small object for kinds that take a parameter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(untagged, deny_unknown_fields)]
pub enum PanelRef {
    /// A panel kind, e.g. `changes` or `terminal`. `thread` is the thread in focus; each
    /// further `thread` is the next most recent thread of the project, or a new thread.
    Kind(String),
    /// The in-app browser at a URL.
    Browser { browser: String },
    /// A specific thread.
    Thread { thread: AgentId },
    /// An extension's panel, `<extensionId>/<panelId>`.
    Extension { extension: String },
}

/// What a contributed layout profile looks like, for the UI.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LayoutProfileContribution {
    /// `<extensionId>/<profileId>`.
    pub id: String,
    pub extension_id: String,
    pub title: String,
    /// One line on what it changes, e.g. "Browser beside the thread, Changes behind it".
    pub description: String,
    pub spec: LayoutSpec,
    /// Files that mark a project the profile suits; any one of them is enough.
    pub detect_files: Vec<String>,
}

/// A layout an agent suggested, a contributed profile or its own spec; or
/// one a person shared, always as a spec.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LayoutSuggestion {
    /// Unique: the id of the tool call that made it, or of the share.
    pub id: String,
    /// A [`LayoutProfileContribution`] id, when it named one.
    pub profile: Option<String>,
    /// Its own arrangement, when it named no profile.
    pub spec: Option<LayoutSpec>,
    /// The profile's title, or the name given to the spec.
    pub title: String,
    /// Why, in one short sentence; empty for a person's.
    pub reason: String,
}

// ---- Shared projects (docs/multiplayer/) -----------------------------------

/// An invite's id: `i_` and 16 base32 characters.
pub type InviteId = String;

/// What a person may do in one shared project (docs/multiplayer/protocol.md
/// §4.1). Ordered: each role includes everything the ones before it can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    /// Sees threads, transcripts, diffs, files and who's here.
    Viewer,
    /// Also comments.
    Commenter,
    /// Also starts threads, sends messages and runs their own turns.
    Collaborator,
    /// Also answers permission prompts, commits and merges.
    Approver,
    /// Also invites people, changes roles and sets the project's policy.
    Admin,
    /// The host's operator: everything, on every project. Never invited.
    Owner,
}

/// A member as others see them, with their role in the project at hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MemberInfo {
    pub id: MemberId,
    /// What the inviter called them; shown first (§2.2).
    pub label: String,
    /// What they call themselves.
    pub name: String,
    /// Index into the UI's person palette, derived by the host from `id`.
    pub color: u8,
    pub role: Role,
    /// Their picture, by the SHA-256 of its bytes (hex); `readAvatar` fetches
    /// it. Absent when they have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub avatar: Option<String>,
}

/// A person's note on part of a thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: String,
    pub target: CommentTarget,
    pub text: String,
}

/// What a comment is attached to. Told apart by their fields: `{ path }`,
/// `{ toolCallId }` or `{ turn }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum CommentTarget {
    /// A file, or one of its lines; in a turn's version when `turn` is set.
    File {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        line: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        turn: Option<u32>,
    },
    ToolCall {
        tool_call_id: String,
    },
    Turn {
        turn: u32,
    },
}

/// Why a turn in `members` mode paused (§9.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum PauseReason {
    /// The loop owner's Muon stayed away longer than the lease lasts.
    LoopGone,
    /// The loop owner's own spending limit was reached.
    Budget,
    /// The loop owner left the project.
    Left,
}

/// Why a host offers a device a turn (§9.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum TurnOfferReason {
    /// A message its person just sent.
    Message,
    /// A schedule its person pays for fired.
    Schedule,
    /// Its person's queued message came up.
    Queued,
}

/// One project item a shared host recorded, in the host's order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProjectEnvelope {
    /// Monotonic across the host's project items.
    pub seq: u64,
    pub project_id: ProjectId,
    pub at: Millis,
    /// Who did it; absent for what the host did on its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub by: Option<MemberId>,
    pub event: ProjectEvent,
}

/// What happened to a shared project as a whole (§12.5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ProjectEvent {
    Shared {
        name: String,
        policy: ProjectPolicy,
    },
    Unshared,
    /// An admin admitted someone, with the role their invite granted.
    MemberJoined {
        member: MemberInfo,
        /// The invite they redeemed; absent for the owner.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        invite: Option<InviteId>,
    },
    MemberLeft {
        member: MemberId,
    },
    MemberRemoved {
        member: MemberId,
    },
    RoleChanged {
        member: MemberId,
        role: Role,
    },
    DeviceAdded {
        member: MemberId,
        device: DeviceId,
    },
    DeviceRevoked {
        member: MemberId,
        device: DeviceId,
    },
    /// Sent to admins only.
    InviteCreated {
        invite: InviteSummary,
    },
    /// Sent to admins only.
    InviteRevoked {
        invite: InviteId,
    },
    /// The whole policy, after an admin changed it.
    PolicyChanged {
        policy: ProjectPolicy,
    },
    /// The host's operator renamed it; members' clients treat it as a suggestion (§2.6).
    HostRenamed {
        name: String,
    },
    /// A member set or removed their picture: its hash, absent once removed.
    AvatarChanged {
        member: MemberId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        avatar: Option<String>,
    },
    /// The project's sidebar folders, whole, after they changed. Which
    /// folder each thread is in is the thread's own `movedToFolder`.
    FoldersChanged {
        folders: Vec<ThreadFolder>,
    },
    /// The project's recurring schedules, whole, after they changed.
    RecurringSchedulesChanged {
        schedules: Vec<RecurringSchedule>,
    },
}

/// An invite's terms, as admins see them (§2.3). Never its secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct InviteSummary {
    pub id: InviteId,
    pub role: Role,
    pub label: String,
    pub expires: Millis,
    /// How many people may redeem it.
    pub uses: u32,
    pub admit: AdmitMode,
    /// Set when it adds a device to an existing member (§2.7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub member: Option<MemberId>,
}

/// How someone who redeemed an invite gets in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum AdmitMode {
    /// They wait until an admin compares the verification code and admits
    /// them. The only mode in Chamber 0.1.
    #[default]
    Confirm,
}

/// A shared project's policy (§4.5): shared state on the host, set by
/// admins and recorded as `policyChanged`. Missing fields take their defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectPolicy {
    /// Where the model is called from, and whose keys pay (§9.1).
    pub turns: TurnMode,
    /// In `members` mode, what a schedule does when it fires while its payer is offline.
    pub away_runs: AwayRuns,
    /// The loosest permission mode a turn with input from someone other
    /// than the owner may run in (§8.5).
    pub floor: PermissionMode,
    /// Whether an approver may answer prompts their own turns raised. The
    /// owner's own turns are exempt.
    pub self_approve: bool,
    /// The highest role admins may invite.
    pub invite_max_role: Role,
    pub budgets: Budgets,
    /// Whether members' clients keep a copy of the project's stream for offline reading.
    pub keep_copies: bool,
    /// The lowest role that may fetch a thread's branch to their own machine.
    pub allow_git_fetch: Role,
    /// Who may use terminals: the owner, or admins on sandboxed hosts.
    pub shell: Role,
    /// Listed for the members of the host, who may ask to join it
    /// (`listJoinable`): its name and description, never its contents.
    pub discoverable: bool,
    /// One line on what the project is, where it's listed.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
}

impl Default for ProjectPolicy {
    /// The safe choices, with turns on each person's account: a desktop's
    /// default. Runners and hosted servers share in `host` mode.
    fn default() -> Self {
        Self {
            turns: TurnMode::Members,
            away_runs: AwayRuns::Wait,
            floor: PermissionMode::AutoEdit,
            self_approve: false,
            invite_max_role: Role::Approver,
            budgets: Budgets::default(),
            keep_copies: false,
            allow_git_fetch: Role::Collaborator,
            shell: Role::Owner,
            discoverable: false,
            description: None,
        }
    }
}

/// Where a shared project's turns call the model from (§9.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum TurnMode {
    /// From the Muon of the person whose turn it is, on their keys. Tools
    /// still run on the host.
    #[default]
    Members,
    /// From the host, on its keys, under budgets.
    Host,
}

/// What a `members`-mode schedule does when it fires while its payer is offline (§9.9).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum AwayRuns {
    /// Wait up to 12 hours for them, then record the run as missed.
    #[default]
    Wait,
    /// Run it on the host's keys, under `budgets`, counted towards the payer.
    Host,
}

/// Limits on what the host's keys pay for, in US dollars (§9.11).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct Budgets {
    /// Each member's daily limit; absent: no limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub member_daily: Option<f64>,
    /// The whole project's monthly limit; absent: no limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project_monthly: Option<f64>,
    /// Particular members' own limits, and in `members` mode the people
    /// whose turns the host's keys pay for (plan.md §6, question 12; M2).
    pub members: BTreeMap<MemberId, MemberBudget>,
}

/// One member's budget on the host's keys.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
pub struct MemberBudget {
    /// Their daily limit, in place of `memberDaily`.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub daily: Option<f64>,
    /// In a `members`-mode project, their turns run on the host's keys, as
    /// in `host` mode: the owner's "Uses my keys" for someone without a
    /// provider (M2).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub uses_host_keys: bool,
}

/// A way to share, picked in one go in the share dialog
/// (`contributes.sharingPresets`, docs/multiplayer/teams.md). Only values
/// the dialog itself offers are allowed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SharingPreset {
    /// `<extensionId>/<presetId>`.
    pub id: String,
    pub extension_id: String,
    pub title: String,
    /// One line on who it's for and what they can do.
    pub description: String,
    /// The invite's role.
    pub role: Role,
    /// How long the invite lasts, in milliseconds.
    pub expires_in: u64,
    /// How many people can use the invite.
    pub uses: u32,
    /// For a project shared for the first time: whose keys pay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub turns: Option<TurnMode>,
    /// For a project shared for the first time: the loosest permission
    /// mode with others' input (`ask` or `autoEdit`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub floor: Option<PermissionMode>,
    /// For a project whose turns use this Mac's keys: each person's daily
    /// budget, in US dollars.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub daily_budget: Option<f64>,
}

/// An organization's team profile (`contributes.teams`): its relays, the
/// servers people can join, and its defaults for sharing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TeamInfo {
    /// `<extensionId>/<teamId>`.
    pub id: String,
    pub extension_id: String,
    pub name: String,
    /// Relay addresses (`wss://…`), added to the ones in `multiplayer.relays`.
    pub relays: Vec<String>,
    pub servers: Vec<TeamServer>,
    /// [`SharingPreset`] ids, shown first in the share dialog.
    pub presets: Vec<String>,
    pub policy: TeamPolicy,
    /// The company's identity provider, for signing in to the team's
    /// servers without invites (docs/multiplayer/sso.md §4.2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub sso: Option<TeamSso>,
}

/// A team's company sign-in: the provider people sign in with, as the
/// team's servers expect. Nothing in it is secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TeamSso {
    /// The provider's issuer URL, as its discovery document says it.
    pub issuer: String,
    pub client_id: String,
    /// Scopes beyond `openid email profile`.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// Extra parameters for the provider's sign-in page, such as Google's `hd`.
    #[serde(default)]
    pub params: BTreeMap<String, String>,
    /// A fixed port for the browser to come back to, else any free one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub redirect_port: Option<u16>,
}

/// A host an organization runs, such as a build server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TeamServer {
    pub name: String,
    /// Its Chamber address, e.g. `wss://muon.acme.dev/chamber`.
    pub url: String,
    /// Its Ed25519 public key, base64url without padding: the key the
    /// connection must present.
    pub host_key: String,
}

/// A team's defaults for newly shared projects; what it leaves out comes
/// from the `multiplayer.*` settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TeamPolicy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub turns: Option<TurnMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub floor: Option<PermissionMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub daily_budget: Option<f64>,
}

/// Defaults for setting up a runner (`contributes.runnerProfiles`,
/// docs/remote-runners.md §15): `muon-runner up --profile <id>` applies one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RunnerProfile {
    /// `<extensionId>/<profileId>`.
    pub id: String,
    pub extension_id: String,
    pub title: String,
    pub description: String,
    /// The folder whose git repositories the runner serves, e.g. `~/projects`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub projects: Option<String>,
    /// Whose keys pay for its shared projects' turns.
    pub turns: TurnMode,
    /// In `host` mode, each person's daily budget in US dollars.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub daily_budget: Option<f64>,
    /// The runner runs in a container or VM used for nothing else, so
    /// admins may use terminals there (protocol §4.1, `shell`).
    pub sandbox: bool,
    /// Its projects are listed for the runner's members, who may ask to
    /// join them (`discoverable`, protocol §12.6 `listJoinable`).
    pub listed: bool,
    /// The providers whose keys the runner should hold, e.g. `anthropic`.
    pub providers: Vec<String>,
    /// Relay addresses the runner registers with, after its own.
    pub relays: Vec<String>,
    /// The [`SharingPreset`] its projects are shared and invited with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub sharing_preset: Option<String>,
}

/// One device's presence on a shared host (§7). Live only, never recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PresenceEntry {
    pub member: MemberId,
    pub device: DeviceId,
    /// What they're looking at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub view: Option<PresencePlace>,
    /// Where their cursor or selection is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub focus: Option<PresencePlace>,
    /// The thread whose composer they're typing in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub typing: Option<AgentId>,
    pub at: Millis,
}

/// A place in a shared project someone is looking at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct PresencePlace {
    pub kind: PresenceKind,
    /// The shared project it's in. The host sets it from the thread when
    /// there is one, so clients can tell which project people are in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project: Option<ProjectId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub thread: Option<AgentId>,
    /// A file's project-relative path, or a browser page's URL path (no query).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub path: Option<String>,
    /// `[startLine, startColumn, endLine, endColumn]` ranges, 1-based.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selection: Vec<[u32; 4]>,
    /// Where a transcript is scrolled to: the time of the row at the middle
    /// of the view (its event's `at`), which every device has alike. In a
    /// `focus`, whose `thread` is the agent the transcript is of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub item_at: Option<Millis>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum PresenceKind {
    Project,
    Thread,
    File,
    Diff,
    Page,
}

// ---- Joining and running shared projects, on a member's desktop -----------

/// Your profile for shared projects (Settings → Multiplayer): the picture
/// people see beside your name, kept in `~/.muon/profile/`. Your name is the
/// `multiplayer.name` setting.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    /// The picture's hash, as hosts are sent it; none without a picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub picture: Option<String>,
}

/// What an invite says, for the join sheet (docs/multiplayer/ux.md §4). A
/// link carries the terms, signed by the host; a code carries none of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct InvitePreview {
    /// A typed code: the host's key couldn't be checked in advance, and the
    /// person also gives the address.
    pub by_code: bool,
    /// The terms below are absent for a code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub project_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub host_name: Option<String>,
    /// The host key's fingerprint, eight groups of four (protocol §2.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fingerprint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub role: Option<Role>,
    /// The inviter's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub inviter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub expires: Option<Millis>,
    /// Why it can't be used, when it can't.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub problem: Option<InviteProblem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum InviteProblem {
    /// Not an invite, or its terms were edited after the host signed them.
    Invalid,
    Expired,
}

/// A redeemed invite, waiting to be let in (protocol §2.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct JoinStatus {
    /// The shared host's runner on this desktop, once admitted.
    pub runner: RunnerId,
    /// The six-digit verification code to read to the inviter, as `482 913`.
    pub code: String,
    /// When the waiting room gives up.
    pub expires: Millis,
}

/// What a team server lists for this device (protocol §12.6 `listJoinable`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TeamDirectory {
    /// Whether this device is a member of the host. Until it is, the host
    /// lists nothing; it can ask to be let in, or redeem a team invite.
    pub member: bool,
    /// Whether it already asked and waits to be let in.
    pub waiting: bool,
    /// The projects listed for the team that this device isn't in.
    pub projects: Vec<JoinableProject>,
}

/// A project a host lists for its members to ask to join: what it is, and nothing of what's in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct JoinableProject {
    pub id: ProjectId,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
    /// The role a company sign-in rule gives here: opening it joins at
    /// once (docs/multiplayer/sso.md §5). Absent means asking an admin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub role: Option<Role>,
}

/// Who can reach this Mac when it shares a project, as the share dialog's
/// first-share check found it (docs/multiplayer/ux.md §3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Reachability {
    /// This Mac's address on Tailscale, when it's on a tailnet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tailscale: Option<String>,
    /// Each relay this Mac would register with, and whether it took a registration.
    pub relays: Vec<RelayCheck>,
    /// Whether people on the same network can connect directly: this Mac
    /// has a local network address and `multiplayer.lan` is on, or
    /// `multiplayer.listen` is open beyond this Mac.
    pub local_network: bool,
}

/// One relay, tried with a registration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RelayCheck {
    /// `wss://relay.example.org`
    pub url: String,
    pub reachable: bool,
}

/// A new invite (protocol §12.6 `createInvite`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CreatedInvite {
    /// `muon://join#c1.…`
    pub link: String,
    /// `7KQ4-XM2P-9DRT-Q3VB`, for reading out with the address.
    pub code: String,
    pub invite: InviteSummary,
}

/// One person in a shared project, for the members panel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MemberEntry {
    #[serde(flatten)]
    pub member: MemberInfo,
    /// Has a device connected now.
    #[serde(default)]
    pub online: bool,
    /// Their devices; listed for admins only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub devices: Vec<DeviceId>,
}

// ---- Git panel ------------------------------------------------------------

/// Which group a branch is listed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum GitBranchKind {
    Local,
    Remote,
    /// A thread's own `muon/` branch.
    Thread,
}

/// One commit, as the Git panel lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GitCommit {
    pub sha: String,
    pub subject: String,
    pub author: String,
    /// When it was committed.
    pub at: Millis,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GitBranch {
    /// `main`, `origin/main`, `muon/fix-login-ab12`.
    pub name: String,
    pub kind: GitBranchKind,
    /// Its newest commit.
    pub head: GitCommit,
    /// Commits it has that the default branch doesn't. Absent for the
    /// default branch itself, without a default branch, or on a git too old
    /// to count them for many branches at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub ahead: Option<u32>,
    /// Commits the default branch has that it doesn't; absent as `ahead` is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub behind: Option<u32>,
    /// Local and thread branches: the remote branch it tracks, `origin/feature/x`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub upstream: Option<String>,
    /// Thread branches: the thread working on it, while Muon knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub thread_id: Option<AgentId>,
}

/// The user's own checkout of a project. Muon only reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GitCheckout {
    /// Absent on a detached HEAD.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub branch: Option<String>,
    /// Files with uncommitted changes, untracked ones included.
    pub changed: u32,
}

/// A project's branches (`git_branches`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GitBranches {
    /// What branches are compared against: `main`, or `origin/main` when
    /// there's no local one. Absent when the project has neither.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub default_branch: Option<String>,
    pub checkout: GitCheckout,
    pub branches: Vec<GitBranch>,
}

/// A thread's own branch against the branch its work merges into: what's
/// unmerged, what it's missing, and whether merging would conflict. Counts
/// only, never a diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct MergeState {
    /// The branch the project's checkout is on, which a merge goes into: `main`.
    pub target: String,
    /// The thread branch's newest commit.
    pub head: String,
    /// Commits on the thread's branch that `target` doesn't have.
    pub ahead: u32,
    /// Commits on `target` that the thread's branch doesn't have. Always 0
    /// for a thread in Done, where nothing is brought in.
    pub behind: u32,
    /// The thread's worktree has changes that aren't committed.
    pub uncommitted: bool,
    /// Files merging into `target` would conflict in. Absent when git is
    /// too old to tell without merging (before 2.38).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub conflicts: Option<u32>,
}

/// What Merge or Update did (`mergeThread`, `updateThread`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum MergeOutcome {
    /// Merged (a remote runner's thread, which Muon merges itself), or
    /// nothing to bring in; `head` is the branch's commit now.
    Done { head: String },
    /// The thread's agent was asked to do it; Merge then waits for its turn
    /// to end (`MergeRequested`).
    Asked,
}

/// How a merge request ended (`MergeRequestEnded`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum MergeRequestEnd {
    /// The branch is on the target: the agent merged it. `head` is the
    /// target's commit.
    Merged { head: String },
    /// The agent's turn ended without the branch on the target. What's in
    /// the way is in the thread's latest `MergeState`, and here: what the
    /// agent said is left (`not_ready`), or else why it isn't merged
    /// (`error`).
    Left {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        not_ready: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        error: Option<String>,
    },
    /// Dropped before the turn ended well; nothing was merged.
    Dropped { reason: MergeDropped },
}

/// Why a pending merge was dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum MergeDropped {
    /// The user clicked Cancel.
    Cancelled,
    /// Someone sent the thread a message before the turn ended.
    NewMessage,
    /// The agent stopped, failed, or was cut off when Muon closed.
    Stopped,
}

/// One page of a branch's history, newest first (`git_log`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GitLog {
    pub commits: Vec<GitCommit>,
    /// Older commits follow; ask again with `skip` past these.
    pub more: bool,
}

/// What one commit changed (`git_commit_files`).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GitCommitFiles {
    pub commit: GitCommit,
    /// Its first parent, which the files are compared with; absent for a
    /// first commit, whose files are all new.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub parent: Option<String>,
    pub files: Vec<ChangedFile>,
}

/// One branch against another, as a pull request would show it (`git_compare`).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GitComparison {
    /// The commits compared, resolved.
    pub base: String,
    pub head: String,
    /// Where `head` left `base`; the files are what `head` changed since.
    /// Absent for unrelated histories, which compare the two tips.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub merge_base: Option<String>,
    /// Commits `head` has that `base` doesn't, and the reverse.
    pub ahead: u32,
    pub behind: u32,
    pub files: Vec<ChangedFile>,
}

/// A named branch from a thread's work, for sharing or a pull request
/// (`create_branch`). It's never checked out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CreateBranch {
    pub name: String,
    /// Push it to `origin`, without making a local branch.
    pub push: bool,
    /// Also make a local branch at the thread's commit.
    pub local: bool,
    /// The user confirmed moving a branch of this name that this thread made before.
    #[serde(default)]
    pub move_existing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CreateBranchOutcome {
    Created {
        name: String,
        /// The thread's commit it points at.
        sha: String,
        /// The remote it was pushed to, `origin`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        pushed_to: Option<String>,
        /// A local branch was made (or moved).
        local: bool,
    },
    /// Nothing changed: a branch of this name exists there already.
    Exists {
        local: bool,
        remote: bool,
        /// Every one that exists was made from this thread, so it may be moved
        /// once the user confirms (`move_existing`). Otherwise pick another name.
        movable: bool,
    },
}
