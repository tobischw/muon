//! Tauri commands. Each is a thin call into the engine; errors become strings
//! for the UI. Keep in sync with src/lib/api.ts.

use muon_core::protocol::{
    AgentId, AgentOptions, ArtifactFile, AttachmentUpload, AutoGroupResult, ChangedFile,
    CodeHookRegistration, ExtensionAgentCall, ExtensionCommandOutput, ExtensionDetail,
    ExtensionList, ExtensionSummary, ExternalAgentSummary, FetchRequest, FetchResponse,
    FileVersions, HookOutput, InstallPlan, InstallRequest, MarketplaceDetail, MarketplaceQuery,
    MarketplaceRating, MarketplaceResults, MarketplaceSourceSummary, McpServerStatus, MessageMode,
    ModelInfo, NewProject, PermissionDecision, Preferences, ProcessInfo, ProcessLog, Project,
    ProjectContext, ProjectHookFileStatus, ProviderLimits, ProviderSummary, QuestionAnswer,
    SearchHit, SearchOptions, Settings, Snapshot, StorageOp, TaskOp, ThreadFolder, UiContributions,
};
use muon_core::{Engine, NewMessage, NewThread};
use tauri::{State, Wry};

type Result<T> = std::result::Result<T, String>;

fn ui_error(error: anyhow::Error) -> String {
    format!("{error:#}")
}

pub fn handler() -> impl Fn(tauri::ipc::Invoke<Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        crate::handshake::engine_info,
        crate::handshake::restart_app,
        list_projects,
        add_project,
        set_project_model,
        create_project,
        project_context,
        set_project_context,
        rebuild_project_context,
        update_project_context,
        snapshot,
        create_thread,
        send_message,
        cancel_queued_message,
        retry_turn,
        configure_agent,
        cancel_agent,
        archive_thread,
        delete_thread,
        list_processes,
        process_output,
        stop_process,
        write_process_input,
        pin_thread,
        rename_thread,
        folders,
        create_folder,
        rename_folder,
        move_folder,
        delete_folder,
        move_thread_to_folder,
        auto_group_threads,
        fork_thread,
        resolve_permission,
        answer_question,
        schedule_thread,
        update_schedule,
        cancel_schedule,
        run_now,
        resolve_schedule_proposal,
        submit_widget,
        edit_tasks,
        run_widget_command,
        dismiss_widget,
        list_changes,
        file_versions,
        turn_changes,
        turn_file_versions,
        discard_file_changes,
        list_files,
        read_file,
        search_code,
        read_asset,
        list_artifacts,
        delete_artifact,
        commit_thread,
        merge_thread,
        models,
        settings,
        set_defaults,
        preferences,
        set_preference,
        write_preferences_file,
        providers,
        set_provider_key,
        install_provider,
        remove_provider,
        reload_providers,
        providers_dir,
        provider_template,
        provider_limits,
        extensions,
        extension_detail,
        extension_contributions,
        extension_set_enabled,
        extension_uninstall,
        extension_reload,
        extension_set_safe_mode,
        extension_plan_install,
        extension_install,
        extension_check_updates,
        extension_run_command,
        extension_run_prompt,
        extension_apply_preset,
        mcp_servers,
        set_mcp_server_approval,
        setup_runtime,
        project_hooks,
        set_project_hooks_approval,
        extension_storage,
        extension_fetch,
        extension_shell,
        extension_write_file,
        extension_list_files,
        extension_read_file,
        extension_setting,
        extension_set_setting,
        extension_agents,
        extension_set_code_hooks,
        extension_hook_result,
        extensions_marketplaces,
        add_marketplace,
        remove_marketplace,
        set_marketplace_enabled,
        marketplace_search,
        marketplace_detail,
        rate_extension,
        my_rating,
        external_agents,
        remove_participant,
        set_external_agent_token,
        resolve_external_files,
        set_external_file_access,
        set_external_agent_contact,
        discover_external_agent,
        add_external_agent,
        refresh_external_agent_card,
    ]
}

