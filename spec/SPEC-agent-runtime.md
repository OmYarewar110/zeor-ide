# Spec: agent-runtime — V1

## Objective
Run Zeor IDE's agentic coding loop in Rust with full tool-calling capabilities (`read_file`, `write_file`, `edit_file`, `list_dir`, `search_code`, `run_command`), live coding-time status events, and three explicit permission modes: **Normal**, **Sandbox**, and **Super-mode**.

### Assumptions
1. Tool calls execute on the Rust backend against the active workspace and emit structured step events (`agent:status`, `agent:tool_call`, `agent:approval_required`, `agent:file_changed`) to the UI.
2. In **Super-mode**, the agent executes all workspace tools and terminal commands autonomously without pausing for confirmation; in **Normal** mode, it pauses before mutating files or running commands; in **Sandbox** mode, it confines all file access and commands strictly inside the workspace root and blocks destructive/system-escaping commands.

## Tech Stack
- **Backend (Rust):** `tokio` channels (`oneshot` for pending approvals), `serde_json`, `similar` (unified diff preview generation)
- **Tauri IPC:** `start_agent_turn`, `cancel_agent_turn`, `resolve_tool_approval`, `set_agent_mode`, `get_agent_tools`

## Commands
```powershell
cargo test --manifest-path src-tauri/Cargo.toml agent_runtime
```

## Project Structure
```text
src-tauri/src/agent_runtime/
├── mod.rs           # AgentOrchestrator, turn loop (max step guard + cancellation)
├── modes.rs         # AgentMode enum (Normal | Sandbox | Super) & policy evaluator
├── tools.rs         # Tool schemas + execution handlers (read, write, edit, list, search, run_command)
└── approvals.rs     # Pending approval registry (oneshot waiters for Normal mode)
```

## Code Style
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentMode {
    Normal,  // Prompts user before write/edit/run_command
    Sandbox, // Workspace-confined paths + safe command policy; blocks outside-workspace writes/system commands
    Super,   // Autonomous execution with zero permission prompts
}
```

## Testing Strategy
- **Policy & Loop Unit Tests (`cargo test`):**
  - Verify `Normal` mode blocks `write_file` / `run_command` until approved and aborts cleanly if denied.
  - Verify `Sandbox` mode rejects paths outside workspace root and blocks destructive system commands (e.g., `rm -rf /`, `format`, registry edits, parent traversal) while allowing workspace reads/tests.
  - Verify `Super` mode executes `write_file`, `edit_file`, and `run_command` immediately without creating an approval wait.
  - Verify max-iteration cap and cancellation token stop infinite tool loops cleanly.

## Boundaries
- **Always:** Emit structured diff previews (`before`/`after`) whenever `write_file` or `edit_file` runs so the editor and UI can animate and highlight agent changes.
- **Ask first:** Expanding the built-in tool surface with network-fetching or destructive OS-level tools.
- **Never:** Bypass `Normal` approval gates or `Sandbox` path confinement via tool argument edge cases.

## Success Criteria
1. AI agent can inspect code, create/edit files, search the project, and run PowerShell/Linux commands end-to-end across any configured provider/local model ID.
2. Switching between `Normal`, `Sandbox`, and `Super-mode` immediately updates tool-gating behavior.
3. Live events (`thinking`, `reading`, `editing`, `running_command`, `done`) drive real-time coding animations in the IDE without blocking the UI.

## Out of Scope (Deferred)
- Background multi-agent swarms running in parallel git worktrees (V2).
- MCP server client registry inside Zeor IDE (V2).
