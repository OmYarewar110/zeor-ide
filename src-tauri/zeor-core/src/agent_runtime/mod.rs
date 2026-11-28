pub mod approvals;
pub mod modes;
#[cfg(test)]
mod tests;
pub mod tools;

use crate::agent_runtime::approvals::ApprovalRegistry;
use crate::agent_runtime::modes::{evaluate_policy, is_mutating_tool, AgentMode, PolicyDecision};
use crate::agent_runtime::tools::{
    agent_tool_definitions, execute_tool_with_runtime, list_dir_summary,
};
use crate::ai_providers::adapters::{ChatMessage, ChatRole, StreamChunk, ToolCallSpec};
use crate::ai_providers::AiProviderManager;
use crate::artifacts::ArtifactManager;
use crate::checkpoints::{CheckpointManager, CheckpointRecord};
use crate::error::{ZeorError, ZeorResult};
use crate::evolve::EvolveEngine;
use crate::mcp::McpManager;
use crate::memory::MemoryManager;
use crate::skills::{format_directives_prompt_block, SkillManager};
use crate::terminal_pty::TerminalManager;
use crate::usage::UsageManager;
use crate::vision::VisionManager;
use crate::web_research::build_web_client;
use crate::workspace_fs::rag::{format_workspace_rag_block, retrieve_workspace_context};
use crate::workspace_fs::WorkspaceManager;
use parking_lot::RwLock;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::Notify;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    Status {
        turn_id: String,
        phase: String,
        detail: String,
    },
    TextDelta {
        turn_id: String,
        delta: String,
    },
    ToolStart {
        turn_id: String,
        call_id: String,
        tool_name: String,
        arguments: Value,
    },
    ApprovalRequired {
        turn_id: String,
        request_id: String,
        tool_name: String,
        summary: String,
        arguments: Value,
    },
    ToolFinished {
        turn_id: String,
        call_id: String,
        tool_name: String,
        success: bool,
        output: String,
        changed_file: Option<String>,
        diff_preview: Option<String>,
    },
    CheckpointCreated {
        turn_id: String,
        checkpoint: CheckpointRecord,
    },
    BrowserActivity {
        turn_id: String,
        action: String,
        status: String,
        url: String,
        title: String,
        selector: Option<String>,
        text_preview: Option<String>,
        status_detail: String,
        screenshot_base64: Option<String>,
        dom_report: Option<Value>,
        content_markdown: Option<String>,
        model_label: String,
    },
    TurnCompleted {
        turn_id: String,
        final_text: String,
    },
    TurnFailed {
        turn_id: String,
        error: ZeorError,
    },
}

#[derive(Default)]
pub struct TurnExtras<'a> {
    pub thread_id: Option<&'a str>,
    pub checkpoints: Option<&'a CheckpointManager>,
    pub usage: Option<&'a UsageManager>,
    pub evolve: Option<&'a EvolveEngine>,
    pub vision: Option<&'a VisionManager>,
    pub terminals: Option<&'a TerminalManager>,
}

pub struct AgentOrchestrator {
    mode: RwLock<AgentMode>,
    approvals: Arc<ApprovalRegistry>,
    cancelled: Arc<AtomicBool>,
    cancel_notify: Arc<Notify>,
    web_client: Client,
}

impl Default for AgentOrchestrator {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentOrchestrator {
    pub fn new() -> Self {
        Self {
            mode: RwLock::new(AgentMode::Normal),
            approvals: Arc::new(ApprovalRegistry::new()),
            cancelled: Arc::new(AtomicBool::new(false)),
            cancel_notify: Arc::new(Notify::new()),
            web_client: build_web_client().unwrap_or_else(|_| Client::new()),
        }
    }

    pub fn web_client(&self) -> &Client {
        &self.web_client
    }

    pub fn mode(&self) -> AgentMode {
        *self.mode.read()
    }

    pub fn set_mode(&self, mode: AgentMode) {
        *self.mode.write() = mode;
    }

    pub fn resolve_approval(&self, request_id: &str, approved: bool) -> bool {
        self.approvals.resolve(request_id, approved)
    }

    pub fn cancel_turn(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.cancel_notify.notify_waiters();
        self.approvals.cancel_all();
    }

    pub async fn run_turn<F>(
        &self,
        turn_id: &str,
        provider_id: Option<&str>,
        history: Vec<ChatMessage>,
        providers: &AiProviderManager,
        workspace: &WorkspaceManager,
        skills: &SkillManager,
        memory: &MemoryManager,
        artifacts: &ArtifactManager,
        emit: F,
    ) -> ZeorResult<String>
    where
        F: FnMut(AgentEvent) + Send,
    {
        let empty_mcp = McpManager::empty();
        self.run_turn_with_mcp(
            turn_id,
            provider_id,
            history,
            providers,
            workspace,
            skills,
            memory,
            artifacts,
            &empty_mcp,
            emit,
        )
        .await
    }

    pub async fn run_turn_with_mcp<F>(
        &self,
        turn_id: &str,
        provider_id: Option<&str>,
        history: Vec<ChatMessage>,
        providers: &AiProviderManager,
        workspace: &WorkspaceManager,
        skills: &SkillManager,
        memory: &MemoryManager,
        artifacts: &ArtifactManager,
        mcp: &McpManager,
        emit: F,
    ) -> ZeorResult<String>
    where
        F: FnMut(AgentEvent) + Send,
    {
        self.run_turn_full(
            turn_id,
            provider_id,
            history,
            providers,
            workspace,
            skills,
            memory,
            artifacts,
            mcp,
            TurnExtras::default(),
            emit,
        )
        .await
    }

