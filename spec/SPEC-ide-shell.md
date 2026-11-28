# Spec: ide-shell — V1

## Objective
Build the **Zeor IDE** desktop interface in Tauri v2 + React + TypeScript following the `unslop` design system: a choreographed startup animation, multi-provider/local model ID connection screen, project hub, and a 3-pane agentic IDE (left explorer, center Monaco editor, bottom PowerShell/Linux terminal, right AI agent chat with mode switcher and live coding-time animations).

### Assumptions
1. Motion and visual design follow `unslop` strictly: Graphite dark ramp (`#0f0f10` deepest, `#141415` background, `#19191b` card, `#232325` raised, `8%` hairlines), `Geist`/`Inter` + `JetBrains Mono` typography, `lucide-react` 16px stroke-1.5 icons, single cobalt accent (`#4f8ff7`), zero purple/neon gradients, zero emoji icons, and `cubic-bezier(0.22, 1, 0.36, 1)` motion (`transform`/`opacity` transitions only).
2. Monaco Editor runs completely offline using Vite `?worker` bundling.

## Tech Stack
- **Shell:** Tauri v2 (`tauri`, `@tauri-apps/api`)
- **Frontend:** React 19, TypeScript, Vite, Tailwind CSS v4 (or v3), `framer-motion` / CSS transitions (`cubic-bezier(0.22, 1, 0.36, 1)`), `@monaco-editor/react` + `monaco-editor`, `@xterm/xterm` + `@xterm/addon-fit`, `lucide-react`

## Commands
```powershell
npm install
npm run test
npm run typecheck
npm run build
npx tauri dev
```

## Project Structure
```text
src/
├── main.tsx                 # Local MonacoEnvironment worker setup + React mount
├── App.tsx                  # Screen state machine: StartupIntro -> ProviderSetup -> ProjectHub -> IdeWorkspace
├── styles/tokens.css        # unslop Graphite ramp, 4px spacing, typography, motion curve
├── components/
│   ├── StartupIntro.tsx     # Choreographed Zeor IDE startup animation sequence
│   ├── ProviderSetup.tsx    # Multi-provider API + local model ID connector & live test
│   ├── ProjectHub.tsx       # Recent projects, Open Folder, Create New Project modal
│   ├── FileExplorer.tsx     # Left pane directory tree + file actions
│   ├── EditorPane.tsx       # Center multi-tab Monaco editor + agent live-edit indicator
│   ├── TerminalDock.tsx     # Bottom PowerShell / Linux (WSL/bash) xterm.js tabs
│   └── AgentChatPanel.tsx   # Right AI chat, tool call cards, Normal/Sandbox/Super selector, approval prompts
└── lib/
    ├── ipc.ts               # Typed Tauri invoke/event wrappers
    └── motion.ts            # Shared unslop transition presets
```

## Code Style
- Every layout measurement sits on the 4px scale; all motion uses `cubic-bezier(0.22, 1, 0.36, 1)` animating only `transform` and `opacity`.
- Keep components single-purpose; IPC contracts live exclusively in `src/lib/ipc.ts`.

## Testing Strategy
- **TypeScript + Component/Unit Tests (`vitest` + `@testing-library/react`):** Test state transitions (`StartupIntro` -> `ProviderSetup` -> `ProjectHub` -> `IdeWorkspace`), multi-provider setup validation (cloud API + local model ID), mode selector (`Normal` / `Sandbox` / `Super`), and `unslop` token/no-slop assertions; plus full `tsc --noEmit` and Vite production build (`npm run build`).

## Boundaries
- **Always:** Keep `reduced-motion` accessibility (`prefers-reduced-motion`) respected and allow skipping/completing startup animation smoothly. Keep chrome quiet so code, terminal output, and active agent work lead visually.
- **Ask first:** Adding new top-level panels or external UI component libraries.
- **Never:** Load Monaco workers from an external CDN, ship purple/neon AI gradients or emoji icons, or block the UI thread during streaming.

## Success Criteria
1. Startup launches with a choreographed **Zeor IDE** reveal animation, transitions smoothly into multi-API + local model ID setup, and then into the Project Hub (open folder / create project / recent projects).
2. Inside a chosen project, all 4 panes work together: left file tree, center Monaco editor with tabs, bottom PowerShell/Linux terminal, right AI chat panel with `Normal` / `Sandbox` / `Super-mode` switch and tool execution cards.
3. During agent coding time, active file highlights, tool execution timelines, and panel transitions animate crisply without layout jank.

## Out of Scope (Deferred)
- Light theme toggle (V2 — V1 launches in calibrated Graphite dark mode).
- Extension marketplace / VS Code `.vsix` loader (V2).
