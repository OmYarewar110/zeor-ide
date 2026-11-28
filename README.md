# Zeor IDE

**Rust-native agentic AI desktop IDE** built with **Tauri v2**, **React 19**, **TypeScript**, **Monaco Editor**, and **xterm.js**.

Zeor IDE combines a lightweight, VS Code–familiar desktop coding workspace with an autonomous multi-provider AI coding harness, persistent vector memory, integrated ConPTY terminal execution, in-harness local vision, and full Git/checkpoint workflows.

---

## Highlights & Key Features

- **Fast Rust + Lazy-Split Desktop Shell:** Instant startup logo animation and deferred Monaco/xterm loading (`103 KB` entry JS chunk) compiled into a stripped LTO release `.exe` (`19.48 MB`) and Windows NSIS installer (`12.28 MB`).
- **VS Code–Style Editor & Command Workflows:**
  - Command Palette (`Ctrl+Shift+P` / `F1`), Quick File Open (`Ctrl+P`), Go-to-Line (`Ctrl+G`), and Settings (`Ctrl+,`).
  - Multi-tab Monaco Editor with file breadcrumbs, live cursor `Ln/Col` status bar, word wrap (`Alt+Z`), minimap (`Ctrl+M`), Find/Format actions, font zoom (`Ctrl+=`/`Ctrl+-`/`Ctrl+0`), and middle-click tab close.
  - Built-in multi-format file previews for **HTML** (live web render + split code/preview), **Markdown** (GFM tables, KaTeX math, Mermaid diagrams, sanitized SVG), **SVG**, **PDF**, **Images**, **Video**, and **Audio**.
- **Multi-Provider Cloud & Local AI Gateway:**
  - Connect **OpenAI**, **Anthropic**, **NVIDIA NIM**, **Google Gemini**, **OpenRouter**, **Groq**, **DeepSeek**, **Mistral**, **xAI**, **Ollama**, **LM Studio**, or any custom OpenAI-compatible server by endpoint URL and model ID.
  - Onboarding asks for an AI provider once on first launch, then opens directly to **Projects** on subsequent launches.
- **Autonomous Agent Harness (`zeor-core`):**
  - **Permission Modes:** **Normal** (approval prompts), **Sandbox** (workspace-confined), and **Super-mode** (autonomous execution).
  - **Plan Mode & Turn Checkpoints:** Multi-step planning, live turn steering queue, automatic file diff banners (`+`/`-`), and instant snapshot rollback.
  - **Self-Evolving Separated Vector RAG:** Isolated persistent vector stores for learned skills, reusable custom tools, and harness execution patterns—plus one-click granular or full memory reset from **Settings**.
  - **In-Harness Terminal, Browser & Local Vision:** Executes commands inside workspace-confined PowerShell/WSL ConPTY sessions (`portable-pty`), inspects live screens and headless browser pages in-harness, and indexes screenshots across Old/New/Combined/User RAG stores.
  - **Skill & MCP Manager:** Inspect, toggle, create, or delete workspace skills (`.agents/skills`, `.claude/skills`, `.zeor/rules`) and manage stdio/HTTP MCP servers.
- **Git Workbench & Multi-Session Chat:**
  - Branch checkout, commit/push, worktree management, checkpoint diffs, session search, inline rename, and conversation branching/forking.

---

## Download & Install (Windows x64)

Download the latest release directly from [**GitHub Releases**](https://github.com/OmYarewar110/zeor-ide/releases/latest):

1. **Windows Installer (Recommended):** Download **`Zeor-IDE-0.1.0-x64-setup.exe`** and run the NSIS setup wizard.
2. **Portable Executable:** Download **`zeor-ide.exe`** and launch directly (requires Microsoft Edge WebView2 Runtime, preinstalled on Windows 10/11).

---

## Essential Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+Shift+P` / `F1` | Open Command Palette |
| `Ctrl+P` | Quick Open File |
| `Ctrl+G` | Go to Line in Active File |
| `Ctrl+Shift+F` | Focus Workspace Search |
| `Ctrl+B` | Toggle File Explorer |
| ``Ctrl+` `` | Toggle Integrated Terminal |
| `Ctrl+M` | Toggle Editor Minimap |
| `Alt+Z` | Toggle Word Wrap |
| `Ctrl+S` / `Ctrl+W` | Save Active File / Close Tab |
| `Ctrl+,` | Open Settings & Memory Controls |
| `Ctrl+Shift+M` | Open Skill & MCP Manager |
| `Ctrl+Shift+G` | Open Git Workbench & Checkpoints |

---

## Build from Source (Windows)

### Prerequisites
- **Node.js** `20+` and **npm**
- **Rust toolchain** (`rustup` / `cargo` stable-x86_64-pc-windows-gnu or MSVC)
- **WinLibs MinGW-w64** (if targeting GNU toolchain on Windows; detected automatically by `scripts/*.ps1`)

### Development & Release Commands

```powershell
# Install frontend dependencies
npm install

# Run in Tauri desktop dev mode
npm run tauri:dev

# Build optimized release .exe and NSIS Windows installer (.exe)
npm run tauri:build

# Run frontend checks & tests
npm run typecheck
npm run test
npm run build

# Run Rust core test suite
cargo test --manifest-path src-tauri/Cargo.toml -p zeor-core --offline
```

Generated release artifacts:
- Release executable: `%LOCALAPPDATA%\zeor-ide-target\release\zeor-ide.exe`
- Windows NSIS installer: `%LOCALAPPDATA%\zeor-ide-target\release\bundle\nsis\Zeor IDE_0.1.0_x64-setup.exe`

---

## Architecture

- `src/` — React 19 UI, lazy-loaded Monaco Editor & xterm.js dock, Markdown/Mermaid renderer, Command Palette, Skill & MCP Manager, Settings, and IPC client.
- `src-tauri/` — Tauri v2 desktop host (`commands.rs`, `main.rs`, capabilities, NSIS bundler config).
- `src-tauri/zeor-core/` — Pure Rust backend engine covering AI provider streaming (`ai_providers`), autonomous agent orchestration (`agent_runtime`), ConPTY terminal hosting (`terminal_pty`), workspace filesystem & watcher (`workspace_fs`), vector evolution engine (`evolve`), local vision & CDP browser control (`vision`), MCP registry (`mcp`), Git/checkpoints (`git_workflow`, `checkpoints`), and usage metrics (`usage`).

---

## GitHub Topics / SEO Keywords

`agentic-ide` · `ai-ide` · `tauri-v2` · `rust-ide` · `monaco-editor` · `xterm-js` · `local-llm` · `ollama` · `mcp-client` · `rag-memory` · `code-editor` · `desktop-ide` · `windows-installer` · `developer-tools`
