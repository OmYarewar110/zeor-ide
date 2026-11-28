# Implementation Plan: Zeor IDE (V1)

## Architecture & Dependency Order
Following `spec/capability-map.md` and `spec/SPEC-*.md`:

1. **Scaffold & Quality Harness (`package.json`, `src-tauri/Cargo.toml`, `vitest`)**
   - Initialize Tauri v2 + React + TypeScript + Vite + Tailwind + Monaco (`monaco-editor`, `@monaco-editor/react`) + `xterm.js` (`@xterm/xterm`, `@xterm/addon-fit`) + `lucide-react`.
   - Set up `src-tauri` Rust workspace modules (`ai_providers`, `workspace_fs`, `terminal_pty`, `agent_runtime`, `commands`) and test harnesses.
2. **Vertical Slice 1 — `ai-providers` (Rust gateway + tests)**
   - Provider presets catalog (OpenAI, Anthropic, NVIDIA NIM, Google Gemini, OpenRouter, Groq, DeepSeek, Mistral, xAI, Ollama, LM Studio, Custom Local by URL + Model ID).
   - Config persistence (`providers.json` in app config dir with secret redaction on logs/debug).
   - HTTP adapters (`openai_compat`, `anthropic`, `gemini`) with streaming SSE + tool-call parsing and connection/model-discovery endpoints.
   - Unit + mock HTTP server tests first (TDD).
3. **Vertical Slice 2 — `workspace-fs` (Rust project & file engine + tests)**
   - Recent projects registry, folder opener, new project scaffolder (Empty, Rust, Node/TS, Web).
   - Canonicalized path confinement guard, `.gitignore`-aware tree/search (`ignore`), file CRUD, and `notify` watcher.
   - Tempdir tests for scaffolding, CRUD, search, and path traversal rejection.
4. **Vertical Slice 3 — `terminal-pty` (Rust PowerShell & Linux PTY + tests)**
   - Shell profile detector (`powershell.exe`, `pwsh`, `wsl.exe`, `bash`) + `portable-pty` session lifecycle (`spawn`, `write`, `resize`, `close`, event streaming).
   - PTY smoke test in Rust.
5. **Vertical Slice 4 — `agent-runtime` (Rust tool loop + 3-mode permission gate + tests)**
   - Tools: `read_file`, `write_file`, `edit_file`, `list_dir`, `search_code`, `run_command`.
   - Modes: `Normal` (oneshot UI approval gate), `Sandbox` (strict workspace confinement + blocked dangerous commands), `Super` (autonomous execution without prompts).
   - Live coding-time activity events (`thinking`, `tool_start`, `file_diff`, `tool_done`, `approval_required`) for UI animations.
6. **Vertical Slice 5 — `ide-shell` (`unslop` UI + startup/coding animations + tests)**
   - `unslop` Graphite tokens (`#0f0f10`–`#232325`, `#4f8ff7` accent, `cubic-bezier(0.22, 1, 0.36, 1)` motion, 4px grid).
   - `StartupIntro` choreographed reveal -> `ProviderSetup` multi-API + local model ID flow -> `ProjectHub` -> 3-pane `IdeWorkspace` (left `FileExplorer`, center multi-tab `EditorPane` with local Monaco + live agent edit highlights, bottom `TerminalDock` PowerShell/Linux tabs, right `AgentChatPanel` with mode toggle + animated tool timeline + approval cards).
   - Component tests (`vitest` + Testing Library), `tsc --noEmit`, `npm run build`, and `cargo test` / `cargo build` full verification.

## Risks & Mitigations
- **Windows linker (`msvc` vs `gnu`):** Install WinLibs + `stable-x86_64-pc-windows-gnu` if MSVC Build Tools is absent; verify `WebView2Loader.dll` resolution for dev/build.
- **Monaco offline loading in Tauri:** Bundle Monaco workers via Vite `?worker` imports in `src/main.tsx` before mounting React.
- **PTY process cleanup:** Track all PTY child handles in `TerminalManager` and terminate them on tab close and `RunEvent::Exit`.