#[tauri::command]
fn list_projects(engine: State<Engine>) -> Vec<Project> {
    engine.projects()
}

#[tauri::command]
async fn add_project(engine: State<'_, Engine>, path: String) -> Result<Project> {
    engine.add_project(&path).await.map_err(ui_error)
}

#[tauri::command]
fn set_project_model(
    engine: State<Engine>,
    project_id: String,
    model: Option<String>,
) -> Result<Project> {
    engine
        .set_project_model(&project_id, model)
        .map_err(ui_error)
}

#[tauri::command]
async fn create_project(
    engine: State<'_, Engine>,
    prompt: String,
    options: AgentOptions,
    name: Option<String>,
    share_with: Option<Vec<String>>,
) -> Result<NewProject> {
    engine
        .create_project(
            &prompt,
            options,
            name.as_deref(),
            &share_with.unwrap_or_default(),
        )
        .await
        .map_err(ui_error)
}

#[tauri::command]
fn project_context(engine: State<Engine>, project_id: String) -> Option<ProjectContext> {
    engine.project_context(&project_id)
}

#[tauri::command]
fn set_project_context(
    engine: State<Engine>,
    project_id: String,
    text: String,
) -> Result<ProjectContext> {
    engine
        .set_project_context(&project_id, &text)
        .map_err(ui_error)
}

