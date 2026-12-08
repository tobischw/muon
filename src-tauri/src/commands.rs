//! Tauri commands. Thread commands go through the hub to the thread's runner
//! (docs/remote-runners.md); the rest call the local engine. Errors become
//! strings for the UI. Keep in sync with src/lib/api.ts.

use muon_core::Engine;
use muon_core::chamber::presence::Report;
use muon_core::protocol::{
    AgentId, AgentOptions, AttachmentUpload, AutoGroupResult, CodeHookRegistration,
    ExtensionAgentCall, ExtensionCommandOutput, ExtensionDetail, ExtensionList, ExtensionSummary,
    ExternalAgentSummary, FetchRequest, FetchResponse, HookOutput, InstallPlan, InstallRequest,
    MarketplaceDetail, MarketplaceQuery, MarketplaceRating, MarketplaceResults,
    MarketplaceSourceSummary, McpServerStatus, MemoryScope, MessageMode, ModelInfo,
    ModelProfileSummary, NewProject, PermissionDecision, Preferences, Project, ProjectContext,
    ProjectHookFileStatus, ProjectMemory, ProviderLimits, ProviderSummary, QuestionAnswer,
    RecurringRequest, RecurringSchedule, RunnerSummary, SearchOptions, Settings, SkillDisabled,
    SkillInfo, SkillList, SkillOrigin, Snapshot, StorageOp, TaskOp, ThreadFolder, UiContributions,
};
use muon_core::protocol::{
    AwayRuns, CreatedInvite, InvitePreview, InviteSummary, JoinStatus, MemberEntry, PermissionMode,
    PresencePlace, Profile, Role, TeamInfo, TeamPolicy, TurnMode, TurnOfferReason,
};
use muon_core::runners::{Command, DesktopHost, Hub};
use serde_json::Value;
use tauri::{State, Wry};

type Result<T> = std::result::Result<T, String>;

fn ui_error(error: anyhow::Error) -> String {
    format!("{error:#}")
}

/// Runs work on the engine or hub that touches the disk, git, a process or a lock held during
/// slow work, on a blocking thread with a clone of the managed state. A plain (sync) command runs
/// on the main thread, so the window would stop responding until the work is done.
async fn off_main<S: Clone + Send + Sync + 'static, T: Send + 'static>(
    state: &State<'_, S>,
    work: impl FnOnce(&S) -> anyhow::Result<T> + Send + 'static,
) -> Result<T> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || work(&state))
        .await
        .map_err(|e| e.to_string())?
        .map_err(ui_error)
}

pub fn handler() -> impl Fn(tauri::ipc::Invoke<Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        crate::handshake::engine_info,
        crate::handshake::restart_app,
        crate::browser::browser_open,
        crate::browser::browser_place,
        crate::browser::browser_navigate,
        crate::browser::browser_command,
        crate::browser::browser_close,
        crate::popout::popout_open,
        crate::popout::popout_focus,
        list_projects,
        add_project,
        set_project_model,
        create_project,
        project_context,
        set_project_context,
        rebuild_project_context,
        update_project_context,
        project_memory,
        save_memory,
        remove_memory,
        list_skills,
        create_skill,
        delete_skill,
        set_skill_disabled,
        read_skill_file,
        open_skill_file,
        snapshot,
        list_runners,
        add_runner,
        remove_runner,
        runner_status,
        set_default_runner,
        parse_invite,
        take_join_link,
        take_opened_folders,
        join_project,
        await_admission,
        team_directory,
        request_join,
        sign_in_to_team,
        open_team_project,
        sign_out_of_team,
        leave_project,
        profile,
        set_profile_picture,
        remove_profile_picture,
        report_presence,
        share_project,
        stop_sharing,
        sharing_addresses,
        check_reachability,
        list_teams,
        list_runner_profiles,
        create_invite,
        list_members,
        list_invites,
        admit,
        deny,
        set_role,
        remove_member,
        disconnect_member,
        reconnect_runner,
        revoke_invite,
        take_over_turn,
        claim_offer,
        move_queued_to_end,
        set_away_runs,
        set_project_listed,
        create_thread,
        send_message,
        cancel_queued_message,
        interrupt_with_message,
        retry_turn,
        resume_turn,
        configure_agent,
        cancel_agent,
        archive_thread,
        delete_thread,
        list_processes,
        process_output,
        stop_process,
        write_process_input,
        resize_process,
        open_terminal,
        share_terminal,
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
        cancel_reminder,
        run_now,
        resolve_schedule_proposal,
        recurring_schedules,
        create_recurring_schedule,
        update_recurring_schedule,
        set_recurring_schedule_enabled,
        delete_recurring_schedule,
        run_recurring_now,
        skip_next_recurring_run,
        submit_widget,
        edit_tasks,
        run_widget_command,
        dismiss_widget,
        share_layout,
        list_changes,
        file_versions,
        git_branches,
        git_log,
        git_commit_files,
        git_compare,
        git_file_versions,
        git_fetch,
        create_branch,
        create_thread_from,
        turn_changes,
        turn_file_versions,
        discard_file_changes,
        list_files,
        watch_files,
        read_file,
        search_code,
        read_asset,
        list_artifacts,
        delete_artifact,
        commit_thread,
        merge_thread,
        merge_now,
        cancel_merge,
        update_thread,
        models,
        settings,
        set_defaults,
        preferences,
        set_preference,
        write_preferences_file,
        set_waiting_on_you,
        providers,
        model_profiles,
        set_provider_key,
        set_key_command,
        test_key_command,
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
        add_mcp_server,
        resolve_mcp_server_proposal,
        claude_code_mcp_servers,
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
        extension_projects,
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
        accept_external_agent_endpoint,
    ]
}

/// This desktop's projects and those shared with it. The projects lock is
/// held while projects.json is written (and synced).
#[tauri::command]
async fn list_projects(hub: State<'_, Hub>) -> Result<Vec<Project>> {
    off_main(&hub, |hub| Ok(hub.projects())).await
}

#[tauri::command]
async fn add_project(engine: State<'_, Engine>, path: String) -> Result<Project> {
    engine.add_project(&path).await.map_err(ui_error)
}

#[tauri::command]
async fn set_project_model(
    engine: State<'_, Engine>,
    project_id: String,
    model: Option<String>,
) -> Result<Project> {
    off_main(&engine, move |engine| {
        engine.set_project_model(&project_id, model)
    })
    .await
}

