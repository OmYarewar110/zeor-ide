use serde::Serialize;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, State};
use zeor_core::agent_runtime::modes::AgentMode;
use zeor_core::agent_runtime::{AgentOrchestrator, TurnExtras};
use zeor_core::ai_providers::adapters::{ChatMessage, ConnectionCheckResult};
use zeor_core::ai_providers::config::{
    default_config_dir, ProviderConfig, ProviderPreset, ProviderSummary,
};
use zeor_core::ai_providers::AiProviderManager;
use zeor_core::artifacts::{decode_base64, ArtifactManager, ArtifactRecord, SaveArtifactInput};
use zeor_core::checkpoints::{
    CheckpointDiffDetail, CheckpointManager, CheckpointRecord, RollbackOutcome,
};
use zeor_core::error::ZeorResult;
use zeor_core::evolve::{EvolveEngine, EvolveSnapshot};
use zeor_core::git_workflow::{
    git_checkout_branch, git_commit_and_push, git_create_worktree, git_init_repo,
    git_remove_worktree, git_status_snapshot, GitStatusSnapshot,
};
use zeor_core::mcp::{
    AgentPluginRecord, McpManager, McpRegistrySnapshot, McpServerRecord,
};
use zeor_core::memory::{ChatSessionRecord, MemoryManager};
use zeor_core::skills::{InstalledDiskSkill, SkillManager};
use zeor_core::terminal_pty::profiles::ShellProfile;
use zeor_core::terminal_pty::TerminalManager;
use zeor_core::usage::{UsageDashboardSnapshot, UsageManager};
use zeor_core::vision::{
    ScreenComparisonResult, ScreenshotRagEntry, VisionAnalyzeOutput, VisionConfig,
    VisionManager, VisionSnapshot,
};
use zeor_core::web_research::{
    fetch_webpage_markdown, search_web_realtime, WebPageContent, WebSearchResult,
};
use zeor_core::workspace_fs::projects::{ProjectTemplate, RecentProject};
use zeor_core::workspace_fs::search::SearchMatch;
use zeor_core::workspace_fs::tree::{FileBinaryPayload, FileNode};
use zeor_core::workspace_fs::WorkspaceManager;

