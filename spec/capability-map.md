# Capability Map: Zeor IDE

Approved scope for **Zeor IDE** (V1), built on **Tauri v2** (Rust core backend + React/TypeScript/Monaco/xterm.js WebView2 frontend) following the `unslop` visual direction and `spec-driven-development` / `constraint-driven-development` gates.

| Module id | Responsibility | Depends on |
| :--- | :--- | :--- |
| `ai-providers` | Multi-provider connector & unified streaming/tool-calling gateway in Rust (OpenAI, Anthropic, NVIDIA NIM, Google Gemini, OpenRouter, Groq, DeepSeek, Mistral, xAI, plus local endpoints such as Ollama, LM Studio, local NIM/vLLM by custom base URL + model ID), config persistence, and connection verification | `—` |
| `workspace-fs` | Project launcher (recent projects, open folder, new project creation), project tree explorer, file CRUD (`read`, `write`, `create`, `rename`, `delete`), and workspace text search | `—` |
| `terminal-pty` | Rust PTY session manager (`portable-pty`) supporting **PowerShell** and **Linux (`wsl`/`bash`)** shells, streamed to an `xterm.js` terminal pane | `workspace-fs` |
| `agent-runtime` | Agent chat orchestrator, tool execution (`read_file`, `write_file`, `edit_file`, `list_dir`, `search_code`, `run_terminal`), and 3-tier permission engine: **Normal** (asks approval), **Sandbox** (workspace-locked + restricted commands), and **Super-mode** (autonomous execution without prompts) | `ai-providers`, `workspace-fs`, `terminal-pty` |
| `ide-shell` | Tauri v2 desktop shell + `unslop`-crafted UI: choreographed startup animation, multi-provider AI setup screen, project selector/creator, 3-pane IDE (left file tree, center multi-tab Monaco editor, bottom PowerShell/Linux terminal, right AI agent chat), and live agent-coding-time animations | `ai-providers`, `workspace-fs`, `terminal-pty`, `agent-runtime` |

## Build Order

`ai-providers`, `workspace-fs` → `terminal-pty` → `agent-runtime` → `ide-shell`