#[tauri::command]
async fn rebuild_project_context(engine: State<'_, Engine>, project_id: String) -> Result<AgentId> {
    engine
        .rebuild_project_context(&project_id)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn update_project_context(
    engine: State<'_, Engine>,
    project_id: String,
) -> Result<Option<AgentId>> {
    engine
        .update_project_context(&project_id)
        .await
        .map_err(ui_error)
}

#[tauri::command]
fn snapshot(engine: State<Engine>) -> Snapshot {
    engine.snapshot_for_ui()
}

#[tauri::command]
async fn create_thread(
    engine: State<'_, Engine>,
    project_id: String,
    prompt: String,
    options: AgentOptions,
    attachments: Option<Vec<AttachmentUpload>>,
    share_with: Option<Vec<String>>,
    focus_file: Option<String>,
) -> Result<AgentId> {
    let thread = NewThread {
        project_id,
        prompt,
        options,
        attachments: attachments.unwrap_or_default(),
        share_with: share_with.unwrap_or_default(),
        focus_file,
    };
    engine.create_thread(thread).await.map_err(ui_error)
}

/// `mode` decides what happens while the agent works: steer (default) or queue.
/// Async so saving large attachments doesn't block the main thread.
#[tauri::command]
async fn send_message(
    engine: State<'_, Engine>,
    agent_id: String,
    text: String,
    mode: Option<MessageMode>,
    attachments: Option<Vec<AttachmentUpload>>,
    share_with: Option<Vec<String>>,
    focus_file: Option<String>,
) -> Result<()> {
    let message = NewMessage {
        text,
        mode: mode.unwrap_or(MessageMode::Steer),
        attachments: attachments.unwrap_or_default(),
        share_with: share_with.unwrap_or_default(),
        focus_file,
    };
    engine.send_message(&agent_id, message).map_err(ui_error)
}

#[tauri::command]
fn cancel_queued_message(
    engine: State<Engine>,
    agent_id: String,
    message_id: String,
) -> Result<()> {
    engine
        .cancel_queued_message(&agent_id, &message_id)
        .map_err(ui_error)
}

#[tauri::command]
async fn retry_turn(engine: State<'_, Engine>, agent_id: String) -> Result<()> {
    engine.retry_turn(&agent_id).await.map_err(ui_error)
}

#[tauri::command]
async fn configure_agent(
    engine: State<'_, Engine>,
    agent_id: String,
    options: AgentOptions,
) -> Result<()> {
    engine.configure(&agent_id, options).await.map_err(ui_error)
}

#[tauri::command]
fn cancel_agent(engine: State<Engine>, agent_id: String) -> Result<()> {
    engine.cancel(&agent_id).map_err(ui_error)
}

#[tauri::command]
async fn archive_thread(engine: State<'_, Engine>, agent_id: String, archived: bool) -> Result<()> {
    engine
        .archive_thread(&agent_id, archived)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn delete_thread(engine: State<'_, Engine>, agent_id: String) -> Result<()> {
    engine.delete_thread(&agent_id).await.map_err(ui_error)
}

#[tauri::command]
fn list_processes(engine: State<Engine>, thread_id: Option<AgentId>) -> Vec<ProcessInfo> {
    engine.list_processes(thread_id.as_deref())
}

#[tauri::command]
fn process_output(engine: State<Engine>, process_id: String) -> Result<ProcessLog> {
    engine.process_output(&process_id).map_err(ui_error)
}

#[tauri::command]
async fn stop_process(engine: State<'_, Engine>, process_id: String) -> Result<()> {
    engine.stop_process(&process_id).await.map_err(ui_error)
}

#[tauri::command]
async fn write_process_input(
    engine: State<'_, Engine>,
    process_id: String,
    text: String,
) -> Result<()> {
    engine
        .write_process_input(&process_id, &text)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn pin_thread(engine: State<'_, Engine>, agent_id: String, pinned: bool) -> Result<()> {
    engine.pin_thread(&agent_id, pinned).await.map_err(ui_error)
}

#[tauri::command]
fn folders(engine: State<'_, Engine>, project_id: String) -> Result<Vec<ThreadFolder>> {
    engine.folders(&project_id).map_err(ui_error)
}

#[tauri::command]
fn create_folder(
    engine: State<'_, Engine>,
    project_id: String,
    name: String,
    parent_id: Option<String>,
) -> Result<ThreadFolder> {
    engine
        .create_folder(&project_id, &name, parent_id.as_deref())
        .map_err(ui_error)
}

#[tauri::command]
fn rename_folder(
    engine: State<'_, Engine>,
    project_id: String,
    folder_id: String,
    name: String,
) -> Result<()> {
    engine
        .rename_folder(&project_id, &folder_id, &name)
        .map_err(ui_error)
}

#[tauri::command]
fn move_folder(
    engine: State<'_, Engine>,
    project_id: String,
    folder_id: String,
    parent_id: Option<String>,
    index: usize,
) -> Result<()> {
    engine
        .move_folder(&project_id, &folder_id, parent_id.as_deref(), index)
        .map_err(ui_error)
}

#[tauri::command]
async fn delete_folder(
    engine: State<'_, Engine>,
    project_id: String,
    folder_id: String,
) -> Result<()> {
    engine
        .delete_folder(&project_id, &folder_id)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn move_thread_to_folder(
    engine: State<'_, Engine>,
    agent_id: String,
    folder_id: Option<String>,
) -> Result<()> {
    engine
        .move_thread_to_folder(&agent_id, folder_id.as_deref())
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn auto_group_threads(
    engine: State<'_, Engine>,
    project_id: String,
) -> Result<AutoGroupResult> {
    engine
        .auto_group_threads(&project_id)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn rename_thread(engine: State<'_, Engine>, agent_id: String, title: String) -> Result<()> {
    engine
        .rename_thread(&agent_id, &title)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn fork_thread(engine: State<'_, Engine>, agent_id: String, turn: u32) -> Result<AgentId> {
    engine.fork(&agent_id, turn).await.map_err(ui_error)
}

#[tauri::command]
fn resolve_permission(
    engine: State<Engine>,
    request_id: String,
    decision: PermissionDecision,
) -> Result<()> {
    engine
        .resolve_permission(&request_id, decision)
        .map_err(ui_error)
}

/// `answers: null` skips the questions.
#[tauri::command]
fn answer_question(
    engine: State<Engine>,
    request_id: String,
    answers: Option<Vec<QuestionAnswer>>,
) -> Result<()> {
    engine
        .answer_question(&request_id, answers)
        .map_err(ui_error)
}

// ---- Scheduled threads (docs/scheduled-threads.md) ------------------------

/// A thread that starts once `request.trigger` is met.
#[tauri::command]
async fn schedule_thread(
    engine: State<'_, Engine>,
    project_id: String,
    request: muon_core::protocol::ScheduleRequest,
) -> Result<AgentId> {
    engine
        .schedule_thread(&project_id, request)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn update_schedule(
    engine: State<'_, Engine>,
    thread_id: String,
    edit: muon_core::protocol::ScheduleEdit,
) -> Result<()> {
    engine
        .update_schedule(&thread_id, edit)
        .await
        .map_err(ui_error)
}

/// Deletes a scheduled thread that hasn't started.
#[tauri::command]
async fn cancel_schedule(engine: State<'_, Engine>, thread_id: String) -> Result<()> {
    engine.cancel_schedule(&thread_id).await.map_err(ui_error)
}

/// Starts a scheduled thread now, whatever it waits for.
#[tauri::command]
async fn run_now(engine: State<'_, Engine>, thread_id: String) -> Result<()> {
    engine.run_now(&thread_id).await.map_err(ui_error)
}

/// `edit: null` cancels an agent's proposal; an edit (maybe empty) confirms it.
#[tauri::command]
async fn resolve_schedule_proposal(
    engine: State<'_, Engine>,
    proposal_id: String,
    edit: Option<muon_core::protocol::ScheduleEdit>,
) -> Result<Option<AgentId>> {
    engine
        .resolve_schedule_proposal(&proposal_id, edit)
        .await
        .map_err(ui_error)
}

/// The user edited an agent's task list; the agent hears about it at its next step.
#[tauri::command]
fn edit_tasks(engine: State<Engine>, agent_id: String, ops: Vec<TaskOp>) -> Result<()> {
    engine.edit_tasks(&agent_id, ops).map_err(ui_error)
}

#[tauri::command]
fn submit_widget(
    engine: State<Engine>,
    agent_id: String,
    widget_id: String,
    values: serde_json::Map<String, serde_json::Value>,
) -> Result<()> {
    engine
        .submit_widget(&agent_id, &widget_id, values)
        .map_err(ui_error)
}

/// The user dismissed a pinned widget; its agent hears about it at its next step.
#[tauri::command]
fn dismiss_widget(engine: State<Engine>, agent_id: String, widget_id: String) -> Result<()> {
    engine
        .dismiss_widget(&agent_id, &widget_id)
        .map_err(ui_error)
}

#[tauri::command]
async fn run_widget_command(
    engine: State<'_, Engine>,
    agent_id: String,
    widget_id: String,
    command: String,
) -> Result<()> {
    engine
        .run_widget_command(&agent_id, &widget_id, &command)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn list_changes(engine: State<'_, Engine>, agent_id: String) -> Result<Vec<ChangedFile>> {
    engine.changes(&agent_id).await.map_err(ui_error)
}

#[tauri::command]
async fn file_versions(
    engine: State<'_, Engine>,
    agent_id: String,
    path: String,
) -> Result<FileVersions> {
    engine
        .file_versions(&agent_id, &path)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn turn_changes(
    engine: State<'_, Engine>,
    agent_id: String,
    turn: u32,
) -> Result<Vec<ChangedFile>> {
    engine.turn_changes(&agent_id, turn).await.map_err(ui_error)
}

#[tauri::command]
async fn turn_file_versions(
    engine: State<'_, Engine>,
    agent_id: String,
    turn: u32,
    path: String,
) -> Result<FileVersions> {
    engine
        .turn_file_versions(&agent_id, turn, &path)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn discard_file_changes(
    engine: State<'_, Engine>,
    agent_id: String,
    path: String,
) -> Result<()> {
    engine
        .discard_file_changes(&agent_id, &path)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn list_files(engine: State<'_, Engine>, agent_id: String) -> Result<Vec<String>> {
    engine.list_files(&agent_id).await.map_err(ui_error)
}

#[tauri::command]
async fn read_file(engine: State<'_, Engine>, agent_id: String, path: String) -> Result<String> {
    engine.read_file(&agent_id, &path).await.map_err(ui_error)
}

#[tauri::command]
async fn search_code(
    engine: State<'_, Engine>,
    agent_id: String,
    query: String,
    options: SearchOptions,
) -> Result<Vec<SearchHit>> {
    engine
        .search_code(&agent_id, &query, options)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn read_asset(engine: State<'_, Engine>, agent_id: String, path: String) -> Result<String> {
    engine.read_asset(&agent_id, &path).await.map_err(ui_error)
}

#[tauri::command]
async fn list_artifacts(engine: State<'_, Engine>, agent_id: String) -> Result<Vec<ArtifactFile>> {
    engine.list_artifacts(&agent_id).await.map_err(ui_error)
}

#[tauri::command]
async fn delete_artifact(engine: State<'_, Engine>, agent_id: String, path: String) -> Result<()> {
    engine
        .delete_artifact(&agent_id, &path)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn commit_thread(
    engine: State<'_, Engine>,
    agent_id: String,
    message: String,
) -> Result<String> {
    engine.commit(&agent_id, &message).await.map_err(ui_error)
}

#[tauri::command]
async fn merge_thread(engine: State<'_, Engine>, agent_id: String) -> Result<String> {
    engine.merge(&agent_id).await.map_err(ui_error)
}

#[tauri::command]
fn models(engine: State<Engine>) -> Vec<ModelInfo> {
    engine.models()
}

#[tauri::command]
fn settings(engine: State<Engine>) -> Settings {
    engine.settings()
}

#[tauri::command]
fn set_defaults(engine: State<Engine>, defaults: AgentOptions) -> Result<()> {
    engine.set_defaults(defaults).map_err(ui_error)
}

#[tauri::command]
fn preferences(engine: State<Engine>) -> Preferences {
    engine.preferences()
}

/// `value: null` removes the setting from the file (back to its default).
#[tauri::command]
fn set_preference(
    engine: State<Engine>,
    key: String,
    value: Option<serde_json::Value>,
) -> Result<Preferences> {
    engine.set_preference(&key, value).map_err(ui_error)
}

#[tauri::command]
fn write_preferences_file(engine: State<Engine>, text: String) -> Result<Preferences> {
    engine.write_preferences_file(&text).map_err(ui_error)
}

#[tauri::command]
fn providers(engine: State<Engine>) -> Vec<ProviderSummary> {
    engine.providers()
}

/// Starts fresh balance requests; they arrive as `providerLimitsChanged`.
#[tauri::command]
fn provider_limits(engine: State<Engine>) -> Vec<ProviderLimits> {
    engine.provider_limits()
}

/// An empty key removes the saved one.
#[tauri::command]
fn set_provider_key(engine: State<Engine>, provider_id: String, key: String) -> Result<()> {
    engine
        .set_provider_key(&provider_id, &key)
        .map_err(ui_error)
}

#[tauri::command]
fn install_provider(engine: State<Engine>, json: String) -> Result<ProviderSummary> {
    engine.install_provider(&json).map_err(ui_error)
}

#[tauri::command]
fn remove_provider(engine: State<Engine>, id: String) -> Result<()> {
    engine.remove_provider(&id).map_err(ui_error)
}

#[tauri::command]
fn reload_providers(engine: State<Engine>) -> Vec<ProviderSummary> {
    engine.reload_providers()
}

#[tauri::command]
fn providers_dir(engine: State<Engine>) -> String {
    engine.providers_dir()
}

#[tauri::command]
fn provider_template(engine: State<Engine>) -> String {
    engine.provider_template()
}

// ---- Extensions (docs/extensions-design.md §18) ------------------------------

#[tauri::command]
fn extensions(engine: State<Engine>, project_id: Option<String>) -> Result<ExtensionList> {
    engine.extensions(project_id.as_deref()).map_err(ui_error)
}

#[tauri::command]
fn extension_detail(
    engine: State<Engine>,
    id: String,
    project_id: Option<String>,
) -> Result<ExtensionDetail> {
    engine
        .extension_detail(&id, project_id.as_deref())
        .map_err(ui_error)
}

#[tauri::command]
fn extension_contributions(
    engine: State<Engine>,
    project_id: Option<String>,
) -> Result<UiContributions> {
    engine
        .extension_contributions(project_id.as_deref())
        .map_err(ui_error)
}

/// With `project_id`, sets that project's override instead of the global flag.
#[tauri::command]
fn extension_set_enabled(
    engine: State<Engine>,
    id: String,
    enabled: bool,
    project_id: Option<String>,
) -> Result<()> {
    engine
        .extension_set_enabled(&id, enabled, project_id.as_deref())
        .map_err(ui_error)
}

#[tauri::command]
fn extension_uninstall(engine: State<Engine>, id: String) -> Result<()> {
    engine.extension_uninstall(&id).map_err(ui_error)
}

/// `id: null` reloads every dev extension.
#[tauri::command]
fn extension_reload(engine: State<Engine>, id: Option<String>) -> Result<()> {
    engine.extension_reload(id.as_deref()).map_err(ui_error)
}

#[tauri::command]
fn extension_set_safe_mode(engine: State<Engine>, on: bool) -> Result<()> {
    engine.extension_set_safe_mode(on).map_err(ui_error)
}

#[tauri::command]
async fn extension_plan_install(
    engine: State<'_, Engine>,
    request: InstallRequest,
) -> Result<InstallPlan> {
    engine
        .extension_plan_install(request)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn extension_install(engine: State<'_, Engine>, plan_id: String) -> Result<ExtensionSummary> {
    engine.extension_install(&plan_id).await.map_err(ui_error)
}

#[tauri::command]
async fn extension_check_updates(engine: State<'_, Engine>) -> Result<Vec<ExtensionSummary>> {
    engine.extension_check_updates().await.map_err(ui_error)
}

#[tauri::command]
async fn extension_run_command(
    engine: State<'_, Engine>,
    id: String,
    command_id: String,
    agent_id: Option<String>,
    project_id: Option<String>,
) -> Result<ExtensionCommandOutput> {
    engine
        .extension_run_command(&id, &command_id, agent_id.as_deref(), project_id.as_deref())
        .await
        .map_err(ui_error)
}

/// Sets up a managed runtime (uv) now, e.g. Retry after a failed download.
#[tauri::command]
async fn setup_runtime(
    engine: State<'_, Engine>,
    runtime: String,
    extension_id: Option<String>,
) -> Result<()> {
    engine
        .setup_runtime(&runtime, extension_id.as_deref())
        .await
        .map_err(ui_error)
}

/// Sends a `prompt` command to the active thread, or starts a thread with it.
#[tauri::command]
async fn extension_run_prompt(
    engine: State<'_, Engine>,
    id: String,
    command_id: String,
    agent_id: Option<String>,
    project_id: Option<String>,
) -> Result<AgentId> {
    engine
        .extension_run_prompt(&id, &command_id, agent_id.as_deref(), project_id.as_deref())
        .await
        .map_err(ui_error)
}

#[tauri::command]
fn mcp_servers(engine: State<Engine>, project_id: String) -> Result<Vec<McpServerStatus>> {
    engine.mcp_servers(&project_id).map_err(ui_error)
}

#[tauri::command]
fn set_mcp_server_approval(
    engine: State<Engine>,
    project_id: String,
    name: String,
    approved: bool,
) -> Result<()> {
    engine
        .set_mcp_server_approval(&project_id, &name, approved)
        .map_err(ui_error)
}

#[tauri::command]
fn project_hooks(engine: State<Engine>, project_id: String) -> Result<Vec<ProjectHookFileStatus>> {
    engine.project_hooks(&project_id).map_err(ui_error)
}

#[tauri::command]
fn set_project_hooks_approval(
    engine: State<Engine>,
    project_id: String,
    file: String,
    approved: bool,
) -> Result<()> {
    engine
        .set_project_hooks_approval(&project_id, &file, approved)
        .map_err(ui_error)
}

#[tauri::command]
fn extension_apply_preset(
    engine: State<Engine>,
    id: String,
    preset_id: String,
    project_id: String,
) -> Result<()> {
    engine
        .extension_apply_preset(&id, &preset_id, &project_id)
        .map_err(ui_error)
}

#[tauri::command]
fn extension_storage(
    engine: State<Engine>,
    id: String,
    op: StorageOp,
) -> Result<serde_json::Value> {
    engine.extension_storage(&id, op).map_err(ui_error)
}

#[tauri::command]
async fn extension_fetch(
    engine: State<'_, Engine>,
    id: String,
    request: FetchRequest,
) -> Result<FetchResponse> {
    engine.extension_fetch(&id, request).await.map_err(ui_error)
}

#[tauri::command]
async fn extension_shell(
    engine: State<'_, Engine>,
    id: String,
    agent_id: String,
    command: String,
) -> Result<ExtensionCommandOutput> {
    engine
        .extension_shell(&id, &agent_id, &command)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn extension_write_file(
    engine: State<'_, Engine>,
    id: String,
    agent_id: String,
    path: String,
    text: String,
) -> Result<()> {
    engine
        .extension_write_file(&id, &agent_id, &path, &text)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn extension_list_files(
    engine: State<'_, Engine>,
    id: String,
    agent_id: String,
) -> Result<Vec<String>> {
    engine
        .extension_list_files(&id, &agent_id)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn extension_read_file(
    engine: State<'_, Engine>,
    id: String,
    agent_id: String,
    path: String,
) -> Result<String> {
    engine
        .extension_read_file(&id, &agent_id, &path)
        .await
        .map_err(ui_error)
}

#[tauri::command]
fn extension_setting(engine: State<Engine>, id: String, key: String) -> Result<serde_json::Value> {
    engine.extension_setting(&id, &key).map_err(ui_error)
}

#[tauri::command]
fn extension_set_setting(
    engine: State<Engine>,
    id: String,
    key: String,
    value: serde_json::Value,
) -> Result<()> {
    engine
        .extension_set_setting(&id, &key, value)
        .map_err(ui_error)
}

#[tauri::command]
async fn extension_agents(
    engine: State<'_, Engine>,
    id: String,
    call: ExtensionAgentCall,
) -> Result<serde_json::Value> {
    engine.extension_agents(&id, call).await.map_err(ui_error)
}

#[tauri::command]
fn extension_set_code_hooks(
    engine: State<Engine>,
    id: String,
    hooks: Vec<CodeHookRegistration>,
) -> Result<()> {
    engine
        .extension_set_code_hooks(&id, hooks)
        .map_err(ui_error)
}

/// `output: null` when the handler failed or timed out.
#[tauri::command]
fn extension_hook_result(
    engine: State<Engine>,
    call_id: String,
    output: Option<HookOutput>,
) -> Result<()> {
    engine
        .extension_hook_result(&call_id, output)
        .map_err(ui_error)
}

#[tauri::command]
fn extensions_marketplaces(engine: State<Engine>) -> Result<Vec<MarketplaceSourceSummary>> {
    engine.marketplaces().map_err(ui_error)
}

/// Saves the source disabled; enabling it is the user's "Trust".
#[tauri::command]
async fn add_marketplace(
    engine: State<'_, Engine>,
    url: String,
) -> Result<MarketplaceSourceSummary> {
    engine.add_marketplace(&url).await.map_err(ui_error)
}

#[tauri::command]
fn remove_marketplace(engine: State<Engine>, id: String) -> Result<()> {
    engine.remove_marketplace(&id).map_err(ui_error)
}

#[tauri::command]
fn set_marketplace_enabled(engine: State<Engine>, id: String, enabled: bool) -> Result<()> {
    engine
        .set_marketplace_enabled(&id, enabled)
        .map_err(ui_error)
}

#[tauri::command]
async fn marketplace_search(
    engine: State<'_, Engine>,
    query: MarketplaceQuery,
) -> Result<MarketplaceResults> {
    engine.marketplace_search(query).await.map_err(ui_error)
}

#[tauri::command]
async fn marketplace_detail(
    engine: State<'_, Engine>,
    id: String,
    source: Option<String>,
) -> Result<MarketplaceDetail> {
    engine
        .marketplace_detail(&id, source.as_deref())
        .await
        .map_err(ui_error)
}

/// Rate an extension 1 to 5 stars on the source it was installed from (or
/// `source`, where this install rated it before). Returns the new summary.
#[tauri::command]
async fn rate_extension(
    engine: State<'_, Engine>,
    id: String,
    source: Option<String>,
    stars: u8,
) -> Result<MarketplaceRating> {
    engine
        .rate_extension(&id, source.as_deref(), stars)
        .await
        .map_err(ui_error)
}

/// The stars this install gave an extension; `None` if it hasn't rated it.
#[tauri::command]
async fn my_rating(
    engine: State<'_, Engine>,
    id: String,
    source: Option<String>,
) -> Result<Option<u8>> {
    engine
        .my_extension_rating(&id, source.as_deref())
        .await
        .map_err(ui_error)
}

// ---- External agents (docs/external-agents.md) ------------------------------

#[tauri::command]
fn external_agents(engine: State<Engine>, project_id: Option<String>) -> Vec<ExternalAgentSummary> {
    engine.external_agents(project_id.as_deref())
}

#[tauri::command]
fn remove_participant(
    engine: State<Engine>,
    agent_id: String,
    participant_id: String,
) -> Result<()> {
    engine
        .remove_participant(&agent_id, &participant_id)
        .map_err(ui_error)
}

#[tauri::command]
fn set_external_agent_token(
    engine: State<Engine>,
    id: String,
    token: Option<String>,
) -> Result<()> {
    engine
        .set_external_agent_token(&id, token.as_deref())
        .map_err(ui_error)
}

#[tauri::command]
fn resolve_external_files(
    engine: State<Engine>,
    request_id: String,
    decision: muon_core::protocol::FileShareDecision,
    glob: Option<String>,
) -> Result<()> {
    engine
        .resolve_external_files(&request_id, decision, glob.as_deref())
        .map_err(ui_error)
}

#[tauri::command]
fn set_external_file_access(
    engine: State<Engine>,
    project_id: String,
    agent_id: String,
    access: Option<muon_core::protocol::FileAccess>,
    allow: Vec<String>,
) -> Result<()> {
    engine
        .set_external_file_access(&project_id, &agent_id, access, allow)
        .map_err(ui_error)
}

#[tauri::command]
async fn discover_external_agent(
    engine: State<'_, Engine>,
    url: String,
) -> Result<muon_core::protocol::DiscoveredAgent> {
    engine.discover_external_agent(&url).await.map_err(ui_error)
}

#[tauri::command]
async fn add_external_agent(
    engine: State<'_, Engine>,
    card_url: String,
    id: String,
    name: String,
) -> Result<String> {
    engine
        .add_external_agent(&card_url, &id, &name)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn refresh_external_agent_card(engine: State<'_, Engine>, id: String) -> Result<()> {
    engine
        .refresh_external_agent_card(&id)
        .await
        .map_err(ui_error)
}

#[tauri::command]
fn set_external_agent_contact(
    engine: State<Engine>,
    project_id: String,
    agent_id: String,
    contact: Option<muon_core::protocol::AgentContact>,
) -> Result<()> {
    engine
        .set_external_agent_contact(&project_id, &agent_id, contact)
        .map_err(ui_error)
}
