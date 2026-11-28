#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;

use commands::AppState;
use std::sync::Arc;
use tauri::Manager;
use zeor_core::agent_runtime::AgentOrchestrator;
use zeor_core::ai_providers::config::default_config_dir;
use zeor_core::ai_providers::AiProviderManager;
use zeor_core::artifacts::ArtifactManager;
use zeor_core::checkpoints::CheckpointManager;
use zeor_core::evolve::EvolveEngine;
use zeor_core::mcp::McpManager;
use zeor_core::memory::MemoryManager;
use zeor_core::skills::SkillManager;
use zeor_core::terminal_pty::TerminalManager;
use zeor_core::usage::UsageManager;
use zeor_core::vision::VisionManager;
use zeor_core::workspace_fs::WorkspaceManager;

fn main() {
    let cfg_dir = default_config_dir();
    let providers = AiProviderManager::new(&cfg_dir).expect("failed initializing AI provider store");
    let workspace = WorkspaceManager::new(&cfg_dir);
    let terminals = TerminalManager::new();
    let agent = AgentOrchestrator::new();
    let skills = SkillManager::new(&cfg_dir);
    let memory = MemoryManager::new(&cfg_dir);
    let artifacts = ArtifactManager::new(&cfg_dir);
    let mcp = McpManager::new(&cfg_dir).expect("failed initializing MCP & plugin registry");
    let checkpoints = CheckpointManager::new(&cfg_dir);
    let usage = UsageManager::new(&cfg_dir);
    let evolve = EvolveEngine::new(&cfg_dir);
    let vision = VisionManager::new(&cfg_dir);

    let shared_state = Arc::new(AppState {
        providers,
        workspace,
        terminals,
        agent,
        skills,
        memory,
        artifacts,
        mcp,
        checkpoints,
        usage,
        evolve,
        vision,
    });
    let warm_state = Arc::clone(&shared_state);

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(shared_state)
        .setup(move |_app| {
            // Warm vision hardware probe off the UI thread after startup choreography completes
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(1500));
                let _ = warm_state.vision.hardware_profile();
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_provider_presets,
            commands::list_providers,
            commands::save_provider,
            commands::set_active_provider,
            commands::delete_provider,
            commands::test_provider_connection,
            commands::list_recent_projects,
            commands::create_project,
            commands::open_workspace,
            commands::read_tree,
            commands::read_file,
            commands::read_file_binary,
            commands::write_file,
            commands::create_entry,
            commands::rename_entry,
            commands::delete_entry,
            commands::search_workspace,
            commands::list_shell_profiles,
            commands::spawn_terminal,
            commands::write_terminal,
            commands::resize_terminal,
            commands::close_terminal,
            commands::get_agent_mode,
            commands::set_agent_mode,
            commands::resolve_tool_approval,
            commands::cancel_agent_turn,
            commands::start_agent_turn,
            commands::list_chat_sessions,
            commands::save_chat_session,
            commands::delete_chat_session,
            commands::fork_chat_session,
            commands::list_artifacts,
            commands::save_artifact,
            commands::delete_artifact,
            commands::export_artifact_to_workspace,
            commands::web_search_query,
            commands::fetch_webpage_url,
            commands::get_mcp_registry,
            commands::refresh_mcp_store_from_github,
            commands::install_store_item,
            commands::save_mcp_server,
            commands::toggle_mcp_server,
            commands::delete_mcp_server,
            commands::connect_mcp_server,
            commands::save_agent_plugin,
            commands::toggle_agent_plugin,
            commands::delete_agent_plugin,
            commands::list_checkpoints,
            commands::diff_checkpoint,
            commands::rollback_checkpoint,
            commands::get_git_status,
            commands::git_init_workspace,
            commands::git_checkout_workspace_branch,
            commands::git_commit_workspace,
            commands::git_create_workspace_worktree,
            commands::git_remove_workspace_worktree,
            commands::get_usage_dashboard,
            commands::clear_usage_metrics,
            commands::list_installed_skills,
            commands::save_workspace_skill,
            commands::toggle_disk_skill,
            commands::delete_disk_skill,
            commands::get_evolve_snapshot,
            commands::toggle_evolve_skill,
            commands::delete_evolve_skill,
            commands::delete_custom_tool,
            commands::delete_harness_pattern,
            commands::get_vision_snapshot,
            commands::update_vision_config,
            commands::prepare_vision_model,
            commands::take_screen_capture_cmd,
            commands::capture_website_ss_cmd,
            commands::ingest_user_screenshot,
            commands::analyze_screenshot_cmd,
            commands::compare_screenshots_cmd,
            commands::delete_screenshot_rag_entry,
            commands::browser_control_cmd,
            commands::get_utility_snapshot,
            commands::reset_agent_memory,
            commands::close_harness_browser,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                let state = window.state::<Arc<AppState>>();
                state.terminals.close_all();
                state.vision.close_browser();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Zeor IDE");
}