#[tauri::command]
async fn create_project(
    engine: State<'_, Engine>,
    prompt: String,
    options: AgentOptions,
    name: Option<String>,
    share_with: Option<Vec<String>>,
    attachments: Option<Vec<AttachmentUpload>>,
) -> Result<NewProject> {
    engine
        .create_project(
            &prompt,
            options,
            name.as_deref(),
            &share_with.unwrap_or_default(),
            &attachments.unwrap_or_default(),
        )
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn project_context(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
) -> Result<Option<ProjectContext>> {
    let command = Command::ProjectContext {
        project: project_id.clone(),
    };
    if let Some(answer) = on_joined(&hub, command).await {
        return answer;
    }
    off_main(&engine, move |engine| {
        Ok(engine.project_context(&project_id))
    })
    .await
}

#[tauri::command]
async fn set_project_context(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
    text: String,
) -> Result<ProjectContext> {
    let command = Command::SetProjectContext {
        project: project_id.clone(),
        text: text.clone(),
    };
    if let Some(answer) = on_joined(&hub, command).await {
        return answer;
    }
    off_main(&engine, move |engine| {
        engine.set_project_context(&project_id, &text)
    })
    .await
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
async fn project_memory(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
) -> Result<ProjectMemory> {
    let command = Command::ProjectMemory {
        project: project_id.clone(),
    };
    if let Some(answer) = on_joined(&hub, command).await {
        return answer;
    }
    off_main(&engine, move |engine| engine.project_memory(&project_id)).await
}

#[tauri::command]
async fn save_memory(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
    scope: MemoryScope,
    text: String,
    replaces: Option<String>,
) -> Result<ProjectMemory> {
    let command = Command::SaveMemory {
        project: project_id.clone(),
        text: text.clone(),
        replaces: replaces.clone(),
    };
    if let Some(answer) = on_joined_memory(&hub, scope, command).await {
        return answer;
    }
    off_main(&engine, move |engine| {
        engine.save_memory(&project_id, scope, &text, replaces.as_deref())
    })
    .await
}

#[tauri::command]
async fn remove_memory(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
    scope: MemoryScope,
    text: String,
) -> Result<ProjectMemory> {
    let command = Command::RemoveMemory {
        project: project_id.clone(),
        text: text.clone(),
    };
    if let Some(answer) = on_joined_memory(&hub, scope, command).await {
        return answer;
    }
    off_main(&engine, move |engine| {
        engine.remove_memory(&project_id, scope, &text)
    })
    .await
}

// ---- Skills (docs/skills.md) ----------------------------------------------

/// A project someone else shares lists the skills its host's turns use,
/// with this user's own after them, which those turns don't use. Without a
/// project: the skills a project made from a prompt starts with.
#[tauri::command]
async fn list_skills(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: Option<String>,
) -> Result<SkillList> {
    let Some(project_id) = project_id else {
        return off_main(&engine, |engine| Ok(engine.skills_for_new_project())).await;
    };
    let command = Command::ProjectSkills {
        project: project_id.clone(),
    };
    if let Some(answer) = on_joined::<SkillList>(&hub, command).await {
        let mut list = answer?;
        let own = off_main(&engine, |engine| Ok(engine.personal_skills())).await?;
        list.skills.extend(own.skills);
        list.personal_folder = own.personal_folder;
        return Ok(list);
    }
    off_main(&engine, move |engine| engine.list_skills(&project_id)).await
}

/// The project of a skill command, unless someone else shares it: then only
/// this user's own skills are on this computer.
fn local_project(hub: &Hub, project_id: String) -> Option<String> {
    let command = Command::ProjectSkills {
        project: project_id.clone(),
    };
    (!hub.is_for_shared_host(&command)).then_some(project_id)
}

#[tauri::command]
async fn create_skill(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
    origin: SkillOrigin,
    name: String,
    description: String,
) -> Result<SkillInfo> {
    let project = local_project(&hub, project_id);
    off_main(&engine, move |engine| {
        engine.create_skill(project.as_deref(), origin, &name, &description)
    })
    .await
}

#[tauri::command]
async fn delete_skill(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
    path: String,
) -> Result<()> {
    let project = local_project(&hub, project_id);
    off_main(&engine, move |engine| {
        engine.delete_skill(project.as_deref(), &path)
    })
    .await
}

#[tauri::command]
async fn set_skill_disabled(
    engine: State<'_, Engine>,
    project_id: String,
    name: String,
    disabled: Option<SkillDisabled>,
) -> Result<SkillList> {
    off_main(&engine, move |engine| {
        engine.set_skill_disabled(&project_id, &name, disabled)
    })
    .await
}

#[tauri::command]
async fn read_skill_file(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
    path: String,
) -> Result<String> {
    let project = local_project(&hub, project_id);
    off_main(&engine, move |engine| {
        engine.read_skill_file(project.as_deref(), &path)
    })
    .await
}

/// Opens a skill's file in the app the system opens its kind with, to edit
/// it by hand. Only files inside the project's skills or the user's own.
#[tauri::command]
async fn open_skill_file(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
    path: String,
) -> Result<()> {
    let project = local_project(&hub, project_id);
    off_main(&engine, move |engine| {
        let file = engine.skill_file(project.as_deref(), &path)?;
        let opened = std::process::Command::new("open").arg(&file).status()?;
        if !opened.success() {
            // No app for Markdown: the default text editor.
            std::process::Command::new("open")
                .arg("-t")
                .arg(&file)
                .status()?;
        }
        Ok(())
    })
    .await
}

/// A command about a project someone else shares with this Mac goes to its
/// host, which checks the role; `None` for this Mac's own projects.
async fn on_joined<T: serde::de::DeserializeOwned>(
    hub: &Hub,
    command: Command,
) -> Option<Result<T>> {
    if !hub.is_for_shared_host(&command) {
        return None;
    }
    let answer = on_runner(hub, command).await;
    Some(answer.and_then(|value| serde_json::from_value(value).map_err(|e| e.to_string())))
}

/// A memory change in a project someone else shares: only its shared
/// memory travels; nobody keeps private memory in a shared project.
async fn on_joined_memory(
    hub: &Hub,
    scope: MemoryScope,
    command: Command,
) -> Option<Result<ProjectMemory>> {
    if scope == MemoryScope::Private && hub.is_for_shared_host(&command) {
        return Some(Err("A shared project keeps no private memory.".into()));
    }
    on_joined(hub, command).await
}

/// Copies the whole history under the emit lock, so it's kept off the main thread.
#[tauri::command]
async fn snapshot(hub: State<'_, Hub>) -> Result<Snapshot> {
    off_main(&hub, |hub| Ok(hub.snapshot())).await
}

/// A thread command, run by the hub on the runner the thread is on.
async fn on_runner(hub: &Hub, command: Command) -> Result<Value> {
    hub.call(command).await.map_err(ui_error)
}

// ---- Runners (docs/remote-runners.md) -------------------------------------

#[tauri::command]
async fn list_runners(hub: State<'_, Hub>) -> Result<Vec<RunnerSummary>> {
    off_main(&hub, |hub| Ok(hub.runners())).await
}

/// Pair with a runner; `token` is what `muon-runner pair` printed.
#[tauri::command]
async fn add_runner(
    hub: State<'_, Hub>,
    name: String,
    url: String,
    token: String,
) -> Result<RunnerSummary> {
    hub.add_runner(&name, &url, &token).await.map_err(ui_error)
}

/// Its threads leave this desktop but keep running there.
#[tauri::command]
async fn remove_runner(hub: State<'_, Hub>, runner_id: String) -> Result<()> {
    hub.remove_runner(&runner_id).await.map_err(ui_error)
}

#[tauri::command]
async fn runner_status(hub: State<'_, Hub>, runner_id: String) -> Result<RunnerSummary> {
    off_main(&hub, move |hub| hub.runner_status(&runner_id)).await
}

/// Where new threads run unless told otherwise; `local` for this computer.
#[tauri::command]
async fn set_default_runner(hub: State<'_, Hub>, runner_id: String) -> Result<()> {
    off_main(&hub, move |hub| hub.set_default_runner(&runner_id)).await
}

// ---- Shared projects (docs/multiplayer/) ----------------------------------

/// What an invite link says, or that it's a code; checked, never redeemed.
#[tauri::command]
fn parse_invite(text: String) -> InvitePreview {
    muon_core::runners::preview_invite(&text, muon_core::protocol::now_ms())
}

/// The `muon://join#…` link Muon was last opened with, once: checked, never redeemed.
#[tauri::command]
fn take_join_link(links: State<'_, crate::join_links::JoinLinks>) -> Option<String> {
    links.take()
}

/// Folders dropped on the Dock icon since the window last asked, once.
#[tauri::command]
fn take_opened_folders(folders: State<'_, crate::opened_folders::OpenedFolders>) -> Vec<String> {
    folders.take()
}

/// Redeem an invite; answers the code to read to the inviter.
#[tauri::command]
async fn join_project(
    hub: State<'_, Hub>,
    invite: String,
    address: Option<String>,
    name: String,
) -> Result<JoinStatus> {
    hub.join_project(&invite, address.as_deref(), &name)
        .await
        .map_err(ui_error)
}

/// What a team's server lists for this device to ask to join.
#[tauri::command]
async fn team_directory(
    hub: State<'_, Hub>,
    server: muon_core::protocol::TeamServer,
) -> Result<muon_core::protocol::TeamDirectory> {
    hub.team_directory(&server).await.map_err(ui_error)
}

/// Ask a team's server to let this device into a listed project, or with
/// no project into the server itself; answers the code to read out.
#[tauri::command]
async fn request_join(
    hub: State<'_, Hub>,
    server: muon_core::protocol::TeamServer,
    project_id: Option<String>,
    name: String,
) -> Result<JoinStatus> {
    hub.request_join(&server, project_id.as_deref(), &name)
        .await
        .map_err(ui_error)
}

/// Sign in to a team's server with the team's identity provider: its page
/// opens in the system browser, and once the server has checked who this
/// is, the server is this device's (docs/multiplayer/sso.md).
#[tauri::command]
async fn sign_in_to_team(
    app: tauri::AppHandle,
    hub: State<'_, Hub>,
    server: muon_core::protocol::TeamServer,
    sso: muon_core::protocol::TeamSso,
) -> Result<RunnerSummary> {
    use tauri_plugin_opener::OpenerExt;
    let open = Box::new(move |url: &str| {
        app.opener()
            .open_url(url, None::<&str>)
            .map_err(|e| anyhow::anyhow!("Couldn't open the browser: {e}"))
    });
    hub.sign_in(&server, &sso, open).await.map_err(ui_error)
}

/// Open a project on a team's server that a sign-in rule lets this device
/// into at once.
#[tauri::command]
async fn open_team_project(
    hub: State<'_, Hub>,
    server: muon_core::protocol::TeamServer,
    project_id: String,
) -> Result<RunnerSummary> {
    hub.open_team_project(&server, &project_id)
        .await
        .map_err(ui_error)
}

/// Sign out of a team's server: it forgets this device, and so does this Mac.
#[tauri::command]
async fn sign_out_of_team(hub: State<'_, Hub>, runner_id: String) -> Result<()> {
    hub.sign_out(&runner_id).await.map_err(ui_error)
}

/// Resolves once the host lets this device in, or fails with why not.
#[tauri::command]
async fn await_admission(hub: State<'_, Hub>, runner_id: String) -> Result<RunnerSummary> {
    hub.await_admission(&runner_id).await.map_err(ui_error)
}

#[tauri::command]
async fn leave_project(hub: State<'_, Hub>, project_id: String) -> Result<()> {
    hub.leave_project(&project_id).await.map_err(ui_error)
}

/// Your profile for shared projects: the picture people see.
#[tauri::command]
async fn profile(hub: State<'_, Hub>) -> Result<Profile> {
    off_main(&hub, |hub| Ok(hub.profile())).await
}

/// Make an image file (base64) your picture: cropped, made small, and sent
/// to the shared hosts you're in, and shown as the owner's while this Mac
/// shares.
#[tauri::command]
async fn set_profile_picture(
    hub: State<'_, Hub>,
    desktop: State<'_, DesktopHost>,
    data: String,
) -> Result<Profile> {
    let source = muon_core::profile::from_upload(&data).map_err(ui_error)?;
    let profile = hub.set_profile_picture(source).await.map_err(ui_error)?;
    if let Some(chamber) = desktop.chamber().await {
        chamber.owner_avatar_from_profile();
    }
    Ok(profile)
}

#[tauri::command]
async fn remove_profile_picture(
    hub: State<'_, Hub>,
    desktop: State<'_, DesktopHost>,
) -> Result<Profile> {
    let profile = hub.remove_profile_picture().await.map_err(ui_error)?;
    if let Some(chamber) = desktop.chamber().await {
        chamber.owner_avatar_from_profile();
    }
    Ok(profile)
}

/// Where the person is looking, for others in shared projects (protocol §7):
/// to the host of the project, and to this Mac's own host when it shares.
/// No view is idle; `focus` is where their transcript is scrolled to.
#[tauri::command]
async fn report_presence(
    hub: State<'_, Hub>,
    desktop: State<'_, DesktopHost>,
    view: Option<PresencePlace>,
    focus: Option<PresencePlace>,
    typing: Option<AgentId>,
) -> Result<()> {
    let report = Report {
        view,
        focus,
        typing,
    };
    hub.report_presence(&report);
    if let Some(chamber) = desktop.chamber().await {
        chamber.report_owner_presence(report);
    }
    Ok(())
}

/// Share one of this Mac's projects: it starts listening if nothing was shared yet. What the
/// dialog leaves out comes from the team's defaults, then the settings.
#[tauri::command]
async fn share_project(
    hub: State<'_, Hub>,
    desktop: State<'_, DesktopHost>,
    project_id: String,
    turns: TurnMode,
    floor: Option<PermissionMode>,
    daily_budget: Option<f64>,
) -> Result<()> {
    let chosen = TeamPolicy {
        turns: Some(turns),
        floor,
        daily_budget,
    };
    let policy = hub.new_share_policy(&chosen).map_err(ui_error)?;
    desktop.share(&project_id, policy).await.map_err(ui_error)
}

/// Stop sharing one of this Mac's projects: everyone in it is disconnected,
/// its open invites are revoked, and the listener stops once nothing is
/// shared. Members are kept, so sharing it again brings them back.
#[tauri::command]
async fn stop_sharing(desktop: State<'_, DesktopHost>, project_id: String) -> Result<()> {
    desktop.unshare(&project_id).await.map_err(ui_error)
}

/// Where others reach this Mac while it shares, for the share dialog.
#[tauri::command]
async fn sharing_addresses(desktop: State<'_, DesktopHost>) -> Result<Vec<String>> {
    Ok(desktop.addresses().await)
}

/// The organizations' team profiles that installed extensions add.
#[tauri::command]
async fn list_teams(engine: State<'_, Engine>) -> Result<Vec<TeamInfo>> {
    off_main(&engine, |engine| Ok(engine.teams())).await
}

/// The runner profiles installed extensions add, for Add a runner's
/// `muon-runner up --profile` line.
#[tauri::command]
async fn list_runner_profiles(
    engine: State<'_, Engine>,
) -> Result<Vec<muon_core::protocol::RunnerProfile>> {
    off_main(&engine, |engine| Ok(engine.runner_profiles())).await
}

/// Who could reach this Mac if it shared now, trying each relay: the share
/// dialog's first-share check.
#[tauri::command]
async fn check_reachability(
    desktop: State<'_, DesktopHost>,
) -> Result<muon_core::protocol::Reachability> {
    Ok(desktop.check_reachability().await)
}

/// A shared project's command: to the host it's on, or, for this Mac's
/// own, to its Chamber host as the owner.
async fn on_shared(hub: &Hub, desktop: &DesktopHost, command: Command) -> Result<Value> {
    if hub.is_for_shared_host(&command) {
        return on_runner(hub, command).await;
    }
    desktop.call_as_owner(command).await.map_err(ui_error)
}

/// A shared project's command whose answer has a known shape.
async fn on_project<T: serde::de::DeserializeOwned>(
    hub: &Hub,
    desktop: &DesktopHost,
    command: Command,
) -> Result<T> {
    let value = on_shared(hub, desktop, command).await?;
    serde_json::from_value(value).map_err(|e| e.to_string())
}

#[tauri::command]
async fn create_invite(
    hub: State<'_, Hub>,
    desktop: State<'_, DesktopHost>,
    project_id: String,
    role: Role,
    label: String,
    expires_in: Option<u64>,
    uses: Option<u32>,
) -> Result<CreatedInvite> {
    let command = Command::CreateInvite {
        project: project_id,
        role,
        label,
        expires_in,
        uses,
        admit: None,
        member: None,
    };
    on_project(&hub, &desktop, command).await
}

#[tauri::command]
async fn list_members(
    hub: State<'_, Hub>,
    desktop: State<'_, DesktopHost>,
    project_id: String,
) -> Result<Vec<MemberEntry>> {
    let command = Command::ListMembers {
        project: project_id,
    };
    on_project(&hub, &desktop, command).await
}

#[tauri::command]
async fn list_invites(
    hub: State<'_, Hub>,
    desktop: State<'_, DesktopHost>,
    project_id: String,
) -> Result<Vec<InviteSummary>> {
    let command = Command::ListInvites {
        project: project_id,
    };
    on_project(&hub, &desktop, command).await
}

/// Let someone in from the waiting room, once their code matched.
#[tauri::command]
async fn admit(hub: State<'_, Hub>, desktop: State<'_, DesktopHost>, device: String) -> Result<()> {
    on_shared(&hub, &desktop, Command::Admit { device })
        .await
        .map(drop)
}

#[tauri::command]
async fn deny(hub: State<'_, Hub>, desktop: State<'_, DesktopHost>, device: String) -> Result<()> {
    on_shared(&hub, &desktop, Command::Deny { device })
        .await
        .map(drop)
}

#[tauri::command]
async fn set_role(
    hub: State<'_, Hub>,
    desktop: State<'_, DesktopHost>,
    project_id: String,
    member: String,
    role: Role,
) -> Result<()> {
    let command = Command::SetRole {
        project: project_id,
        member,
        role,
    };
    on_shared(&hub, &desktop, command).await.map(drop)
}

#[tauri::command]
async fn remove_member(
    hub: State<'_, Hub>,
    desktop: State<'_, DesktopHost>,
    project_id: String,
    member: String,
) -> Result<()> {
    let command = Command::RemoveMember {
        project: project_id,
        member,
    };
    on_shared(&hub, &desktop, command).await.map(drop)
}

/// Close a member's sessions now; they stay a member and may reconnect.
#[tauri::command]
async fn disconnect_member(
    hub: State<'_, Hub>,
    desktop: State<'_, DesktopHost>,
    project_id: String,
    member: String,
) -> Result<()> {
    let command = Command::DisconnectMember {
        project: project_id,
        member,
    };
    on_shared(&hub, &desktop, command).await.map(drop)
}

/// Connect again to a shared host that disconnected this device.
#[tauri::command]
fn reconnect_runner(hub: State<'_, Hub>, runner_id: String) -> Result<()> {
    hub.reconnect(&runner_id).map_err(ui_error)
}

#[tauri::command]
async fn revoke_invite(
    hub: State<'_, Hub>,
    desktop: State<'_, DesktopHost>,
    invite: String,
) -> Result<()> {
    on_shared(&hub, &desktop, Command::RevokeInvite { invite })
        .await
        .map(drop)
}

/// Continue someone's paused or waiting turn on this person's account.
#[tauri::command]
async fn take_over_turn(hub: State<'_, Hub>, agent_id: String, turn: u32) -> Result<()> {
    hub.take_over_turn(&agent_id, turn).map_err(ui_error)
}

/// Run a turn a host offered, after the person said yes.
#[tauri::command]
async fn claim_offer(
    hub: State<'_, Hub>,
    agent_id: String,
    turn: u32,
    reason: TurnOfferReason,
) -> Result<()> {
    hub.claim_offer(&agent_id, turn, reason).map_err(ui_error)
}

/// An approver moves a queued turn whose author is away to the end of the queue.
#[tauri::command]
async fn move_queued_to_end(
    hub: State<'_, Hub>,
    desktop: State<'_, DesktopHost>,
    agent_id: String,
    message_id: String,
) -> Result<()> {
    let command = Command::MoveQueuedToEnd {
        agent_id,
        message_id,
    };
    on_shared(&hub, &desktop, command).await.map(drop)
}

/// Whether scheduled turns whose person is away run on the host's keys.
#[tauri::command]
async fn set_away_runs(
    hub: State<'_, Hub>,
    desktop: State<'_, DesktopHost>,
    project_id: String,
    away_runs: AwayRuns,
) -> Result<()> {
    let mut policy = hub.project_policy(&project_id).map_err(ui_error)?;
    policy.away_runs = away_runs;
    let command = Command::SetProjectPolicy {
        project: project_id,
        policy,
    };
    on_shared(&hub, &desktop, command).await.map(drop)
}

/// Whether a shared project is listed for the members of its host, who may
/// then ask to join it, and the line that describes it there.
#[tauri::command]
async fn set_project_listed(
    hub: State<'_, Hub>,
    desktop: State<'_, DesktopHost>,
    project_id: String,
    listed: bool,
    description: Option<String>,
) -> Result<()> {
    let mut policy = hub.project_policy(&project_id).map_err(ui_error)?;
    policy.discoverable = listed;
    policy.description = description
        .map(|d| d.trim().to_owned())
        .filter(|d| !d.is_empty());
    let command = Command::SetProjectPolicy {
        project: project_id,
        policy,
    };
    on_shared(&hub, &desktop, command).await.map(drop)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn create_thread(
    hub: State<'_, Hub>,
    project_id: String,
    prompt: String,
    options: AgentOptions,
    attachments: Option<Vec<AttachmentUpload>>,
    share_with: Option<Vec<String>>,
    focus_file: Option<String>,
    target: Option<String>,
) -> Result<Value> {
    let command = Command::CreateThread {
        project_id,
        prompt,
        options,
        attachments: attachments.unwrap_or_default(),
        share_with: share_with.unwrap_or_default(),
        focus_file,
        base: None,
    };
    hub.call_on(target.as_deref(), command)
        .await
        .map_err(ui_error)
}

/// `mode` decides what happens while the agent works: steer (default) or queue.
/// Async so saving large attachments doesn't block the main thread.
#[tauri::command]
async fn send_message(
    hub: State<'_, Hub>,
    agent_id: String,
    text: String,
    mode: Option<MessageMode>,
    attachments: Option<Vec<AttachmentUpload>>,
    share_with: Option<Vec<String>>,
    focus_file: Option<String>,
) -> Result<Value> {
    let command = Command::SendMessage {
        agent_id,
        text,
        mode: mode.unwrap_or(MessageMode::Steer),
        attachments: attachments.unwrap_or_default(),
        share_with: share_with.unwrap_or_default(),
        focus_file,
    };
    on_runner(&hub, command).await
}

#[tauri::command]
async fn cancel_queued_message(
    hub: State<'_, Hub>,
    agent_id: String,
    message_id: String,
) -> Result<Value> {
    on_runner(
        &hub,
        Command::CancelQueuedMessage {
            agent_id,
            message_id,
        },
    )
    .await
}

/// "Interrupt now" on a waiting message: stop the current turn and run it next.
#[tauri::command]
async fn interrupt_with_message(
    hub: State<'_, Hub>,
    agent_id: String,
    message_id: String,
) -> Result<Value> {
    on_runner(
        &hub,
        Command::InterruptWith {
            agent_id,
            message_id,
        },
    )
    .await
}

#[tauri::command]
async fn retry_turn(hub: State<'_, Hub>, agent_id: String) -> Result<Value> {
    on_runner(&hub, Command::RetryTurn { agent_id }).await
}

#[tauri::command]
async fn resume_turn(hub: State<'_, Hub>, agent_id: String) -> Result<Value> {
    on_runner(&hub, Command::ResumeTurn { agent_id }).await
}

#[tauri::command]
async fn configure_agent(
    hub: State<'_, Hub>,
    agent_id: String,
    options: AgentOptions,
) -> Result<Value> {
    on_runner(&hub, Command::Configure { agent_id, options }).await
}

#[tauri::command]
async fn cancel_agent(hub: State<'_, Hub>, agent_id: String) -> Result<Value> {
    on_runner(&hub, Command::Cancel { agent_id }).await
}

#[tauri::command]
async fn archive_thread(hub: State<'_, Hub>, agent_id: String, archived: bool) -> Result<Value> {
    on_runner(&hub, Command::Archive { agent_id, archived }).await
}

#[tauri::command]
async fn delete_thread(hub: State<'_, Hub>, agent_id: String) -> Result<Value> {
    on_runner(&hub, Command::Delete { agent_id }).await
}

#[tauri::command]
async fn list_processes(hub: State<'_, Hub>, thread_id: Option<AgentId>) -> Result<Value> {
    on_runner(&hub, Command::ListProcesses { thread_id }).await
}

#[tauri::command]
async fn process_output(hub: State<'_, Hub>, process_id: String) -> Result<Value> {
    on_runner(&hub, Command::ProcessOutput { process_id }).await
}

#[tauri::command]
async fn stop_process(hub: State<'_, Hub>, process_id: String) -> Result<Value> {
    on_runner(&hub, Command::StopProcess { process_id }).await
}

#[tauri::command]
async fn write_process_input(
    hub: State<'_, Hub>,
    process_id: String,
    text: String,
) -> Result<Value> {
    on_runner(&hub, Command::WriteProcessInput { process_id, text }).await
}

#[tauri::command]
async fn resize_process(
    hub: State<'_, Hub>,
    process_id: String,
    cols: u16,
    rows: u16,
) -> Result<Value> {
    on_runner(
        &hub,
        Command::ResizeProcess {
            process_id,
            cols,
            rows,
        },
    )
    .await
}

#[tauri::command]
async fn open_terminal(hub: State<'_, Hub>, thread_id: AgentId) -> Result<Value> {
    on_runner(&hub, Command::OpenTerminal { thread_id }).await
}

#[tauri::command]
async fn share_terminal(hub: State<'_, Hub>, process_id: String, shared: bool) -> Result<Value> {
    on_runner(&hub, Command::ShareTerminal { process_id, shared }).await
}

#[tauri::command]
async fn pin_thread(hub: State<'_, Hub>, agent_id: String, pinned: bool) -> Result<Value> {
    on_runner(&hub, Command::Pin { agent_id, pinned }).await
}

/// A project's folders: this Mac's own, or a joined project's as its host
/// last said them, which keeps them on view while it's offline.
#[tauri::command]
async fn folders(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
) -> Result<Vec<ThreadFolder>> {
    if let Some(folders) = hub.joined_folders(&project_id) {
        return Ok(folders);
    }
    off_main(&engine, move |engine| engine.folders(&project_id)).await
}

#[tauri::command]
async fn create_folder(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
    name: String,
    parent_id: Option<String>,
) -> Result<ThreadFolder> {
    let command = Command::CreateFolder {
        project: project_id.clone(),
        name: name.clone(),
        parent_id: parent_id.clone(),
    };
    if let Some(answer) = on_joined(&hub, command).await {
        return answer;
    }
    off_main(&engine, move |engine| {
        engine.create_folder(&project_id, &name, parent_id.as_deref())
    })
    .await
}

#[tauri::command]
async fn rename_folder(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
    folder_id: String,
    name: String,
) -> Result<()> {
    let command = Command::RenameFolder {
        project: project_id.clone(),
        folder_id: folder_id.clone(),
        name: name.clone(),
    };
    if let Some(answer) = on_joined(&hub, command).await {
        return answer;
    }
    off_main(&engine, move |engine| {
        engine.rename_folder(&project_id, &folder_id, &name)
    })
    .await
}

#[tauri::command]
async fn move_folder(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
    folder_id: String,
    parent_id: Option<String>,
    index: usize,
) -> Result<()> {
    let command = Command::MoveFolder {
        project: project_id.clone(),
        folder_id: folder_id.clone(),
        parent_id: parent_id.clone(),
        index,
    };
    if let Some(answer) = on_joined(&hub, command).await {
        return answer;
    }
    off_main(&engine, move |engine| {
        engine.move_folder(&project_id, &folder_id, parent_id.as_deref(), index)
    })
    .await
}

#[tauri::command]
async fn delete_folder(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
    folder_id: String,
) -> Result<()> {
    let command = Command::DeleteFolder {
        project: project_id.clone(),
        folder_id: folder_id.clone(),
    };
    if let Some(answer) = on_joined(&hub, command).await {
        return answer;
    }
    engine
        .delete_folder(&project_id, &folder_id)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn move_thread_to_folder(
    hub: State<'_, Hub>,
    agent_id: String,
    folder_id: Option<String>,
) -> Result<Value> {
    on_runner(
        &hub,
        Command::MoveToFolder {
            agent_id,
            folder_id,
        },
    )
    .await
}

/// Grouping calls a model, so a joined project's threads are grouped on its
/// host, with its keys, as they start; members don't run a copy.
#[tauri::command]
async fn auto_group_threads(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
) -> Result<AutoGroupResult> {
    if hub.joined_folders(&project_id).is_some() {
        return Err("A shared project's threads are grouped on its host.".into());
    }
    engine
        .auto_group_threads(&project_id)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn rename_thread(hub: State<'_, Hub>, agent_id: String, title: String) -> Result<Value> {
    on_runner(&hub, Command::Rename { agent_id, title }).await
}

#[tauri::command]
async fn fork_thread(hub: State<'_, Hub>, agent_id: String, turn: u32) -> Result<Value> {
    on_runner(&hub, Command::Fork { agent_id, turn }).await
}

#[tauri::command]
async fn resolve_permission(
    hub: State<'_, Hub>,
    request_id: String,
    decision: PermissionDecision,
) -> Result<Value> {
    on_runner(
        &hub,
        Command::ResolvePermission {
            request_id,
            decision,
        },
    )
    .await
}

/// `answers: null` skips the questions.
#[tauri::command]
async fn answer_question(
    hub: State<'_, Hub>,
    request_id: String,
    answers: Option<Vec<QuestionAnswer>>,
) -> Result<Value> {
    on_runner(
        &hub,
        Command::AnswerQuestion {
            request_id,
            answers,
        },
    )
    .await
}

// ---- Scheduled threads (docs/scheduled-threads.md) ------------------------

/// A thread that starts once `request.trigger` is met.
#[tauri::command]
async fn schedule_thread(
    hub: State<'_, Hub>,
    project_id: String,
    request: muon_core::protocol::ScheduleRequest,
    target: Option<String>,
) -> Result<Value> {
    let command = Command::ScheduleThread {
        project_id,
        request,
        base: None,
    };
    hub.call_on(target.as_deref(), command)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn update_schedule(
    hub: State<'_, Hub>,
    thread_id: String,
    edit: muon_core::protocol::ScheduleEdit,
) -> Result<Value> {
    on_runner(&hub, Command::UpdateSchedule { thread_id, edit }).await
}

/// Deletes a scheduled thread that hasn't started.
#[tauri::command]
async fn cancel_schedule(hub: State<'_, Hub>, thread_id: String) -> Result<Value> {
    on_runner(&hub, Command::CancelSchedule { thread_id }).await
}

/// Drops a reminder an agent set, before it fires.
#[tauri::command]
async fn cancel_reminder(
    hub: State<'_, Hub>,
    thread_id: String,
    reminder_id: String,
) -> Result<Value> {
    let command = Command::CancelReminder {
        thread_id,
        reminder_id,
    };
    on_runner(&hub, command).await
}

/// Starts a scheduled thread now, whatever it waits for.
#[tauri::command]
async fn run_now(hub: State<'_, Hub>, thread_id: String) -> Result<Value> {
    on_runner(&hub, Command::RunNow { thread_id }).await
}

/// `edit: null` cancels an agent's proposal; an edit (maybe empty) confirms it.
#[tauri::command]
async fn resolve_schedule_proposal(
    hub: State<'_, Hub>,
    proposal_id: String,
    edit: Option<muon_core::protocol::ScheduleEdit>,
) -> Result<Value> {
    on_runner(&hub, Command::ResolveScheduleProposal { proposal_id, edit }).await
}

// ---- Recurring schedules (docs/scheduled-threads.md §9) -------------------

/// A project's recurring schedules: this Mac's own, or a joined project's
/// as its host last said them.
#[tauri::command]
async fn recurring_schedules(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
) -> Result<Vec<RecurringSchedule>> {
    if let Some(schedules) = hub.joined_recurring(&project_id) {
        return Ok(schedules);
    }
    off_main(&engine, move |engine| {
        engine.recurring_schedules(&project_id)
    })
    .await
}

#[tauri::command]
async fn create_recurring_schedule(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
    request: RecurringRequest,
) -> Result<RecurringSchedule> {
    let command = Command::CreateRecurring {
        project: project_id.clone(),
        request: request.clone(),
    };
    if let Some(answer) = on_joined(&hub, command).await {
        return answer;
    }
    off_main(&engine, move |engine| {
        engine.create_recurring(&project_id, request)
    })
    .await
}

#[tauri::command]
async fn update_recurring_schedule(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
    schedule_id: String,
    request: RecurringRequest,
) -> Result<RecurringSchedule> {
    let command = Command::UpdateRecurring {
        project: project_id.clone(),
        schedule_id: schedule_id.clone(),
        request: request.clone(),
    };
    if let Some(answer) = on_joined(&hub, command).await {
        return answer;
    }
    off_main(&engine, move |engine| {
        engine.update_recurring(&project_id, &schedule_id, request)
    })
    .await
}

#[tauri::command]
async fn set_recurring_schedule_enabled(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
    schedule_id: String,
    enabled: bool,
) -> Result<()> {
    let command = Command::SetRecurringEnabled {
        project: project_id.clone(),
        schedule_id: schedule_id.clone(),
        enabled,
    };
    if let Some(answer) = on_joined(&hub, command).await {
        return answer;
    }
    off_main(&engine, move |engine| {
        engine.set_recurring_enabled(&project_id, &schedule_id, enabled)
    })
    .await
}

/// The threads it started stay.
#[tauri::command]
async fn delete_recurring_schedule(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
    schedule_id: String,
) -> Result<()> {
    let command = Command::DeleteRecurring {
        project: project_id.clone(),
        schedule_id: schedule_id.clone(),
    };
    if let Some(answer) = on_joined(&hub, command).await {
        return answer;
    }
    off_main(&engine, move |engine| {
        engine.delete_recurring(&project_id, &schedule_id)
    })
    .await
}

/// Starts a run now; the next one stays when it was. Returns the thread.
#[tauri::command]
async fn run_recurring_now(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
    schedule_id: String,
) -> Result<AgentId> {
    let command = Command::RunRecurringNow {
        project: project_id.clone(),
        schedule_id: schedule_id.clone(),
    };
    if let Some(answer) = on_joined(&hub, command).await {
        return answer;
    }
    engine
        .run_recurring_now(&project_id, &schedule_id)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn skip_next_recurring_run(
    hub: State<'_, Hub>,
    engine: State<'_, Engine>,
    project_id: String,
    schedule_id: String,
) -> Result<()> {
    let command = Command::SkipNextRecurring {
        project: project_id.clone(),
        schedule_id: schedule_id.clone(),
    };
    if let Some(answer) = on_joined(&hub, command).await {
        return answer;
    }
    off_main(&engine, move |engine| {
        engine.skip_next_recurring(&project_id, &schedule_id)
    })
    .await
}

/// The user edited an agent's task list; the agent hears about it at its next step.
#[tauri::command]
async fn edit_tasks(hub: State<'_, Hub>, agent_id: String, ops: Vec<TaskOp>) -> Result<Value> {
    on_runner(&hub, Command::EditTasks { agent_id, ops }).await
}

#[tauri::command]
async fn submit_widget(
    hub: State<'_, Hub>,
    agent_id: String,
    widget_id: String,
    values: serde_json::Map<String, Value>,
) -> Result<Value> {
    on_runner(
        &hub,
        Command::SubmitWidget {
            agent_id,
            widget_id,
            values,
        },
    )
    .await
}

/// The user dismissed a pinned widget; its agent hears about it at its next step.
#[tauri::command]
async fn dismiss_widget(hub: State<'_, Hub>, agent_id: String, widget_id: String) -> Result<Value> {
    on_runner(
        &hub,
        Command::DismissWidget {
            agent_id,
            widget_id,
        },
    )
    .await
}

/// Suggests a layout to everyone in a shared project; it's recorded in the thread.
#[tauri::command]
async fn share_layout(
    hub: State<'_, Hub>,
    agent_id: String,
    title: String,
    spec: muon_core::protocol::LayoutSpec,
) -> Result<Value> {
    on_runner(
        &hub,
        Command::ShareLayout {
            agent_id,
            title,
            spec,
        },
    )
    .await
}

#[tauri::command]
async fn run_widget_command(
    hub: State<'_, Hub>,
    agent_id: String,
    widget_id: String,
    command: String,
) -> Result<Value> {
    on_runner(
        &hub,
        Command::RunWidgetCommand {
            agent_id,
            widget_id,
            command,
        },
    )
    .await
}

#[tauri::command]
async fn list_changes(hub: State<'_, Hub>, agent_id: String) -> Result<Value> {
    on_runner(&hub, Command::Changes { agent_id }).await
}

#[tauri::command]
async fn file_versions(hub: State<'_, Hub>, agent_id: String, path: String) -> Result<Value> {
    on_runner(&hub, Command::FileVersions { agent_id, path }).await
}

#[tauri::command]
async fn turn_changes(hub: State<'_, Hub>, agent_id: String, turn: u32) -> Result<Value> {
    on_runner(&hub, Command::TurnChanges { agent_id, turn }).await
}

#[tauri::command]
async fn turn_file_versions(
    hub: State<'_, Hub>,
    agent_id: String,
    turn: u32,
    path: String,
) -> Result<Value> {
    on_runner(
        &hub,
        Command::TurnFileVersions {
            agent_id,
            turn,
            path,
        },
    )
    .await
}

#[tauri::command]
async fn discard_file_changes(
    hub: State<'_, Hub>,
    agent_id: String,
    path: String,
) -> Result<Value> {
    on_runner(&hub, Command::DiscardFileChanges { agent_id, path }).await
}

#[tauri::command]
async fn list_files(hub: State<'_, Hub>, agent_id: String) -> Result<Value> {
    on_runner(&hub, Command::ListFiles { agent_id }).await
}

/// The threads and projects the calling window shows, whose folders are
/// watched for `filesChanged` instead of what it showed before. Shared
/// hosts tell what changes in their threads.
#[tauri::command]
async fn watch_files(
    window: tauri::Window,
    engine: State<'_, Engine>,
    threads: Vec<AgentId>,
    projects: Vec<String>,
) -> Result<()> {
    let window = window.label().to_owned();
    off_main(&engine, move |engine| {
        engine.watch_files(&window, threads, projects);
        Ok(())
    })
    .await
}

#[tauri::command]
async fn read_file(hub: State<'_, Hub>, agent_id: String, path: String) -> Result<Value> {
    on_runner(&hub, Command::ReadFile { agent_id, path }).await
}

#[tauri::command]
async fn search_code(
    hub: State<'_, Hub>,
    agent_id: String,
    query: String,
    options: SearchOptions,
) -> Result<Value> {
    on_runner(
        &hub,
        Command::SearchCode {
            agent_id,
            query,
            options,
        },
    )
    .await
}

#[tauri::command]
async fn read_asset(hub: State<'_, Hub>, agent_id: String, path: String) -> Result<Value> {
    on_runner(&hub, Command::ReadAsset { agent_id, path }).await
}

#[tauri::command]
async fn list_artifacts(hub: State<'_, Hub>, agent_id: String) -> Result<Value> {
    on_runner(&hub, Command::ListArtifacts { agent_id }).await
}

#[tauri::command]
async fn delete_artifact(hub: State<'_, Hub>, agent_id: String, path: String) -> Result<Value> {
    on_runner(&hub, Command::DeleteArtifact { agent_id, path }).await
}

#[tauri::command]
async fn commit_thread(hub: State<'_, Hub>, agent_id: String, message: String) -> Result<Value> {
    on_runner(&hub, Command::Commit { agent_id, message }).await
}

/// Merge: the thread's agent gets the branch ready, then Muon merges it.
#[tauri::command]
async fn merge_thread(hub: State<'_, Hub>, agent_id: String) -> Result<Value> {
    on_runner(&hub, Command::Merge { agent_id }).await
}

/// "Merge anyway": merges now, without the agent.
#[tauri::command]
async fn merge_now(hub: State<'_, Hub>, agent_id: String) -> Result<Value> {
    on_runner(&hub, Command::MergeNow { agent_id }).await
}

#[tauri::command]
async fn cancel_merge(hub: State<'_, Hub>, agent_id: String) -> Result<Value> {
    on_runner(&hub, Command::CancelMerge { agent_id }).await
}

/// Update: the thread's agent brings the project branch's new commits in.
#[tauri::command]
async fn update_thread(hub: State<'_, Hub>, agent_id: String) -> Result<Value> {
    on_runner(&hub, Command::UpdateThread { agent_id }).await
}

#[tauri::command]
fn models(engine: State<Engine>) -> Vec<ModelInfo> {
    engine.models()
}

#[tauri::command]
async fn settings(engine: State<'_, Engine>) -> Result<Settings> {
    off_main(&engine, |engine| Ok(engine.settings())).await
}

#[tauri::command]
async fn set_defaults(engine: State<'_, Engine>, defaults: AgentOptions) -> Result<()> {
    off_main(&engine, move |engine| engine.set_defaults(defaults)).await
}

#[tauri::command]
async fn preferences(engine: State<'_, Engine>) -> Result<Preferences> {
    off_main(&engine, |engine| Ok(engine.preferences())).await
}

/// The waiting threads that wait on you, by your role and whom each
/// question is for, as the window works them out: the Dock counts only these.
#[tauri::command]
fn set_waiting_on_you(thread_ids: Vec<AgentId>) {
    #[cfg(target_os = "macos")]
    crate::dock::set_waiting_on_you(thread_ids.into_iter().collect());
    #[cfg(not(target_os = "macos"))]
    let _ = thread_ids;
}

/// `value: null` removes the setting from the file (back to its default).
#[tauri::command]
async fn set_preference(
    engine: State<'_, Engine>,
    key: String,
    value: Option<serde_json::Value>,
) -> Result<Preferences> {
    let preferences = off_main(&engine, move |engine| engine.set_preference(&key, value)).await;
    #[cfg(target_os = "macos")]
    crate::dock::refresh();
    preferences
}

#[tauri::command]
async fn write_preferences_file(engine: State<'_, Engine>, text: String) -> Result<Preferences> {
    let preferences = off_main(&engine, move |engine| engine.write_preferences_file(&text)).await;
    #[cfg(target_os = "macos")]
    crate::dock::refresh();
    preferences
}

#[tauri::command]
fn providers(engine: State<Engine>) -> Vec<ProviderSummary> {
    engine.providers()
}

/// Every model profile, with what each tier resolves to now.
#[tauri::command]
async fn model_profiles(engine: State<'_, Engine>) -> Result<Vec<ModelProfileSummary>> {
    off_main(&engine, |engine| Ok(engine.model_profiles())).await
}

/// Starts fresh balance requests; they arrive as `providerLimitsChanged`.
#[tauri::command]
fn provider_limits(engine: State<Engine>) -> Vec<ProviderLimits> {
    engine.provider_limits()
}

/// An empty key removes the saved one.
#[tauri::command]
async fn set_provider_key(
    engine: State<'_, Engine>,
    provider_id: String,
    key: String,
) -> Result<()> {
    off_main(&engine, move |engine| {
        engine.set_provider_key(&provider_id, &key)
    })
    .await
}

/// An empty command removes it.
#[tauri::command]
async fn set_key_command(
    engine: State<'_, Engine>,
    provider_id: String,
    command: String,
) -> Result<()> {
    off_main(&engine, move |engine| {
        engine.set_key_command(&provider_id, &command)
    })
    .await
}

/// What the command printed, as `sk-…abcd`.
#[tauri::command]
async fn test_key_command(
    engine: State<'_, Engine>,
    provider_id: String,
    command: String,
) -> Result<String> {
    engine
        .test_key_command(&provider_id, &command)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn install_provider(engine: State<'_, Engine>, json: String) -> Result<ProviderSummary> {
    off_main(&engine, move |engine| engine.install_provider(&json)).await
}

#[tauri::command]
async fn remove_provider(engine: State<'_, Engine>, id: String) -> Result<()> {
    off_main(&engine, move |engine| engine.remove_provider(&id)).await
}

#[tauri::command]
async fn reload_providers(engine: State<'_, Engine>) -> Result<Vec<ProviderSummary>> {
    off_main(&engine, |engine| Ok(engine.reload_providers())).await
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
async fn extensions(
    engine: State<'_, Engine>,
    project_id: Option<String>,
) -> Result<ExtensionList> {
    off_main(&engine, move |engine| {
        engine.extensions(project_id.as_deref())
    })
    .await
}

#[tauri::command]
async fn extension_detail(
    engine: State<'_, Engine>,
    id: String,
    project_id: Option<String>,
) -> Result<ExtensionDetail> {
    off_main(&engine, move |engine| {
        engine.extension_detail(&id, project_id.as_deref())
    })
    .await
}

#[tauri::command]
async fn extension_contributions(
    engine: State<'_, Engine>,
    project_id: Option<String>,
) -> Result<UiContributions> {
    off_main(&engine, move |engine| {
        engine.extension_contributions(project_id.as_deref())
    })
    .await
}

/// With `project_id`, sets that project's override instead of the global flag.
#[tauri::command]
async fn extension_set_enabled(
    engine: State<'_, Engine>,
    id: String,
    enabled: bool,
    project_id: Option<String>,
) -> Result<()> {
    off_main(&engine, move |engine| {
        engine.extension_set_enabled(&id, enabled, project_id.as_deref())
    })
    .await
}

#[tauri::command]
async fn extension_uninstall(engine: State<'_, Engine>, id: String) -> Result<()> {
    off_main(&engine, move |engine| engine.extension_uninstall(&id)).await
}

/// `id: null` reloads every dev extension.
#[tauri::command]
async fn extension_reload(engine: State<'_, Engine>, id: Option<String>) -> Result<()> {
    off_main(&engine, move |engine| {
        engine.extension_reload(id.as_deref())
    })
    .await
}

#[tauri::command]
async fn extension_set_safe_mode(engine: State<'_, Engine>, on: bool) -> Result<()> {
    off_main(&engine, move |engine| engine.extension_set_safe_mode(on)).await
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
async fn mcp_servers(
    engine: State<'_, Engine>,
    project_id: String,
) -> Result<Vec<McpServerStatus>> {
    off_main(&engine, move |engine| engine.mcp_servers(&project_id)).await
}

#[tauri::command]
async fn set_mcp_server_approval(
    engine: State<'_, Engine>,
    project_id: String,
    name: String,
    approved: bool,
) -> Result<()> {
    off_main(&engine, move |engine| {
        engine.set_mcp_server_approval(&project_id, &name, approved)
    })
    .await
}

/// Adds a server to the project's `.mcp.json` or for all projects.
#[tauri::command]
async fn add_mcp_server(
    engine: State<'_, Engine>,
    project_id: String,
    add: muon_core::protocol::McpServerAdd,
) -> Result<()> {
    off_main(&engine, move |engine| {
        engine.add_mcp_server(&project_id, add)
    })
    .await
}

/// `add: null` cancels an agent's `add_mcp_server`; otherwise adds it as
/// given, on the runner whose agent proposed it.
#[tauri::command]
async fn resolve_mcp_server_proposal(
    hub: State<'_, Hub>,
    proposal_id: String,
    add: Option<muon_core::protocol::McpServerAdd>,
) -> Result<Value> {
    on_runner(&hub, Command::ResolveMcpServerProposal { proposal_id, add }).await
}

/// Claude Code's user-scope MCP servers, for importing; the file is only read.
#[tauri::command]
async fn claude_code_mcp_servers(engine: State<'_, Engine>) -> Result<Option<Value>> {
    off_main(&engine, |engine| engine.claude_code_mcp_servers()).await
}

#[tauri::command]
async fn project_hooks(
    engine: State<'_, Engine>,
    project_id: String,
) -> Result<Vec<ProjectHookFileStatus>> {
    off_main(&engine, move |engine| engine.project_hooks(&project_id)).await
}

#[tauri::command]
async fn set_project_hooks_approval(
    engine: State<'_, Engine>,
    project_id: String,
    file: String,
    approved: bool,
) -> Result<()> {
    off_main(&engine, move |engine| {
        engine.set_project_hooks_approval(&project_id, &file, approved)
    })
    .await
}

#[tauri::command]
async fn extension_apply_preset(
    engine: State<'_, Engine>,
    id: String,
    preset_id: String,
    project_id: String,
) -> Result<()> {
    off_main(&engine, move |engine| {
        engine.extension_apply_preset(&id, &preset_id, &project_id)
    })
    .await
}

#[tauri::command]
async fn extension_storage(
    engine: State<'_, Engine>,
    id: String,
    op: StorageOp,
) -> Result<serde_json::Value> {
    off_main(&engine, move |engine| engine.extension_storage(&id, op)).await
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
async fn extension_setting(
    engine: State<'_, Engine>,
    id: String,
    key: String,
) -> Result<serde_json::Value> {
    off_main(&engine, move |engine| engine.extension_setting(&id, &key)).await
}

#[tauri::command]
async fn extension_set_setting(
    engine: State<'_, Engine>,
    id: String,
    key: String,
    value: serde_json::Value,
) -> Result<()> {
    off_main(&engine, move |engine| {
        engine.extension_set_setting(&id, &key, value)
    })
    .await
}

#[tauri::command]
async fn extension_agents(
    engine: State<'_, Engine>,
    id: String,
    call: ExtensionAgentCall,
) -> Result<serde_json::Value> {
    engine.extension_agents(&id, call).await.map_err(ui_error)
}

/// Reads every open project's overrides.
#[tauri::command]
async fn extension_projects(engine: State<'_, Engine>, id: String) -> Result<Vec<String>> {
    off_main(&engine, move |engine| engine.extension_projects(&id)).await
}

/// Checking the grants of an extension that is off globally reads every project's overrides.
#[tauri::command]
async fn extension_set_code_hooks(
    engine: State<'_, Engine>,
    id: String,
    hooks: Vec<CodeHookRegistration>,
) -> Result<()> {
    off_main(&engine, move |engine| {
        engine.extension_set_code_hooks(&id, hooks)
    })
    .await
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
async fn extensions_marketplaces(
    engine: State<'_, Engine>,
) -> Result<Vec<MarketplaceSourceSummary>> {
    off_main(&engine, |engine| engine.marketplaces()).await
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
async fn remove_marketplace(engine: State<'_, Engine>, id: String) -> Result<()> {
    off_main(&engine, move |engine| engine.remove_marketplace(&id)).await
}

#[tauri::command]
async fn set_marketplace_enabled(
    engine: State<'_, Engine>,
    id: String,
    enabled: bool,
) -> Result<()> {
    off_main(&engine, move |engine| {
        engine.set_marketplace_enabled(&id, enabled)
    })
    .await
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
async fn external_agents(
    engine: State<'_, Engine>,
    project_id: Option<String>,
) -> Result<Vec<ExternalAgentSummary>> {
    off_main(&engine, move |engine| {
        Ok(engine.external_agents(project_id.as_deref()))
    })
    .await
}

#[tauri::command]
async fn remove_participant(
    engine: State<'_, Engine>,
    agent_id: String,
    participant_id: String,
) -> Result<()> {
    off_main(&engine, move |engine| {
        engine.remove_participant(&agent_id, &participant_id)
    })
    .await
}

#[tauri::command]
async fn set_external_agent_token(
    engine: State<'_, Engine>,
    id: String,
    token: Option<String>,
) -> Result<()> {
    off_main(&engine, move |engine| {
        engine.set_external_agent_token(&id, token.as_deref())
    })
    .await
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
async fn set_external_file_access(
    engine: State<'_, Engine>,
    project_id: String,
    agent_id: String,
    access: Option<muon_core::protocol::FileAccess>,
    allow: Vec<String>,
) -> Result<()> {
    off_main(&engine, move |engine| {
        engine.set_external_file_access(&project_id, &agent_id, access, allow)
    })
    .await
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
async fn accept_external_agent_endpoint(engine: State<'_, Engine>, id: String) -> Result<()> {
    off_main(&engine, move |engine| {
        engine.accept_external_agent_endpoint(&id)
    })
    .await
}

#[tauri::command]
async fn set_external_agent_contact(
    engine: State<'_, Engine>,
    project_id: String,
    agent_id: String,
    contact: Option<muon_core::protocol::AgentContact>,
) -> Result<()> {
    off_main(&engine, move |engine| {
        engine.set_external_agent_contact(&project_id, &agent_id, contact)
    })
    .await
}

// ---- Git panel ------------------------------------------------------------
// The project's own repository on this machine, so these call the local engine.

#[tauri::command]
async fn git_branches(
    engine: State<'_, Engine>,
    project_id: String,
) -> Result<muon_core::protocol::GitBranches> {
    engine.git_branches(&project_id).await.map_err(ui_error)
}

#[tauri::command]
async fn git_log(
    engine: State<'_, Engine>,
    project_id: String,
    rev: String,
    skip: usize,
    limit: usize,
) -> Result<muon_core::protocol::GitLog> {
    engine
        .git_log(&project_id, &rev, skip, limit)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn git_commit_files(
    engine: State<'_, Engine>,
    project_id: String,
    rev: String,
) -> Result<muon_core::protocol::GitCommitFiles> {
    engine
        .git_commit_files(&project_id, &rev)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn git_compare(
    engine: State<'_, Engine>,
    project_id: String,
    base: String,
    head: String,
) -> Result<muon_core::protocol::GitComparison> {
    engine
        .git_compare(&project_id, &base, &head)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn git_file_versions(
    engine: State<'_, Engine>,
    project_id: String,
    from: Option<String>,
    to: String,
    path: String,
) -> Result<muon_core::protocol::FileVersions> {
    engine
        .git_file_versions(&project_id, from.as_deref(), &to, &path)
        .await
        .map_err(ui_error)
}

#[tauri::command]
async fn git_fetch(engine: State<'_, Engine>, project_id: String) -> Result<()> {
    engine.git_fetch(&project_id).await.map_err(ui_error)
}

/// Pushes to `origin` when asked: the UI asks the user first.
#[tauri::command]
async fn create_branch(
    engine: State<'_, Engine>,
    thread_id: String,
    request: muon_core::protocol::CreateBranch,
) -> Result<muon_core::protocol::CreateBranchOutcome> {
    engine
        .create_branch(&thread_id, &request)
        .await
        .map_err(ui_error)
}

/// A thread whose worktree starts at `base`, any branch or commit, on this machine.
#[tauri::command]
async fn create_thread_from(
    engine: State<'_, Engine>,
    project_id: String,
    prompt: String,
    options: AgentOptions,
    base: String,
) -> Result<AgentId> {
    let thread = muon_core::NewThread::new(&project_id, &prompt, options);
    engine
        .create_thread_from(thread, &base)
        .await
        .map_err(ui_error)
}