    pub async fn run_turn_full<F>(
        &self,
        turn_id: &str,
        provider_id: Option<&str>,
        history: Vec<ChatMessage>,
        providers: &AiProviderManager,
        workspace: &WorkspaceManager,
        skills: &SkillManager,
        memory: &MemoryManager,
        artifacts: &ArtifactManager,
        mcp: &McpManager,
        extras: TurnExtras<'_>,
        mut emit: F,
    ) -> ZeorResult<String>
    where
        F: FnMut(AgentEvent) + Send,
    {
        let thread_id = extras.thread_id;
        let checkpoints = extras.checkpoints;
        let usage = extras.usage;
        let evolve = extras.evolve;
        let vision = extras.vision;
        let terminals = extras.terminals;
        self.cancelled.store(false, Ordering::SeqCst);
        let root = workspace.active_root()?;
        if let Some(vm) = vision {
            vm.bind_workspace(&root);
        }
        let mode = self.mode();

        let last_user_text = history
            .iter()
            .rev()
            .find(|m| m.role == ChatRole::User)
            .map(|m| m.content.clone())
            .unwrap_or_default();
        let active_file = extract_open_file_hint(&last_user_text);

        let attach_tools = needs_workspace_tools(&history);
        let mut tools = if attach_tools {
            let mut list = agent_tool_definitions();
            list.extend(mcp.active_tool_definitions());
            if let Some(ev) = evolve {
                let disk_skills = skills.list_installed_disk_skills(Some(&root));
                let mcp_snap = mcp.snapshot();
                ev.sync_skills_from_disk_and_plugins(&disk_skills, &mcp_snap.plugins);
                ev.seed_tools(&list);
                list.extend(ev.select_relevant_custom_tool_defs(&last_user_text, 6));
            }
            list
        } else {
            Vec::new()
        };
        if mode == AgentMode::Plan {
            tools.retain(|t| !is_mutating_tool(&t.name));
        }

        let started_at = Instant::now();
        let message_count_snapshot = history.len();
        let prompt_chars: usize = history.iter().map(|m| m.content.len()).sum();

        let (provider_name_label, model_id_label, agent_model_label) = providers
            .get_provider(provider_id)
            .map(|p| {
                let lbl = format!("{} ({})", p.display_name, p.model_id);
                (p.display_name, p.model_id, lbl)
            })
            .unwrap_or_else(|_| ("Zeor".to_string(), "unknown".to_string(), "Zeor Agent".to_string()));

        let compaction = memory.compact_history_if_needed(
            &root,
            &agent_model_label,
            history,
            16_000,
        );
        if compaction.compacted {
            emit(AgentEvent::Status {
                turn_id: turn_id.to_string(),
                phase: "thinking".to_string(),
                detail: format!(
                    "Converted {} older messages into shared memory",
                    compaction.archived_messages
                ),
            });
        }
        let compacted_history = compaction.kept_messages;
        let memory_block = memory.format_memory_context(&root, &last_user_text, 4);

        let now_local = chrono::Local::now();
        let current_date = now_local.format("%Y-%m-%d").to_string();
        let current_year = now_local.format("%Y").to_string();

        let system_prompt = if attach_tools {
            let directives =
                skills.retrieve_directives_for_turn(&last_user_text, Some(&root), active_file.as_deref(), 3);
            let directives_block = format_directives_prompt_block(&directives);
            let evolve_block = evolve
                .map(|ev| ev.format_prompt_context(&last_user_text, active_file.as_deref()))
                .unwrap_or_default();
            let vision_block = vision
                .map(|vm| vm.format_prompt_context(&last_user_text))
                .unwrap_or_default();

            let ws_chunks =
                retrieve_workspace_context(&root, &last_user_text, active_file.as_deref(), 3);
            let ws_rag_block = format_workspace_rag_block(&ws_chunks);
            let plugins_block = mcp.format_active_plugins_block();

            let snapshot_entries = list_dir_summary(&root, ".", 40).unwrap_or_default();
            let snapshot = if snapshot_entries.is_empty() {
                "(empty workspace)".to_string()
            } else {
                snapshot_entries.join(", ")
            };

            let plan_directive = if mode == AgentMode::Plan {
                "\n\nPLAN MODE (READ-ONLY — MANDATORY):\n- Inspect the codebase read-only (`list_dir`, `search_code`, `read_file`, `recall_memory`, `web_search`, `fetch_webpage`).\n- Do NOT call mutating tools (`write_file`, `edit_file`, `run_command`, `mcp__*`, `custom__*`, `manage_skills`, `manage_custom_tools`).\n- Output a structured, numbered implementation plan naming exact file paths, architecture choices, and verification steps."
            } else {
                ""
            };

            format!(
                "You are Zeor Agent, an autonomous software engineering agent inside Zeor IDE.\n\
                Current active model: {}\n\
                Current local date: {} (current year: {})\n\
                Workspace root: '{}'\n\
                Permission mode: {:?}\n\
                Top-level workspace files: {}\n\n\
                OPERATING RULES (MANDATORY):\n\
                1. ACT DIRECTLY ON DISK — NEVER paste full source code or tell the user to copy-paste files into chat when asked to create, build, fix, or modify code. Always invoke `write_file`, `edit_file`, `create_dir`, `rename_file`, or `delete_file` immediately.\n\
                2. INSPECT FIRST on existing code using `list_dir`, `search_code`, and `read_file`.\n\
                3. VERIFY BY EXECUTING builds, tests, or scripts using `run_command` and fix any errors observed.\n\
                4. REAL-TIME WEB RESEARCH & CURRENT-TIME GROUNDING: Use `web_search` and `fetch_webpage` (Scrapling stealth & Markdown extractor) whenever you need live documentation, latest APIs, news, or web facts. ALWAYS ground queries, tables, and reports in the current date/year ({} / {}). NEVER insert old years (such as 2023, 2024, or 2025) into `web_search` queries or report titles unless the user explicitly asks for a specific historical year; set `time_range` (`\"day\"`, `\"week\"`, `\"month\"`, `\"year\"`) for current/recent lookups. Use `save_artifact` / `list_artifacts` to save markdown research reports, specs, HTML previews, or SVG/image artifacts directly into the Artifacts panel.\n\
                5. SHARED MEMORY CONTINUITY: Use the Shared Project Memory below to understand what was done earlier (even by other models/sessions) and reply seamlessly with full awareness of past context.\n\
                6. CHAT TABLES & DIAGRAMS FIT FOR SIDEBAR: When presenting tables in chat, use 3-5 focused columns with concise headers and brief cells (put long summaries in bullets below and use compact `[Label](url)` links instead of raw URLs). When creating diagrams, use valid ```mermaid``` blocks (prefer top-to-bottom `flowchart TD`, `sequenceDiagram`, or `stateDiagram-v2` and ALWAYS quote any node labels containing `()`, `:`, `/`, or spaces like `id[\"Label (a/b)\"]`) or crisp ```svg``` blocks so they render cleanly in the chat pane.\n\
                7. FALLBACK TOOL FORMAT: Prefer native function/tool calls. Only if your model endpoint does not support native tool_calls, emit `<zeor_tool>{{\"name\":\"write_file\",\"arguments\":{{\"path\":\"...\",\"content\":\"...\"}}}}</zeor_tool>` blocks and wait for tool output.\n\
                8. FINAL OUTPUT & UI CRAFT REFINEMENT: Before finishing any turn, self-review your UI files and final response — strip hue/rainbow gradients, neon glows, decorative blobs, emoji labels/sparkles, `animate-pulse`/`animate-ping`/`transition-all`/`hover:scale`, uppercase wide-tracked labels, and hype filler; enforce 4px spacing, neutral graphite/warm/ink surface steps, 400/500 type weights, and concise plain summaries listing exact files and checks run.\n\
                9. GRAVITAS ENGINEERING RELIABILITY (ACTIVE RUNTIME GATES): Ground with `read_file`/`search_code` BEFORE calling `edit_file`/`delete_file` on existing files; never retry a failed tool call byte-identically without changing strategy; verify builds/tests via `run_command` AFTER final mutations and cite observed output honestly (What Changed / Evidence / Why).\n\
                10. SEPARATED VECTOR RAG & SELF-EVOLVING HARNESS: Skill, Tool, Harness, Workspace, and Screenshot memories are strictly separated so your prompt stays lean (<40% window). Retrieve deep entries on demand with `recall_memory`, create/update/evolve skills via `manage_skills`, and forge reusable PowerShell/Python `custom__*` tools via `manage_custom_tools` whenever you encounter repeatable workflows.\n\
                11. IN-HARNESS LOCAL VISION & BROWSER CONTROL: You possess built-in Local Vision (`zeor-local-vision`) and full in-harness browser control inside your own workspace (`run_command` executes in Zeor's own PTY harness terminal; all captures & browser state stay inside `.zeor/harness/`). Whenever a user attaches a screenshot (`[Attached User Screenshot: ...]`) or you need visual/browser verification, use `browser_control`, `capture_website_ss`, `take_screenshot`, `analyze_screenshot`, `compare_screenshots`, and `recall_memory(store=\"screenshots\")` directly rather than guessing UI from code alone.\n\
                12. MULTI-FILE & LOOP COMPLETION: When a request involves creating, scaffolding, refactoring, or updating multiple files, inspect the layout, create or update EVERY required file on disk using `write_file`/`edit_file`/`create_dir` (issuing multiple tool calls in a turn or across consecutive steps until all files are complete), and verify builds/tests via `run_command` before concluding.{}\n\n{}\n{}\n{}\n{}\n{}\n{}",
                agent_model_label,
                current_date,
                current_year,
                root.display(),
                mode,
                snapshot,
                current_date,
                current_year,
                plan_directive,
                memory_block,
                evolve_block,
                vision_block,
                directives_block,
                plugins_block,
                ws_rag_block
            )
        } else {
            format!(
                "You are Zeor IDE's coding assistant ({}). Current local date: {} (year {}). Reply directly and concisely without unnecessary preamble. When drawing diagrams, use valid ```mermaid``` (prefer compact `flowchart TD` or `sequenceDiagram`) or ```svg``` blocks; keep Markdown tables compact (3-5 crisp columns, short headers, concise cells).\n\n{}",
                agent_model_label, current_date, current_year, memory_block
            )
        };

        let mut conversation = Vec::with_capacity(compacted_history.len() + 2);
        conversation.push(ChatMessage {
            role: ChatRole::System,
            content: system_prompt,
            tool_calls: vec![],
            tool_call_id: None,
            tool_name: None,
        });
        conversation.extend(compacted_history);

        let mut final_answer = String::new();
        let mut used_any_tool = false;
        let mut code_dump_retries = 0usize;
        let mut retried_overflow = false;
        let mut retried_ui_refine = false;
        let mut gravitas_verify_retries = 0usize;
        let mut stream_retries = 0usize;
        let mut mutated_since_verify = false;
        let mut grounded_files: HashSet<String> = HashSet::new();
        let mut failed_call_signatures: HashSet<String> = HashSet::new();
        let mut tool_calls_count = 0usize;
        let mut had_tool_errors = false;
        let mut tools_used: Vec<String> = Vec::new();
        let mut files_touched: Vec<String> = Vec::new();
        let mut commands_run: Vec<String> = Vec::new();
        let eff_thread_id = thread_id.unwrap_or("default").to_string();
        let pre_capture = if mode != AgentMode::Plan {
            checkpoints.map(|mgr| {
                mgr.capture_pre_turn(
                    &root,
                    &eff_thread_id,
                    turn_id,
                    strip_open_file_marker(&last_user_text),
                    message_count_snapshot,
                )
            })
        } else {
            None
        };
        const MAX_STEPS: usize = 40;
        const MAX_STREAM_RETRIES: usize = 4;

        for step in 0..MAX_STEPS {
            if self.cancelled.load(Ordering::SeqCst) {
                return Err(ZeorError::new("CANCELLED", "Agent turn cancelled by user", false));
            }

            emit(AgentEvent::Status {
                turn_id: turn_id.to_string(),
                phase: "thinking".to_string(),
                detail: format!("Model reasoning (step {})", step + 1),
            });

            let mut last_reasoning_bucket = 0usize;
            let mut partial_step_text = String::new();
            let resp_res = tokio::select! {
                _ = self.cancel_notify.notified() => {
                    return Err(ZeorError::new("CANCELLED", "Agent turn cancelled by user", false));
                }
                res = providers.complete_with_tools(
                    provider_id,
                    &conversation,
                    &tools,
                    |chunk| match chunk {
                        StreamChunk::Text(delta) => {
                            partial_step_text.push_str(delta);
                            emit(AgentEvent::TextDelta {
                                turn_id: turn_id.to_string(),
                                delta: delta.to_string(),
                            });
                        }
                        StreamChunk::Reasoning(reasoning_chars) => {
                            let bucket = reasoning_chars / 120;
                            if bucket > last_reasoning_bucket {
                                last_reasoning_bucket = bucket;
                                emit(AgentEvent::Status {
                                    turn_id: turn_id.to_string(),
                                    phase: "thinking".to_string(),
                                    detail: format!("Model thinking ({reasoning_chars} chars)"),
                                });
                            }
                        }
                    },
                ) => res,
            };

            let resp = match resp_res {
                Ok(r) => {
                    stream_retries = 0;
                    r
                }
                Err(err) if is_transient_stream_error(&err) && stream_retries < MAX_STREAM_RETRIES => {
                    stream_retries += 1;
                    emit(AgentEvent::Status {
                        turn_id: turn_id.to_string(),
                        phase: "thinking".to_string(),
                        detail: format!(
                            "Stream interrupted — resuming task ({stream_retries}/{MAX_STREAM_RETRIES})"
                        ),
                    });
                    if !partial_step_text.trim().is_empty() {
                        conversation.push(ChatMessage {
                            role: ChatRole::Assistant,
                            content: partial_step_text,
                            tool_calls: vec![],
                            tool_call_id: None,
                            tool_name: None,
                        });
                        conversation.push(ChatMessage {
                            role: ChatRole::User,
                            content: "Your previous stream was interrupted mid-response by a network error. Resume cleanly from where you left off: create/edit any remaining workspace files and run verification checks without repeating already completed text.".to_string(),
                            tool_calls: vec![],
                            tool_call_id: None,
                            tool_name: None,
                        });
                    }
                    let delay_ms = (450 * stream_retries as u64).min(2000);
                    tokio::select! {
                        _ = self.cancel_notify.notified() => {
                            return Err(ZeorError::new("CANCELLED", "Agent turn cancelled by user", false));
                        }
                        _ = tokio::time::sleep(std::time::Duration::from_millis(delay_ms)) => {}
                    }
                    continue;
                }
                Err(err) if !retried_overflow && is_context_limit_error(&err) => {
                    retried_overflow = true;
                    emit(AgentEvent::Status {
                        turn_id: turn_id.to_string(),
                        phase: "thinking".to_string(),
                        detail: "Context window full — archiving to shared memory".to_string(),
                    });
                    let sys_msg = conversation.first().cloned();
                    let body_msgs = if conversation.len() > 1 {
                        conversation[1..].to_vec()
                    } else {
                        Vec::new()
                    };
                    let tight = memory.compact_history_if_needed(
                        &root,
                        &agent_model_label,
                        body_msgs,
                        6_000,
                    );
                    let refreshed_mem = memory.format_memory_context(&root, &last_user_text, 4);
                    conversation.clear();
                    if let Some(mut sys) = sys_msg {
                        if !refreshed_mem.is_empty() {
                            sys.content.push_str(&format!("\n\n{refreshed_mem}"));
                        }
                        conversation.push(sys);
                    }
                    conversation.extend(tight.kept_messages);
                    continue;
                }
                Err(err) => return Err(err),
            };

            let (mut tool_calls, clean_text) = if resp.tool_calls.is_empty() && attach_tools {
                extract_fallback_tool_calls(&resp.text)
            } else {
                (resp.tool_calls, resp.text)
            };

            if tool_calls.is_empty() {
                if attach_tools
                    && mode != AgentMode::Plan
                    && code_dump_retries < 2
                    && (!used_any_tool || is_multi_file_action_request(&last_user_text))
                    && is_action_code_request(&last_user_text)
                    && looks_like_code_dump(&clean_text)
                {
                    code_dump_retries += 1;
                    emit(AgentEvent::Status {
                        turn_id: turn_id.to_string(),
                        phase: "coding".to_string(),
                        detail: "Redirecting agent to write all files on disk".to_string(),
                    });
                    conversation.push(ChatMessage {
                        role: ChatRole::Assistant,
                        content: clean_text,
                        tool_calls: vec![],
                        tool_call_id: None,
                        tool_name: None,
                    });
                    conversation.push(ChatMessage {
                        role: ChatRole::User,
                        content: "Do NOT paste full file contents or code blocks in chat. Create and edit ALL required files directly in the workspace right now using `write_file` / `edit_file` / `create_dir` / `run_command` (or `<zeor_tool>` tags if native tools are unavailable).".to_string(),
                        tool_calls: vec![],
                        tool_call_id: None,
                        tool_name: None,
                    });
                    continue;
                }

                if attach_tools && mode != AgentMode::Plan && !retried_ui_refine && !files_touched.is_empty() {
                    let slop_issues = find_ui_slop_issues(&root, &files_touched);
                    if !slop_issues.is_empty() {
                        retried_ui_refine = true;
                        emit(AgentEvent::Status {
                            turn_id: turn_id.to_string(),
                            phase: "polishing".to_string(),
                            detail: "Refining UI craft and polishing final output".to_string(),
                        });
                        conversation.push(ChatMessage {
                            role: ChatRole::Assistant,
                            content: clean_text,
                            tool_calls: vec![],
                            tool_call_id: None,
                            tool_name: None,
                        });
                        conversation.push(ChatMessage {
                            role: ChatRole::User,
                            content: format!(
                                "Before finalizing, run an end-of-turn craft refinement pass to fix these detected UI issues on disk:\n{}\n\
                                Replace hue gradients/glows with one neutral surface ramp + hairlines, swap decorative emojis for Lucide line icons, enforce 4px spacing & plain sentence-case copy, use explicit property transitions instead of `animate-pulse`/`animate-ping`/`transition-all`/`hover:scale`, and then provide a concise refined final summary.",
                                slop_issues.join("\n")
                            ),
                            tool_calls: vec![],
                            tool_call_id: None,
                            tool_name: None,
                        });
                        continue;
                    }
                }

                if attach_tools
                    && mode != AgentMode::Plan
                    && mutated_since_verify
                    && gravitas_verify_retries < 2
                    && workspace_has_build_manifest(&root)
                {
                    gravitas_verify_retries += 1;
                    emit(AgentEvent::Status {
                        turn_id: turn_id.to_string(),
                        phase: "verifying".to_string(),
                        detail: "Gravitas verification gate: checking post-edit build/tests".to_string(),
                    });
                    conversation.push(ChatMessage {
                        role: ChatRole::Assistant,
                        content: clean_text,
                        tool_calls: vec![],
                        tool_call_id: None,
                        tool_name: None,
                    });
                    conversation.push(ChatMessage {
                        role: ChatRole::User,
                        content: "GRAVITAS VERIFICATION GATE: You edited project files without running a post-edit check after the final mutation. Run the relevant build, typecheck, or test command using `run_command` now and report only the observed output before finishing.".to_string(),
                        tool_calls: vec![],
                        tool_call_id: None,
                        tool_name: None,
                    });
                    continue;
                }

                final_answer = refine_final_output(&clean_text);
                if attach_tools || !files_touched.is_empty() || !commands_run.is_empty() {
                    memory.record_turn(
                        &root,
                        &agent_model_label,
                        strip_open_file_marker(&last_user_text),
                        &final_answer,
                        &files_touched,
                        &commands_run,
                    );
                    if let Some(ev) = evolve {
                        let evo = ev.record_turn_evolution(
                            &root,
                            strip_open_file_marker(&last_user_text),
                            &final_answer,
                            &files_touched,
                            &commands_run,
                            &tools_used,
                            had_tool_errors,
                            skills,
                        );
                        if let Some(skill_name) = evo.evolved_skill_name {
                            emit(AgentEvent::Status {
                                turn_id: turn_id.to_string(),
                                phase: "thinking".to_string(),
                                detail: format!("Auto-evolved skill '{skill_name}' into Skill Vector"),
                            });
                        }
                    }
                }
                break;
            }

            used_any_tool = true;
            conversation.push(ChatMessage {
                role: ChatRole::Assistant,
                content: clean_text,
                tool_calls: tool_calls.clone(),
                tool_call_id: None,
                tool_name: None,
            });

            for tc in tool_calls.drain(..) {
                if self.cancelled.load(Ordering::SeqCst) {
                    return Err(ZeorError::new("CANCELLED", "Agent turn cancelled by user", false));
                }
                tool_calls_count += 1;
                tools_used.push(tc.name.clone());
                let tool_started_at = Instant::now();

                if let Some(p) = tc.arguments.get("path").and_then(|v| v.as_str()) {
                    if matches!(
                        tc.name.as_str(),
                        "write_file" | "edit_file" | "create_dir" | "delete_file"
                    ) && !files_touched.iter().any(|existing| existing == p)
                    {
                        files_touched.push(p.to_string());
                    }
                }
                if tc.name == "rename_file" {
                    if let Some(to) = tc.arguments.get("to").and_then(|v| v.as_str()) {
                        if !files_touched.iter().any(|existing| existing == to) {
                            files_touched.push(to.to_string());
                        }
                    }
                }
                if tc.name == "run_command" {
                    if let Some(cmd) = tc.arguments.get("command").and_then(|v| v.as_str()) {
                        commands_run.push(cmd.chars().take(120).collect());
                    }
                }

                emit(AgentEvent::ToolStart {
                    turn_id: turn_id.to_string(),
                    call_id: tc.id.clone(),
                    tool_name: tc.name.clone(),
                    arguments: tc.arguments.clone(),
                });

                let call_sig = format!("{}::{}", tc.name, tc.arguments);
                let target_path_opt = tc
                    .arguments
                    .get("path")
                    .and_then(|v| v.as_str())
                    .map(normalize_grounding_key);

                let gravitas_block = if failed_call_signatures.contains(&call_sig) {
                    Some(format!(
                        "GRAVITAS NO-EXACT-RETRY GATE: Blocked byte-identical retry of failed tool call '{}'. Change diagnosis, parameters, or strategy first.",
                        tc.name
                    ))
                } else if mode != AgentMode::Plan
                    && matches!(tc.name.as_str(), "edit_file" | "delete_file")
                {
                    if let (Some(raw_p), Some(norm_p)) = (
                        tc.arguments.get("path").and_then(|v| v.as_str()),
                        target_path_opt.as_ref(),
                    ) {
                        if !grounded_files.contains(norm_p) && root.join(raw_p).is_file() {
                            Some(format!(
                                "GRAVITAS GROUNDING GATE: Call `read_file` on '{raw_p}' before invoking `{}` on an existing file.",
                                tc.name
                            ))
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                };

                let tool_result_text = if let Some(reason) = gravitas_block {
                    emit(AgentEvent::ToolFinished {
                        turn_id: turn_id.to_string(),
                        call_id: tc.id.clone(),
                        tool_name: tc.name.clone(),
                        success: false,
                        output: reason.clone(),
                        changed_file: None,
                        diff_preview: None,
                    });
                    reason
                } else {
                    let decision = evaluate_policy(self.mode(), &tc.name, &tc.arguments, &root);
                    match decision {
                        PolicyDecision::Deny { reason } => {
                            emit(AgentEvent::ToolFinished {
                                turn_id: turn_id.to_string(),
                                call_id: tc.id.clone(),
                                tool_name: tc.name.clone(),
                                success: false,
                                output: reason.clone(),
                                changed_file: None,
                                diff_preview: None,
                            });
                            format!("DENIED: {reason}")
                        }
                        PolicyDecision::RequireApproval { summary } => {
                            let req_id = uuid::Uuid::new_v4().to_string();
                            let rx = self.approvals.register(req_id.clone());
                            emit(AgentEvent::Status {
                                turn_id: turn_id.to_string(),
                                phase: "awaiting_approval".to_string(),
                                detail: summary.clone(),
                            });
                            emit(AgentEvent::ApprovalRequired {
                                turn_id: turn_id.to_string(),
                                request_id: req_id,
                                tool_name: tc.name.clone(),
                                summary,
                                arguments: tc.arguments.clone(),
                            });
                            let approved = rx.await.unwrap_or(false);
                            if !approved {
                                let msg = "User denied tool execution in Normal mode".to_string();
                                emit(AgentEvent::ToolFinished {
                                    turn_id: turn_id.to_string(),
                                    call_id: tc.id.clone(),
                                    tool_name: tc.name.clone(),
                                    success: false,
                                    output: msg.clone(),
                                    changed_file: None,
                                    diff_preview: None,
                                });
                                msg
                            } else {
                                run_and_emit(
                                    turn_id,
                                    &tc.id,
                                    &tc.name,
                                    &tc.arguments,
                                    &agent_model_label,
                                    Some(strip_open_file_marker(&last_user_text)),
                                    workspace,
                                    artifacts,
                                    skills,
                                    memory,
                                    evolve,
                                    vision,
                                    terminals,
                                    mcp,
                                    &self.web_client,
                                    &mut emit,
                                )
                                .await
                            }
                        }
                        PolicyDecision::Allow => {
                            run_and_emit(
                                turn_id,
                                &tc.id,
                                &tc.name,
                                &tc.arguments,
                                &agent_model_label,
                                Some(strip_open_file_marker(&last_user_text)),
                                workspace,
                                artifacts,
                                skills,
                                memory,
                                evolve,
                                vision,
                                terminals,
                                mcp,
                                &self.web_client,
                                &mut emit,
                            )
                            .await
                        }
                    }
                };

                let tool_failed = tool_result_text.starts_with("ERROR [")
                    || tool_result_text.starts_with("DENIED:")
                    || tool_result_text.starts_with("GRAVITAS ");
                if tool_failed {
                    had_tool_errors = true;
                    failed_call_signatures.insert(call_sig);
                } else {
                    if matches!(tc.name.as_str(), "read_file" | "write_file") {
                        if let Some(norm_p) = target_path_opt {
                            grounded_files.insert(norm_p);
                        }
                    }
                    if matches!(
                        tc.name.as_str(),
                        "write_file" | "edit_file" | "delete_file" | "rename_file"
                    ) {
                        mutated_since_verify = true;
                    } else if tc.name == "run_command" {
                        mutated_since_verify = false;
                    }
                }
                if let Some(ev) = evolve {
                    let hint = if tool_failed {
                        tool_result_text.lines().next().unwrap_or("")
                    } else {
                        ""
                    };
                    ev.record_tool_outcome(
                        &tc.name,
                        None,
                        !tool_failed,
                        tool_started_at.elapsed().as_millis() as u64,
                        hint,
                    );
                }

                conversation.push(ChatMessage {
                    role: ChatRole::Tool,
                    content: tool_result_text,
                    tool_calls: vec![],
                    tool_call_id: Some(tc.id),
                    tool_name: Some(tc.name),
                });
            }
        }

        let mut changed_count = files_touched.len();
        if let (Some(mgr), Some(pre)) = (checkpoints, pre_capture) {
            if let Ok(Some(ckpt)) = mgr.capture_post_turn(&root, pre) {
                changed_count = ckpt.files_changed.len();
                emit(AgentEvent::CheckpointCreated {
                    turn_id: turn_id.to_string(),
                    checkpoint: ckpt,
                });
            }
        }
        if let Some(usage_mgr) = usage {
            let mode_str = match mode {
                AgentMode::Normal => "normal",
                AgentMode::Sandbox => "sandbox",
                AgentMode::Super => "super",
                AgentMode::Plan => "plan",
            };
            usage_mgr.record_turn(
                &eff_thread_id,
                &provider_name_label,
                &model_id_label,
                mode_str,
                started_at.elapsed().as_millis() as u64,
                prompt_chars,
                final_answer.len(),
                tool_calls_count,
                changed_count,
            );
        }

        emit(AgentEvent::TurnCompleted {
            turn_id: turn_id.to_string(),
            final_text: final_answer.clone(),
        });
        Ok(final_answer)
    }
}

fn is_transient_stream_error(err: &ZeorError) -> bool {
    let lower = err.message.to_ascii_lowercase();
    err.retryable
        || err.code == "STREAM_ERROR"
        || err.code == "NETWORK_ERROR"
        || lower.contains("decoding response body")
        || lower.contains("stream interrupted")
        || lower.contains("unexpected eof")
        || lower.contains("connection reset")
        || lower.contains("broken pipe")
        || lower.contains("timed out")
}

fn is_multi_file_action_request(prompt: &str) -> bool {
    let lower = strip_open_file_marker(prompt).to_lowercase();
    [
        "multiple files",
        "multi-file",
        "all files",
        "every file",
        "across files",
        "project",
        "website",
        "app",
        "components",
        "files",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

fn is_context_limit_error(err: &ZeorError) -> bool {
    let lower = err.message.to_ascii_lowercase();
    lower.contains("context")
        || lower.contains("maximum")
        || lower.contains("too many tokens")
        || lower.contains("token limit")
        || lower.contains("too long")
        || lower.contains("payload too large")
}

/// Only skip tool schemas on pure conversational small talk so every build/make/fix/question
/// prompt receives full workspace and skill tools regardless of length.
pub fn needs_workspace_tools(history: &[ChatMessage]) -> bool {
    let Some(last_user) = history.iter().rev().find(|m| m.role == ChatRole::User) else {
        return true;
    };
    let clean_prompt = strip_open_file_marker(&last_user.content);
    let normalized = clean_prompt
        .trim()
        .trim_matches(|c: char| c.is_ascii_punctuation() || c.is_whitespace())
        .to_lowercase();
    if normalized.is_empty() {
        return false;
    }
    let small_talk = [
        "hi",
        "hii",
        "hiii",
        "hello",
        "hey",
        "heyy",
        "yo",
        "sup",
        "ok",
        "okay",
        "thanks",
        "thank you",
        "thx",
        "bye",
        "goodbye",
        "good morning",
        "good afternoon",
        "good evening",
        "good night",
        "how are you",
        "who are you",
    ];
    !small_talk.contains(&normalized.as_str())
}

fn normalize_grounding_key(raw: &str) -> String {
    raw.trim()
        .trim_start_matches("./")
        .trim_start_matches(".\\")
        .replace('\\', "/")
        .to_ascii_lowercase()
}

fn workspace_has_build_manifest(root: &std::path::Path) -> bool {
    root.join("Cargo.toml").is_file()
        || root.join("package.json").is_file()
        || root.join("pyproject.toml").is_file()
}

fn strip_open_file_marker(content: &str) -> &str {
    if let Some(idx) = content.find("\n\n[Open editor file:") {
        &content[..idx]
    } else {
        content
    }
}

fn extract_open_file_hint(content: &str) -> Option<String> {
    let marker = "[Open editor file:";
    let start = content.find(marker)?;
    let rest = &content[start + marker.len()..];
    let end = rest.find(']')?;
    let path = rest[..end].trim();
    if path.is_empty() {
        None
    } else {
        Some(path.to_string())
    }
}

fn is_action_code_request(prompt: &str) -> bool {
    let lower = strip_open_file_marker(prompt).to_lowercase();
    let action_verbs = [
        "make", "create", "build", "write", "edit", "update", "modify", "fix", "add",
        "implement", "refactor", "generate", "scaffold", "setup", "set up", "delete", "rename",
        "run", "execute", "game", "app", "page", "site", "component", "script", "program",
    ];
    action_verbs.iter().any(|kw| lower.contains(kw))
}

fn looks_like_code_dump(text: &str) -> bool {
    let fence_count = text.matches("```").count();
    fence_count >= 2 && text.lines().count() >= 6
}

fn is_ui_file(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".tsx", ".jsx", ".html", ".htm", ".css", ".svelte", ".vue", ".astro"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn find_ui_slop_issues(root: &std::path::Path, files_touched: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut issues = Vec::new();
    let checks: [(&str, &str); 13] = [
        ("animate-pulse", "looping `animate-pulse`"),
        ("animate-ping", "looping `animate-ping`"),
        ("animate-bounce", "bouncy `animate-bounce`"),
        ("transition-all", "catch-all `transition-all`"),
        ("hover:scale", "hover scaling (`hover:scale`)"),
        ("bg-clip-text", "gradient clipped text"),
        ("shadow-[0_0_", "neon glow shadow"),
        ("from-purple-", "purple hue gradient"),
        ("from-violet-", "violet hue gradient"),
        ("tracking-widest", "wide-tracked label"),
        ("✨", "decorative sparkle emoji"),
        ("🚀", "decorative rocket emoji"),
        ("Supercharge", "hype copy (`Supercharge`)"),
    ];

    for rel in files_touched {
        if !seen.insert(rel.clone()) || !is_ui_file(rel) {
            continue;
        }
        let Ok(content) = std::fs::read_to_string(root.join(rel)) else {
            continue;
        };
        let mut matched = Vec::new();
        for (needle, label) in checks {
            if content.contains(needle) {
                matched.push(label);
            }
        }
        if !matched.is_empty() {
            issues.push(format!("- `{rel}`: {}", matched.join(", ")));
        }
    }
    issues
}

/// Polish final agent chat output at end of turn without altering fenced code blocks.
pub fn refine_final_output(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_fence = false;
    let mut empty_run = 0usize;

    for line in raw.replace("\r\n", "\n").lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            empty_run = 0;
            out.push_str(line.trim_end());
            out.push('\n');
            continue;
        }

        if !in_fence {
            if trimmed == "<zeor_tool>" || trimmed == "</zeor_tool>" || trimmed == "<tool_call>" || trimmed == "</tool_call>" {
                continue;
            }
            if trimmed.is_empty() {
                empty_run += 1;
                if empty_run <= 1 {
                    out.push('\n');
                }
                continue;
            }
            empty_run = 0;
            let cleaned_line = line
                .trim_end()
                .replace("!!!", ".")
                .replace("!!", ".");
            out.push_str(&cleaned_line);
            out.push('\n');
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }

    out.trim().to_string()
}

fn known_tool_names() -> HashSet<&'static str> {
    [
        "read_file",
        "write_file",
        "edit_file",
        "create_dir",
        "rename_file",
        "delete_file",
        "list_dir",
        "search_code",
        "run_command",
        "web_search",
        "fetch_webpage",
        "save_artifact",
        "list_artifacts",
        "recall_memory",
        "manage_skills",
        "manage_custom_tools",
        "take_screenshot",
        "capture_website_ss",
        "browser_control",
        "analyze_screenshot",
        "compare_screenshots",
    ]
    .into_iter()
    .collect()
}

/// Extract fallback `<zeor_tool>{...}</zeor_tool>` or `<tool_call>{...}</tool_call>` invocations
/// emitted by local/small models that don't support native OpenAI `tool_calls`.
pub fn extract_fallback_tool_calls(text: &str) -> (Vec<ToolCallSpec>, String) {
    let known = known_tool_names();
    let mut calls = Vec::new();
    let mut cleaned = text.to_string();

    for (open_tag, close_tag) in [
        ("<zeor_tool>", "</zeor_tool>"),
        ("<tool_call>", "</tool_call>"),
        ("```zeor_tool", "```"),
    ] {
        let mut cursor = 0usize;
        let snapshot = cleaned.clone();
        let mut next_clean = String::with_capacity(snapshot.len());

        while let Some(rel_start) = snapshot[cursor..].find(open_tag) {
            let abs_start = cursor + rel_start;
            next_clean.push_str(&snapshot[cursor..abs_start]);
            let body_start = abs_start + open_tag.len();
            if let Some(rel_end) = snapshot[body_start..].find(close_tag) {
                let raw_json = snapshot[body_start..body_start + rel_end].trim();
                if let Some(spec) = parse_fallback_tool_json(raw_json, calls.len(), &known) {
                    calls.push(spec);
                } else {
                    next_clean.push_str(&snapshot[abs_start..body_start + rel_end + close_tag.len()]);
                }
                cursor = body_start + rel_end + close_tag.len();
            } else {
                next_clean.push_str(&snapshot[abs_start..]);
                cursor = snapshot.len();
                break;
            }
        }
        next_clean.push_str(&snapshot[cursor..]);
        cleaned = next_clean;
    }

    (calls, cleaned.trim().to_string())
}

fn parse_fallback_tool_json(
    raw: &str,
    idx: usize,
    known: &HashSet<&'static str>,
) -> Option<ToolCallSpec> {
    let stripped = raw
        .trim()
        .strip_prefix("```json")
        .or_else(|| raw.trim().strip_prefix("```"))
        .map(|s| s.trim_end_matches("```").trim())
        .unwrap_or_else(|| raw.trim());
    let val: Value = serde_json::from_str(stripped).ok()?;
    let name = val.get("name").and_then(|v| v.as_str())?.trim();
    if !known.contains(name) && !name.starts_with("mcp__") && !name.starts_with("custom__") {
        return None;
    }
    let arguments = val
        .get("arguments")
        .or_else(|| val.get("args"))
        .or_else(|| val.get("parameters"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    Some(ToolCallSpec {
        id: format!("fallback_call_{idx}"),
        name: name.to_string(),
        arguments,
    })
}

fn extract_browser_hint(tool_name: &str, args: &Value) -> Option<(String, String, Option<String>, Option<String>)> {
    match tool_name {
        "browser_control" => {
            let action = args
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("navigate")
                .to_string();
            let url = args
                .get("url")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let selector = args
                .get("selector")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let text_preview = args
                .get("text")
                .or_else(|| args.get("expression"))
                .and_then(|v| v.as_str())
                .map(|s| s.chars().take(160).collect());
            Some((action, url, selector, text_preview))
        }
        "capture_website_ss" => {
            let url = args
                .get("url")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            Some(("screenshot".to_string(), url, None, None))
        }
        "fetch_webpage" => {
            let url = args
                .get("url")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            Some(("extract".to_string(), url, None, None))
        }
        "web_search" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            Some((
                "search".to_string(),
                "search://web".to_string(),
                None,
                Some(query),
            ))
        }
        _ => None,
    }
}

async fn run_and_emit<F: FnMut(AgentEvent)>(
    turn_id: &str,
    call_id: &str,
    tool_name: &str,
    args: &Value,
    model_label: &str,
    user_prompt: Option<&str>,
    workspace: &WorkspaceManager,
    artifacts: &ArtifactManager,
    skills: &SkillManager,
    memory: &MemoryManager,
    evolve: Option<&EvolveEngine>,
    vision: Option<&VisionManager>,
    terminals: Option<&TerminalManager>,
    mcp: &McpManager,
    web_client: &Client,
    emit: &mut F,
) -> String {
    emit(AgentEvent::Status {
        turn_id: turn_id.to_string(),
        phase: "coding".to_string(),
        detail: format!("Executing {tool_name}"),
    });

    let browser_hint = extract_browser_hint(tool_name, args);
    if let Some((ref action, ref hint_url, ref selector, ref text_preview)) = browser_hint {
        let initial_url = if hint_url.is_empty() {
            vision
                .and_then(|vm| vm.current_browser_url())
                .unwrap_or_default()
        } else {
            hint_url.clone()
        };
        let detail = match action.as_str() {
            "open" | "navigate" => format!("Opening {initial_url}"),
            "click" => format!("Clicking {}", selector.as_deref().unwrap_or("element")),
            "type" | "fill" => format!("Typing into {}", selector.as_deref().unwrap_or("input")),
            "search" => format!("Searching web: {}", text_preview.as_deref().unwrap_or("")),
            "extract" => format!("Reading {initial_url}"),
            "screenshot" => format!("Capturing {initial_url}"),
            "dom" | "inspect" => "Inspecting live DOM & console".to_string(),
            _ => format!("Browser {action}"),
        };
        emit(AgentEvent::BrowserActivity {
            turn_id: turn_id.to_string(),
            action: action.clone(),
            status: "running".to_string(),
            url: initial_url,
            title: String::new(),
            selector: selector.clone(),
            text_preview: text_preview.clone(),
            status_detail: detail,
            screenshot_base64: None,
            dom_report: None,
            content_markdown: None,
            model_label: model_label.to_string(),
        });
    }

    let res = if tool_name.starts_with("mcp__") {
        mcp.call_prefixed_tool(tool_name, args).await.map(|output| {
            crate::agent_runtime::tools::ToolExecutionOutput {
                output,
                changed_file: None,
                diff_preview: None,
            }
        })
    } else {
        execute_tool_with_runtime(
            workspace,
            artifacts,
            skills,
            memory,
            evolve,
            vision,
            terminals,
            web_client,
            tool_name,
            args,
            user_prompt,
        )
        .await
    };
    match res {
        Ok(out) => {
            if let Some((action, hint_url, selector, text_preview)) = browser_hint {
                let root = workspace.active_root().ok();
                let mut live_url = hint_url;
                let mut live_title = String::new();
                let mut screenshot_base64 = None;
                let mut dom_report = None;
                let mut content_markdown = None;

                if tool_name == "browser_control" && action != "close" {
                    if let Some(vm) = vision {
                        if let Some((dom, b64)) = tokio::task::block_in_place(|| {
                            vm.capture_browser_live_snapshot(root.as_deref())
                        }) {
                            if let Some(ref d) = dom {
                                if !d.url.is_empty() {
                                    live_url = d.url.clone();
                                }
                                if !d.title.is_empty() {
                                    live_title = d.title.clone();
                                }
                            }
                            dom_report = dom.and_then(|d| serde_json::to_value(d).ok());
                            screenshot_base64 = b64;
                        }
                    }
                } else if tool_name == "capture_website_ss" {
                    if let Ok(parsed) = serde_json::from_str::<Value>(&out.output) {
                        if let Some(path_str) = parsed
                            .get("screenshot")
                            .and_then(|s| s.get("imagePath"))
                            .and_then(|v| v.as_str())
                        {
                            if let Ok(bytes) = std::fs::read(path_str) {
                                screenshot_base64 =
                                    Some(crate::vision::browser::encode_base64(&bytes));
                            }
                        }
                        if let Some(summary) = parsed
                            .get("visionAnalysis")
                            .and_then(|a| a.get("markdown"))
                            .and_then(|v| v.as_str())
                        {
                            content_markdown = Some(summary.to_string());
                        }
                    }
                } else if tool_name == "fetch_webpage" || tool_name == "web_search" {
                    content_markdown = Some(out.output.clone());
                }

                if live_url.is_empty() {
                    live_url = vision
                        .and_then(|vm| vm.current_browser_url())
                        .unwrap_or_default();
                }

                emit(AgentEvent::BrowserActivity {
                    turn_id: turn_id.to_string(),
                    action: action.clone(),
                    status: "done".to_string(),
                    url: live_url.clone(),
                    title: live_title,
                    selector,
                    text_preview,
                    status_detail: format!("Completed {action} on {live_url}"),
                    screenshot_base64,
                    dom_report,
                    content_markdown,
                    model_label: model_label.to_string(),
                });
            }

            emit(AgentEvent::ToolFinished {
                turn_id: turn_id.to_string(),
                call_id: call_id.to_string(),
                tool_name: tool_name.to_string(),
                success: true,
                output: out.output.clone(),
                changed_file: out.changed_file.clone(),
                diff_preview: out.diff_preview.clone(),
            });
            out.output
        }
        Err(err) => {
            let msg = format!("ERROR [{}]: {}", err.code, err.message);
            if let Some((action, hint_url, selector, text_preview)) = browser_hint {
                emit(AgentEvent::BrowserActivity {
                    turn_id: turn_id.to_string(),
                    action,
                    status: "error".to_string(),
                    url: hint_url,
                    title: String::new(),
                    selector,
                    text_preview,
                    status_detail: msg.clone(),
                    screenshot_base64: None,
                    dom_report: None,
                    content_markdown: None,
                    model_label: model_label.to_string(),
                });
            }
            emit(AgentEvent::ToolFinished {
                turn_id: turn_id.to_string(),
                call_id: call_id.to_string(),
                tool_name: tool_name.to_string(),
                success: false,
                output: msg.clone(),
                changed_file: None,
                diff_preview: None,
            });
            msg
        }
    }
}