pub struct AppState {
    pub providers: AiProviderManager,
    pub workspace: WorkspaceManager,
    pub terminals: TerminalManager,
    pub agent: AgentOrchestrator,
    pub skills: SkillManager,
    pub memory: MemoryManager,
    pub artifacts: ArtifactManager,
    pub mcp: McpManager,
    pub checkpoints: CheckpointManager,
    pub usage: UsageManager,
    pub evolve: EvolveEngine,
    pub vision: VisionManager,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvidersListResponse {
    pub providers: Vec<ProviderSummary>,
    pub active_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TerminalOutputPayload {
    session_id: String,
    data: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct TerminalExitPayload {
    session_id: String,
}

async fn run_blocking<T: Send + 'static, F: FnOnce(Arc<AppState>) -> ZeorResult<T> + Send + 'static>(
    state: &State<'_, Arc<AppState>>,
    f: F,
) -> ZeorResult<T> {
    let st = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || f(st))
        .await
        .map_err(|e| {
            zeor_core::error::ZeorError::new(
                "TASK_JOIN_ERROR",
                format!("Background worker failed: {e}"),
                false,
            )
        })?
}

// ── AI Providers ─────────────────────────────────────────────────────────────

#[tauri::command]
pub fn get_provider_presets(state: State<'_, std::sync::Arc<AppState>>) -> Vec<ProviderPreset> {
    state.providers.presets()
}

#[tauri::command]
pub fn list_providers(state: State<'_, std::sync::Arc<AppState>>) -> ProvidersListResponse {
    let (providers, active_id) = state.providers.list_summaries();
    ProvidersListResponse {
        providers,
        active_id,
    }
}

#[tauri::command]
pub fn save_provider(
    state: State<'_, std::sync::Arc<AppState>>,
    config: ProviderConfig,
    set_active: bool,
) -> ZeorResult<ProviderSummary> {
    state.providers.save_provider(config, set_active)
}

#[tauri::command]
pub fn set_active_provider(state: State<'_, std::sync::Arc<AppState>>, id: String) -> ZeorResult<()> {
    state.providers.set_active_provider(&id)
}

#[tauri::command]
pub fn delete_provider(state: State<'_, std::sync::Arc<AppState>>, id: String) -> ZeorResult<()> {
    state.providers.delete_provider(&id)
}

#[tauri::command]
pub async fn test_provider_connection(
    state: State<'_, std::sync::Arc<AppState>>,
    config: ProviderConfig,
) -> ZeorResult<ConnectionCheckResult> {
    state.providers.test_connection(&config).await
}

// ── Workspace & Filesystem ───────────────────────────────────────────────────

#[tauri::command]
pub fn list_recent_projects(state: State<'_, std::sync::Arc<AppState>>) -> ZeorResult<Vec<RecentProject>> {
    state.workspace.list_recent_projects()
}

#[tauri::command]
pub fn create_project(
    state: State<'_, std::sync::Arc<AppState>>,
    parent_dir: String,
    name: String,
    template: ProjectTemplate,
) -> ZeorResult<String> {
    let created = state.workspace.create_project(&parent_dir, &name, template)?;
    Ok(created.to_string_lossy().to_string())
}

#[tauri::command]
pub async fn open_workspace(
    app: AppHandle,
    state: State<'_, std::sync::Arc<AppState>>,
    path: String,
) -> ZeorResult<String> {
    run_blocking(&state, move |st| {
        let app_handle = app.clone();
        let app_term = app.clone();
        st.terminals.set_harness_sink(move |data| {
            let _ = app_term.emit(
                "terminal:output",
                TerminalOutputPayload {
                    session_id: "zeor-harness".to_string(),
                    data,
                },
            );
        });
        let opened = st.workspace.open_workspace(&path, move || {
            let _ = app_handle.emit("workspace:fs_changed", ());
        })?;
        st.vision.bind_workspace(&opened);
        Ok(opened.to_string_lossy().to_string())
    })
    .await
}

#[tauri::command]
pub async fn read_tree(
    state: State<'_, std::sync::Arc<AppState>>,
    include_ignored: bool,
) -> ZeorResult<Vec<FileNode>> {
    run_blocking(&state, move |st| st.workspace.read_tree(include_ignored)).await
}

#[tauri::command]
pub fn read_file(state: State<'_, std::sync::Arc<AppState>>, path: String) -> ZeorResult<String> {
    state.workspace.read_file(&path)
}

#[tauri::command]
pub fn read_file_binary(state: State<'_, std::sync::Arc<AppState>>, path: String) -> ZeorResult<FileBinaryPayload> {
    state.workspace.read_file_binary(&path)
}

#[tauri::command]
pub fn write_file(state: State<'_, std::sync::Arc<AppState>>, path: String, content: String) -> ZeorResult<String> {
    let written = state.workspace.write_file(&path, &content)?;
    Ok(written.to_string_lossy().to_string())
}

#[tauri::command]
pub fn create_entry(
    state: State<'_, std::sync::Arc<AppState>>,
    path: String,
    is_dir: bool,
) -> ZeorResult<String> {
    let created = state.workspace.create_entry(&path, is_dir)?;
    Ok(created.to_string_lossy().to_string())
}

#[tauri::command]
pub fn rename_entry(
    state: State<'_, std::sync::Arc<AppState>>,
    from: String,
    to: String,
) -> ZeorResult<String> {
    let renamed = state.workspace.rename_entry(&from, &to)?;
    Ok(renamed.to_string_lossy().to_string())
}

#[tauri::command]
pub fn delete_entry(state: State<'_, std::sync::Arc<AppState>>, path: String) -> ZeorResult<()> {
    state.workspace.delete_entry(&path)
}

#[tauri::command]
pub async fn search_workspace(
    state: State<'_, std::sync::Arc<AppState>>,
    query: String,
    max_results: Option<usize>,
) -> ZeorResult<Vec<SearchMatch>> {
    run_blocking(&state, move |st| {
        st.workspace.search(&query, max_results.unwrap_or(100))
    })
    .await
}

// ── Integrated PTY Terminal ──────────────────────────────────────────────────

#[tauri::command]
pub async fn list_shell_profiles(
    state: State<'_, std::sync::Arc<AppState>>,
) -> ZeorResult<Vec<ShellProfile>> {
    run_blocking(&state, move |st| Ok(st.terminals.list_profiles())).await
}

#[tauri::command]
pub fn spawn_terminal(
    app: AppHandle,
    state: State<'_, std::sync::Arc<AppState>>,
    profile_id: String,
    cols: u16,
    rows: u16,
) -> ZeorResult<String> {
    let cwd = state.workspace.active_root()?;
    let app_data = app.clone();
    let app_exit = app.clone();
    state.terminals.spawn_session(
        &profile_id,
        &cwd,
        cols,
        rows,
        move |session_id, data| {
            let _ = app_data.emit("terminal:output", TerminalOutputPayload { session_id, data });
        },
        move |session_id| {
            let _ = app_exit.emit("terminal:exit", TerminalExitPayload { session_id });
        },
    )
}

#[tauri::command]
pub fn write_terminal(
    state: State<'_, std::sync::Arc<AppState>>,
    session_id: String,
    data: String,
) -> ZeorResult<()> {
    state.terminals.write(&session_id, &data)
}

#[tauri::command]
pub fn resize_terminal(
    state: State<'_, std::sync::Arc<AppState>>,
    session_id: String,
    cols: u16,
    rows: u16,
) -> ZeorResult<()> {
    state.terminals.resize(&session_id, cols, rows)
}

#[tauri::command]
pub fn close_terminal(state: State<'_, std::sync::Arc<AppState>>, session_id: String) -> ZeorResult<()> {
    state.terminals.close(&session_id)
}

// ── Agent Runtime & Permission Modes ─────────────────────────────────────────

#[tauri::command]
pub fn get_agent_mode(state: State<'_, std::sync::Arc<AppState>>) -> AgentMode {
    state.agent.mode()
}

#[tauri::command]
pub fn set_agent_mode(state: State<'_, std::sync::Arc<AppState>>, mode: AgentMode) -> AgentMode {
    state.agent.set_mode(mode);
    mode
}

#[tauri::command]
pub fn resolve_tool_approval(
    state: State<'_, std::sync::Arc<AppState>>,
    request_id: String,
    approved: bool,
) -> bool {
    state.agent.resolve_approval(&request_id, approved)
}

#[tauri::command]
pub fn cancel_agent_turn(state: State<'_, std::sync::Arc<AppState>>) {
    state.agent.cancel_turn();
}

#[tauri::command]
pub async fn start_agent_turn(
    app: AppHandle,
    state: State<'_, std::sync::Arc<AppState>>,
    turn_id: String,
    thread_id: Option<String>,
    provider_id: Option<String>,
    history: Vec<ChatMessage>,
) -> ZeorResult<String> {
    let app_term = app.clone();
    state.terminals.set_harness_sink(move |data| {
        let _ = app_term.emit(
            "terminal:output",
            TerminalOutputPayload {
                session_id: "zeor-harness".to_string(),
                data,
            },
        );
    });
    let app_emit = app.clone();
    state
        .agent
        .run_turn_full(
            &turn_id,
            provider_id.as_deref(),
            history,
            &state.providers,
            &state.workspace,
            &state.skills,
            &state.memory,
            &state.artifacts,
            &state.mcp,
            TurnExtras {
                thread_id: thread_id.as_deref(),
                checkpoints: Some(&state.checkpoints),
                usage: Some(&state.usage),
                evolve: Some(&state.evolve),
                vision: Some(&state.vision),
                terminals: Some(&state.terminals),
            },
            move |ev| {
                let _ = app_emit.emit("agent:event", ev);
            },
        )
        .await
}

// ── Persistent Chat Sessions ─────────────────────────────────────────────────

#[tauri::command]
pub fn list_chat_sessions(state: State<'_, std::sync::Arc<AppState>>) -> ZeorResult<Vec<ChatSessionRecord>> {
    let root = state.workspace.active_root()?;
    Ok(state.memory.list_sessions(&root))
}

#[tauri::command]
pub fn save_chat_session(
    state: State<'_, std::sync::Arc<AppState>>,
    session: ChatSessionRecord,
) -> ZeorResult<Vec<ChatSessionRecord>> {
    let root = state.workspace.active_root()?;
    state.memory.save_session(&root, session)
}

#[tauri::command]
pub fn delete_chat_session(
    state: State<'_, std::sync::Arc<AppState>>,
    session_id: String,
) -> ZeorResult<Vec<ChatSessionRecord>> {
    let root = state.workspace.active_root()?;
    state.memory.delete_session(&root, &session_id)
}

#[tauri::command]
pub fn fork_chat_session(
    state: State<'_, std::sync::Arc<AppState>>,
    source_session_id: String,
    up_to_message_count: Option<usize>,
    custom_title: Option<String>,
) -> ZeorResult<ChatSessionRecord> {
    let root = state.workspace.active_root()?;
    state.memory.fork_session(
        &root,
        &source_session_id,
        up_to_message_count,
        custom_title.as_deref(),
    )
}

// ── Artifacts Vault ──────────────────────────────────────────────────────────

#[tauri::command]
pub fn list_artifacts(state: State<'_, std::sync::Arc<AppState>>) -> ZeorResult<Vec<ArtifactRecord>> {
    let root = state.workspace.active_root()?;
    Ok(state.artifacts.list(&root))
}

#[tauri::command]
pub fn save_artifact(
    state: State<'_, std::sync::Arc<AppState>>,
    artifact: SaveArtifactInput,
) -> ZeorResult<ArtifactRecord> {
    let root = state.workspace.active_root()?;
    state.artifacts.save(&root, artifact)
}

#[tauri::command]
pub fn delete_artifact(
    state: State<'_, std::sync::Arc<AppState>>,
    id: String,
) -> ZeorResult<Vec<ArtifactRecord>> {
    let root = state.workspace.active_root()?;
    state.artifacts.delete(&root, &id)
}

#[tauri::command]
pub fn export_artifact_to_workspace(
    state: State<'_, std::sync::Arc<AppState>>,
    id: String,
    target_path: Option<String>,
) -> ZeorResult<String> {
    let root = state.workspace.active_root()?;
    state
        .artifacts
        .export_to_workspace(&root, &id, target_path.as_deref())
}

// ── Live Web Research (Wigolo-modeled multi-engine) ──────────────────────────

#[tauri::command]
pub async fn web_search_query(
    state: State<'_, std::sync::Arc<AppState>>,
    query: String,
    max_results: Option<usize>,
) -> ZeorResult<Vec<WebSearchResult>> {
    search_web_realtime(state.agent.web_client(), &query, max_results.unwrap_or(8)).await
}

#[tauri::command]
pub async fn fetch_webpage_url(
    state: State<'_, std::sync::Arc<AppState>>,
    url: String,
    max_chars: Option<usize>,
) -> ZeorResult<WebPageContent> {
    fetch_webpage_markdown(state.agent.web_client(), &url, max_chars.unwrap_or(8000)).await
}

// ── MCP Servers, Plugins & Store ─────────────────────────────────────────────

#[tauri::command]
pub async fn get_mcp_registry(
    state: State<'_, std::sync::Arc<AppState>>,
) -> ZeorResult<McpRegistrySnapshot> {
    run_blocking(&state, move |st| Ok(st.mcp.snapshot())).await
}

#[tauri::command]
pub async fn refresh_mcp_store_from_github(
    state: State<'_, std::sync::Arc<AppState>>,
    query: Option<String>,
) -> ZeorResult<McpRegistrySnapshot> {
    state.mcp.refresh_marketplace(query.as_deref()).await
}

#[tauri::command]
pub async fn install_store_item(
    state: State<'_, std::sync::Arc<AppState>>,
    catalog_id: String,
) -> ZeorResult<McpRegistrySnapshot> {
    state.mcp.install_from_catalog(&catalog_id).await
}

#[tauri::command]
pub fn save_mcp_server(
    state: State<'_, std::sync::Arc<AppState>>,
    server: McpServerRecord,
) -> ZeorResult<McpRegistrySnapshot> {
    state.mcp.save_server(server)
}

#[tauri::command]
pub fn toggle_mcp_server(
    state: State<'_, std::sync::Arc<AppState>>,
    id: String,
    enabled: bool,
) -> ZeorResult<McpRegistrySnapshot> {
    state.mcp.toggle_server(&id, enabled)
}

#[tauri::command]
pub fn delete_mcp_server(
    state: State<'_, std::sync::Arc<AppState>>,
    id: String,
) -> ZeorResult<McpRegistrySnapshot> {
    state.mcp.delete_server(&id)
}

#[tauri::command]
pub async fn connect_mcp_server(
    state: State<'_, std::sync::Arc<AppState>>,
    id: String,
) -> ZeorResult<McpRegistrySnapshot> {
    state.mcp.connect_and_list_tools(&id).await
}

#[tauri::command]
pub fn save_agent_plugin(
    state: State<'_, std::sync::Arc<AppState>>,
    plugin: AgentPluginRecord,
) -> ZeorResult<McpRegistrySnapshot> {
    state.mcp.save_plugin(plugin)
}

#[tauri::command]
pub fn toggle_agent_plugin(
    state: State<'_, std::sync::Arc<AppState>>,
    id: String,
    enabled: bool,
) -> ZeorResult<McpRegistrySnapshot> {
    state.mcp.toggle_plugin(&id, enabled)
}

#[tauri::command]
pub fn delete_agent_plugin(
    state: State<'_, std::sync::Arc<AppState>>,
    id: String,
) -> ZeorResult<McpRegistrySnapshot> {
    state.mcp.delete_plugin(&id)
}

// ── Checkpoints, Git Workflow & Usage Telemetry ─────────────────────────────

#[tauri::command]
pub fn list_checkpoints(
    state: State<'_, std::sync::Arc<AppState>>,
    thread_id: Option<String>,
) -> ZeorResult<Vec<CheckpointRecord>> {
    let root = state.workspace.active_root()?;
    Ok(state.checkpoints.list_checkpoints(&root, thread_id.as_deref()))
}

#[tauri::command]
pub fn diff_checkpoint(
    state: State<'_, std::sync::Arc<AppState>>,
    checkpoint_id: String,
) -> ZeorResult<CheckpointDiffDetail> {
    let root = state.workspace.active_root()?;
    state.checkpoints.diff_checkpoint(&root, &checkpoint_id)
}

#[tauri::command]
pub fn rollback_checkpoint(
    state: State<'_, std::sync::Arc<AppState>>,
    checkpoint_id: String,
) -> ZeorResult<RollbackOutcome> {
    let root = state.workspace.active_root()?;
    state.checkpoints.rollback_checkpoint(&root, &checkpoint_id)
}

#[tauri::command]
pub async fn get_git_status(
    state: State<'_, std::sync::Arc<AppState>>,
) -> ZeorResult<GitStatusSnapshot> {
    run_blocking(&state, move |st| {
        let root = st.workspace.active_root()?;
        Ok(git_status_snapshot(&root))
    })
    .await
}

#[tauri::command]
pub fn git_init_workspace(state: State<'_, std::sync::Arc<AppState>>) -> ZeorResult<GitStatusSnapshot> {
    let root = state.workspace.active_root()?;
    git_init_repo(&root)
}

#[tauri::command]
pub fn git_checkout_workspace_branch(
    state: State<'_, std::sync::Arc<AppState>>,
    branch: String,
    create: bool,
) -> ZeorResult<GitStatusSnapshot> {
    let root = state.workspace.active_root()?;
    git_checkout_branch(&root, &branch, create)
}

#[tauri::command]
pub fn git_commit_workspace(
    state: State<'_, std::sync::Arc<AppState>>,
    message: String,
    push: bool,
) -> ZeorResult<GitStatusSnapshot> {
    let root = state.workspace.active_root()?;
    git_commit_and_push(&root, &message, push)
}

#[tauri::command]
pub fn git_create_workspace_worktree(
    state: State<'_, std::sync::Arc<AppState>>,
    branch: String,
) -> ZeorResult<String> {
    let root = state.workspace.active_root()?;
    let created = git_create_worktree(&root, &branch)?;
    Ok(created.to_string_lossy().to_string())
}

#[tauri::command]
pub fn git_remove_workspace_worktree(
    state: State<'_, std::sync::Arc<AppState>>,
    worktree_path: String,
) -> ZeorResult<GitStatusSnapshot> {
    let root = state.workspace.active_root()?;
    git_remove_worktree(&root, &worktree_path)
}

#[tauri::command]
pub fn get_usage_dashboard(state: State<'_, std::sync::Arc<AppState>>) -> UsageDashboardSnapshot {
    state.usage.snapshot()
}

#[tauri::command]
pub fn clear_usage_metrics(state: State<'_, std::sync::Arc<AppState>>) -> UsageDashboardSnapshot {
    state.usage.clear();
    state.usage.snapshot()
}

// ── Installed Disk & Workspace Skills Manager ────────────────────────────────

#[tauri::command]
pub async fn list_installed_skills(
    state: State<'_, std::sync::Arc<AppState>>,
) -> ZeorResult<Vec<InstalledDiskSkill>> {
    run_blocking(&state, move |st| {
        let root = st.workspace.active_root().ok();
        let list = st.skills.list_installed_disk_skills(root.as_deref());
        let mcp_snap = st.mcp.snapshot();
        st.evolve
            .sync_skills_from_disk_and_plugins(&list, &mcp_snap.plugins);
        Ok(list)
    })
    .await
}

#[tauri::command]
pub fn save_workspace_skill(
    state: State<'_, std::sync::Arc<AppState>>,
    name: String,
    description: String,
    body: String,
) -> ZeorResult<InstalledDiskSkill> {
    let root = state.workspace.active_root()?;
    let saved = state
        .skills
        .save_workspace_skill(&root, &name, &description, &body)?;
    let _ = state.evolve.upsert_skill(
        Some(&root),
        Some(&state.skills),
        &saved.name,
        &saved.description,
        &saved.body,
        Vec::new(),
        "user",
        false,
    );
    Ok(saved)
}

#[tauri::command]
pub fn toggle_disk_skill(
    state: State<'_, std::sync::Arc<AppState>>,
    path: String,
    enabled: bool,
) -> ZeorResult<Vec<InstalledDiskSkill>> {
    let root = state.workspace.active_root().ok();
    let list = state
        .skills
        .toggle_disk_skill(root.as_deref(), &path, enabled)?;
    let mcp_snap = state.mcp.snapshot();
    state
        .evolve
        .sync_skills_from_disk_and_plugins(&list, &mcp_snap.plugins);
    Ok(list)
}

#[tauri::command]
pub fn delete_disk_skill(
    state: State<'_, std::sync::Arc<AppState>>,
    path: String,
) -> ZeorResult<Vec<InstalledDiskSkill>> {
    let root = state.workspace.active_root().ok();
    let list = state.skills.delete_disk_skill(root.as_deref(), &path)?;
    let mcp_snap = state.mcp.snapshot();
    state
        .evolve
        .sync_skills_from_disk_and_plugins(&list, &mcp_snap.plugins);
    Ok(list)
}

// ── Separated Self-Evolving Vector RAG & Custom Tools ────────────────────────

#[tauri::command]
pub async fn get_evolve_snapshot(
    state: State<'_, std::sync::Arc<AppState>>,
) -> ZeorResult<EvolveSnapshot> {
    run_blocking(&state, move |st| {
        let root = st.workspace.active_root().ok();
        let list = st.skills.list_installed_disk_skills(root.as_deref());
        let mcp_snap = st.mcp.snapshot();
        st.evolve
            .sync_skills_from_disk_and_plugins(&list, &mcp_snap.plugins);
        Ok(st.evolve.snapshot())
    })
    .await
}

#[tauri::command]
pub fn toggle_evolve_skill(
    state: State<'_, std::sync::Arc<AppState>>,
    id_or_name: String,
    enabled: bool,
) -> ZeorResult<EvolveSnapshot> {
    let root = state.workspace.active_root().ok();
    state
        .evolve
        .toggle_skill(&id_or_name, enabled, root.as_deref(), Some(&state.skills))
}

#[tauri::command]
pub fn delete_evolve_skill(
    state: State<'_, std::sync::Arc<AppState>>,
    id_or_name: String,
) -> ZeorResult<EvolveSnapshot> {
    let root = state.workspace.active_root().ok();
    state
        .evolve
        .delete_skill(&id_or_name, root.as_deref(), Some(&state.skills))
}

#[tauri::command]
pub fn delete_custom_tool(
    state: State<'_, std::sync::Arc<AppState>>,
    name: String,
) -> ZeorResult<EvolveSnapshot> {
    state.evolve.delete_custom_tool(&name)
}

#[tauri::command]
pub fn delete_harness_pattern(
    state: State<'_, std::sync::Arc<AppState>>,
    id: String,
) -> ZeorResult<EvolveSnapshot> {
    state.evolve.delete_harness_pattern(&id)
}

// ── Vision (Xiaomi-OCR-0), Screen/Website Capture & Separated Screenshot RAG ─

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisionCaptureAndAnalyzeResult {
    pub entry: ScreenshotRagEntry,
    pub analysis: Option<VisionAnalyzeOutput>,
}

#[tauri::command]
pub async fn get_vision_snapshot(
    state: State<'_, std::sync::Arc<AppState>>,
) -> ZeorResult<VisionSnapshot> {
    run_blocking(&state, move |st| Ok(st.vision.snapshot())).await
}

#[tauri::command]
pub async fn update_vision_config(
    state: State<'_, std::sync::Arc<AppState>>,
    config: VisionConfig,
) -> ZeorResult<VisionSnapshot> {
    run_blocking(&state, move |st| st.vision.update_config(config)).await
}

#[tauri::command]
pub async fn prepare_vision_model(
    state: State<'_, std::sync::Arc<AppState>>,
) -> ZeorResult<VisionAnalyzeOutput> {
    run_blocking(&state, move |st| st.vision.prepare_model()).await
}

#[tauri::command]
pub async fn take_screen_capture_cmd(
    state: State<'_, std::sync::Arc<AppState>>,
    target: String,
    note: Option<String>,
    analyze: Option<bool>,
) -> ZeorResult<VisionCaptureAndAnalyzeResult> {
    run_blocking(&state, move |st| {
        let entry = st.vision.take_screen_capture(
            &target,
            None,
            None,
            Some("new"),
            note.as_deref().unwrap_or(""),
        )?;
        if analyze.unwrap_or(true) {
            let root = st.workspace.active_root().ok();
            let (updated, analysis) =
                st.vision
                    .analyze_image(&entry.id, None, "vqa", root.as_deref())?;
            return Ok(VisionCaptureAndAnalyzeResult {
                entry: updated,
                analysis: Some(analysis),
            });
        }
        Ok(VisionCaptureAndAnalyzeResult {
            entry,
            analysis: None,
        })
    })
    .await
}

#[tauri::command]
pub async fn capture_website_ss_cmd(
    state: State<'_, std::sync::Arc<AppState>>,
    url: String,
    width: Option<u32>,
    height: Option<u32>,
    note: Option<String>,
    analyze: Option<bool>,
) -> ZeorResult<VisionCaptureAndAnalyzeResult> {
    run_blocking(&state, move |st| {
        let entry = st.vision.capture_website(
            &url,
            width.unwrap_or(1440),
            height.unwrap_or(900),
            2500,
            Some("new"),
            note.as_deref().unwrap_or(""),
        )?;
        if analyze.unwrap_or(true) {
            let root = st.workspace.active_root().ok();
            let (updated, analysis) =
                st.vision
                    .analyze_image(&entry.id, None, "vqa", root.as_deref())?;
            return Ok(VisionCaptureAndAnalyzeResult {
                entry: updated,
                analysis: Some(analysis),
            });
        }
        Ok(VisionCaptureAndAnalyzeResult {
            entry,
            analysis: None,
        })
    })
    .await
}

#[tauri::command]
pub fn ingest_user_screenshot(
    state: State<'_, std::sync::Arc<AppState>>,
    filename: String,
    base64_data: String,
    note: Option<String>,
    analyze: Option<bool>,
) -> ZeorResult<VisionCaptureAndAnalyzeResult> {
    let raw_b64 = base64_data
        .split_once(";base64,")
        .map(|(_, b)| b)
        .unwrap_or(&base64_data);
    let bytes = decode_base64(raw_b64).ok_or_else(|| {
        zeor_core::error::ZeorError::new("INVALID_BASE64", "Invalid base64 screenshot payload", false)
    })?;
    let entry = state.vision.ingest_user_screenshot(
        &filename,
        &bytes,
        note.as_deref().unwrap_or(""),
        None,
    )?;
    if analyze.unwrap_or(false) {
        let root = state.workspace.active_root().ok();
        let (updated, analysis) =
            state
                .vision
                .analyze_image(&entry.id, None, "errors", root.as_deref())?;
        return Ok(VisionCaptureAndAnalyzeResult {
            entry: updated,
            analysis: Some(analysis),
        });
    }
    Ok(VisionCaptureAndAnalyzeResult {
        entry,
        analysis: None,
    })
}

#[tauri::command]
pub async fn analyze_screenshot_cmd(
    state: State<'_, std::sync::Arc<AppState>>,
    ss_id_or_path: String,
    prompt: Option<String>,
    mode: Option<String>,
) -> ZeorResult<VisionCaptureAndAnalyzeResult> {
    run_blocking(&state, move |st| {
        let root = st.workspace.active_root().ok();
        let (entry, analysis) = st.vision.analyze_image(
            &ss_id_or_path,
            prompt.as_deref(),
            mode.as_deref().unwrap_or("vqa"),
            root.as_deref(),
        )?;
        Ok(VisionCaptureAndAnalyzeResult {
            entry,
            analysis: Some(analysis),
        })
    })
    .await
}

#[tauri::command]
pub async fn compare_screenshots_cmd(
    state: State<'_, std::sync::Arc<AppState>>,
    old_id: Option<String>,
    new_id: Option<String>,
    note: Option<String>,
) -> ZeorResult<ScreenComparisonResult> {
    run_blocking(&state, move |st| {
        let root = st.workspace.active_root().ok();
        st.vision.compare_screenshots(
            old_id.as_deref(),
            new_id.as_deref(),
            note.as_deref().unwrap_or(""),
            root.as_deref(),
        )
    })
    .await
}

#[tauri::command]
pub fn delete_screenshot_rag_entry(
    state: State<'_, std::sync::Arc<AppState>>,
    id: String,
) -> ZeorResult<VisionSnapshot> {
    state.vision.delete_entry(&id)
}

#[tauri::command]
pub async fn browser_control_cmd(
    state: State<'_, std::sync::Arc<AppState>>,
    action: String,
    url: Option<String>,
    selector: Option<String>,
    text: Option<String>,
    expression: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
) -> ZeorResult<serde_json::Value> {
    run_blocking(&state, move |st| {
        let root = st.workspace.active_root().ok();
        let res = st.vision.browser_control(
            root.as_deref(),
            &action,
            url.as_deref(),
            selector.as_deref(),
            text.as_deref(),
            expression.as_deref(),
            width.unwrap_or(1440),
            height.unwrap_or(900),
        )?;
        if action.trim().eq_ignore_ascii_case("close") {
            return Ok(res);
        }
        let mut out = res;
        if let Some((dom, shot_b64)) = st.vision.capture_browser_live_snapshot(root.as_deref()) {
            if let Some(obj) = out.as_object_mut() {
                if let Some(d) = dom {
                    obj.insert("dom".to_string(), serde_json::to_value(d).unwrap_or(serde_json::Value::Null));
                }
                if let Some(b64) = shot_b64 {
                    obj.insert("screenshotBase64".to_string(), serde_json::Value::String(b64));
                }
            }
        }
        Ok(out)
    })
    .await
}

// ── Settings, Memory Reset & IDE Utilities ───────────────────────────────────

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemUtilitySnapshot {
    pub config_dir: String,
    pub evolve_dir: String,
    pub vision_dir: String,
    pub memory_dir: String,
    pub skill_vector_count: usize,
    pub custom_tool_count: usize,
    pub tracked_tool_count: usize,
    pub harness_pattern_count: usize,
    pub screenshot_rag_count: usize,
    pub episodic_memory_files: usize,
    pub chat_session_files: usize,
    pub checkpoint_workspaces: usize,
    pub usage_total_turns: usize,
    pub mcp_server_count: usize,
    pub recent_projects_count: usize,
}

fn build_utility_snapshot(state: &AppState) -> SystemUtilitySnapshot {
    let cfg_dir = default_config_dir();
    let evo = state.evolve.snapshot();
    let vis = state.vision.snapshot();
    let (episodic_memory_files, chat_session_files) = state.memory.count_stored_files();
    let usage = state.usage.snapshot();
    let mcp = state.mcp.snapshot();
    let recent_count = state.workspace.list_recent_projects().map(|v| v.len()).unwrap_or(0);

    SystemUtilitySnapshot {
        config_dir: cfg_dir.to_string_lossy().replace('\\', "/"),
        evolve_dir: evo.evolve_dir,
        vision_dir: vis.vision_dir,
        memory_dir: state.memory.memory_dir().to_string_lossy().replace('\\', "/"),
        skill_vector_count: evo.skills.len(),
        custom_tool_count: evo.custom_tools.len(),
        tracked_tool_count: evo.tracked_tools.len(),
        harness_pattern_count: evo.harness_patterns.len(),
        screenshot_rag_count: vis.counts.total,
        episodic_memory_files,
        chat_session_files,
        checkpoint_workspaces: state.checkpoints.count_workspaces(),
        usage_total_turns: usage.total_turns,
        mcp_server_count: mcp.servers.len(),
        recent_projects_count: recent_count,
    }
}

#[tauri::command]
pub async fn get_utility_snapshot(
    state: State<'_, std::sync::Arc<AppState>>,
) -> ZeorResult<SystemUtilitySnapshot> {
    run_blocking(&state, move |st| Ok(build_utility_snapshot(&st))).await
}

#[tauri::command]
pub async fn reset_agent_memory(
    state: State<'_, std::sync::Arc<AppState>>,
    scope: String,
) -> ZeorResult<SystemUtilitySnapshot> {
    run_blocking(&state, move |st| {
        let root = st.workspace.active_root().ok();
        let clean = scope.trim().to_ascii_lowercase();
        match clean.as_str() {
            "skills" | "tools" | "harness" => {
                let _ = st.evolve.reset_store(&clean)?;
            }
            "screenshots" | "vision" => {
                let _ = st.vision.reset_screenshot_rag(root.as_deref(), true)?;
            }
            "episodic" | "sessions" => {
                let _ = st.memory.clear_all()?;
            }
            "usage" => {
                st.usage.clear();
            }
            "checkpoints" => {
                let _ = st.checkpoints.clear_all()?;
            }
            "recent_projects" => {
                let _ = st.workspace.clear_recent_projects()?;
            }
            "all" => {
                let _ = st.evolve.reset_store("all")?;
                let _ = st.vision.reset_screenshot_rag(root.as_deref(), true)?;
                let _ = st.memory.clear_all()?;
                st.usage.clear();
                let _ = st.checkpoints.clear_all()?;
            }
            other => {
                return Err(zeor_core::error::ZeorError::new(
                    "INVALID_RESET_SCOPE",
                    format!("Unknown memory reset scope '{other}'"),
                    false,
                ));
            }
        }
        Ok(build_utility_snapshot(&st))
    })
    .await
}

#[tauri::command]
pub fn close_harness_browser(state: State<'_, std::sync::Arc<AppState>>) {
    state.vision.close_browser();
}
