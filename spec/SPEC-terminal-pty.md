# Spec: terminal-pty — V1

## Objective
Provide an integrated bottom terminal panel in **Zeor IDE** powered by a real Rust pseudo-terminal (`portable-pty`) supporting both **PowerShell** and **Linux (`wsl.exe` / `bash`)** shells in the active project directory.

### Assumptions
1. On Windows, `powershell.exe` is always available (`10.0+`), and `wsl.exe` is available when WSL is installed; Zeor IDE detects available shells at runtime and lets the user switch shell profile cleanly.
2. Each terminal session runs independently with its own PTY handle, resize dimensions (`cols`, `rows`), and clean shutdown when closed or when the app exits.

## Tech Stack
- **Backend (Rust):** `portable-pty`, `tokio`, `parking_lot`
- **Frontend (TypeScript):** `@xterm/xterm`, `@xterm/addon-fit`
- **Tauri IPC:** `list_shell_profiles`, `spawn_terminal`, `write_terminal`, `resize_terminal`, `close_terminal` + event `terminal:output` / `terminal:exit`

## Commands
```powershell
cargo test --manifest-path src-tauri/Cargo.toml terminal_pty
```

## Project Structure
```text
src-tauri/src/terminal_pty/
├── mod.rs        # TerminalManager (active PTY map keyed by session_id)
├── profiles.rs   # Shell detection: PowerShell, pwsh, WSL (Linux), Git Bash
└── session.rs    # PTY spawn, async reader loop -> Tauri event emitter, resize/kill
```

## Code Style
- Bound output chunk batching (e.g., 16ms / 8KB) before emitting IPC events so fast command output does not stall the UI thread.

## Testing Strategy
- **Rust PTY Smoke Test (`cargo test`):** Spawn `powershell.exe` in a temp directory, write `echo ZEOR_PTY_OK`, verify output stream contains `ZEOR_PTY_OK`, test resize, and verify clean exit/drop.

## Boundaries
- **Always:** Set initial working directory (`cwd`) to the active project root and drop child PTY handles on tab close or app shutdown.
- **Ask first:** Changing shell launch flags that alter user profile loading.
- **Never:** Leak zombie shell processes after window close.

## Success Criteria
1. User can open PowerShell or Linux (`wsl`/`bash`) terminal tabs at the bottom of the editor inside the active project folder.
2. Interactive commands, ANSI colors, resize reflow, and `Ctrl+C` signals work in real time.
3. Closing a tab or exiting Zeor IDE terminates the underlying PTY process cleanly.

## Out of Scope (Deferred)
- Split-pane terminal layouts within the bottom dock (V2 — V1 provides multi-tab terminal switching).
- Custom GPU-rendered terminal outside `xterm.js` (V2).
