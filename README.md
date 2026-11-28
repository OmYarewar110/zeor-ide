<a id="readme-top"></a>

<!-- PROJECT SHIELDS -->
[![Contributors][contributors-shield]][contributors-url]
[![Forks][forks-shield]][forks-url]
[![Stargazers][stars-shield]][stars-url]
[![Issues][issues-shield]][issues-url]
[![Release][release-shield]][release-url]
[![Downloads][downloads-shield]][release-url]

<!-- PROJECT LOGO -->
<br />
<div align="center">
  <a href="https://github.com/OmYarewar110/zeor-ide">
    <img src="src-tauri/icons/128x128.png" alt="Zeor IDE Logo" width="84" height="84">
  </a>

  <h2 align="center">Zeor IDE</h2>

  <p align="center">
    Rust-native agentic AI desktop IDE built with Tauri v2, React 19, Monaco Editor, and xterm.js.
    <br />
    <a href="https://omyarewar110.github.io/zeor-ide/"><strong>Product Website »</strong></a>
    &middot;
    <a href="https://github.com/OmYarewar110/zeor-ide/releases/latest"><strong>Download Latest Release »</strong></a>
    <br />
    <br />
    <a href="https://github.com/OmYarewar110/zeor-ide/releases/download/v0.1.2/Zeor-IDE-0.1.2-x64-setup.exe">Windows Installer (.exe)</a>
    &middot;
    <a href="https://github.com/OmYarewar110/zeor-ide/releases/download/v0.1.2/zeor-ide.exe">Portable (.exe)</a>
    &middot;
    <a href="https://github.com/OmYarewar110/zeor-ide/issues/new?labels=bug">Report Bug</a>
    &middot;
    <a href="https://github.com/OmYarewar110/zeor-ide/issues/new?labels=enhancement">Request Feature</a>
  </p>
</div>

<!-- TABLE OF CONTENTS -->
<details>
  <summary>Table of Contents</summary>
  <ol>
    <li>
      <a href="#about-the-project">About The Project</a>
      <ul>
        <li><a href="#feature-matrix">Feature Matrix</a></li>
        <li><a href="#built-with">Built With</a></li>
      </ul>
    </li>
    <li><a href="#repository-metrics">Repository Metrics</a></li>
    <li>
      <a href="#getting-started">Getting Started</a>
      <ul>
        <li><a href="#windows-installer">Windows Installer (.exe)</a></li>
        <li><a href="#prerequisites">Prerequisites (Build from Source)</a></li>
        <li><a href="#installation">Installation &amp; Build Commands</a></li>
      </ul>
    </li>
    <li>
      <a href="#usage">Usage</a>
      <ul>
        <li><a href="#keyboard-shortcuts">Keyboard Shortcuts</a></li>
        <li><a href="#architecture">Architecture</a></li>
      </ul>
    </li>
    <li><a href="#roadmap">Roadmap</a></li>
    <li><a href="#contributing">Contributing</a></li>
    <li><a href="#contact">Contact</a></li>
    <li><a href="#acknowledgments">Acknowledgments</a></li>
  </ol>
</details>

---

<!-- ABOUT THE PROJECT -->
## About The Project

> **What is Zeor IDE?** Zeor IDE is a lightweight, Rust-native agentic AI desktop IDE for Windows x64 built with **Tauri v2**, **React 19**, **Monaco Editor**, and **xterm.js**. It unites VS Code–style navigation, multi-format file previews, multi-provider cloud and local LLMs (OpenAI, Anthropic, Gemini, NVIDIA NIM, Ollama, LM Studio), integrated ConPTY terminals, MCP servers, and separated self-evolving vector RAG memory in a `12.33 MB` NSIS installer.

### Feature Matrix

<table>
  <tr>
    <th align="center">Workspace &amp; VS Code Workflows</th>
    <th align="center">Agentic Runtime &amp; Intelligence</th>
  </tr>
  <tr>
    <td>
      <details open>
        <summary><strong>Editor, Previews &amp; Navigation</strong></summary>
        <ul>
          <li>Lazy-loaded offline <strong>Monaco Editor</strong> (<code>103 KB</code> initial JS bundle)</li>
          <li><strong>Command Palette</strong> (<code>Ctrl+Shift+P</code> / <code>F1</code>), <strong>Quick Open</strong> (<code>Ctrl+P</code>), <strong>Go-to-Line</strong> (<code>Ctrl+G</code>)</li>
          <li>File breadcrumbs, live <code>Ln/Col</code> status bar, word wrap, minimap &amp; font zoom</li>
          <li>Multi-format previews: <strong>HTML</strong>, <strong>Markdown</strong> (GFM, KaTeX, Mermaid, SVG), <strong>PDF</strong>, <strong>Images</strong>, <strong>Video</strong>, <strong>Audio</strong></li>
          <li>Startup logo zoom animation &amp; first-launch-only provider onboarding</li>
        </ul>
      </details>
    </td>
    <td>
      <details open>
        <summary><strong>AI Gateway, RAG &amp; In-Harness Control</strong></summary>
        <ul>
          <li>Connect <strong>OpenAI</strong>, <strong>Anthropic</strong>, <strong>NVIDIA NIM</strong>, <strong>Gemini</strong>, <strong>OpenRouter</strong>, <strong>Groq</strong>, <strong>DeepSeek</strong>, <strong>Ollama</strong>, <strong>LM Studio</strong>, or custom endpoints</li>
          <li><strong>Permission Modes:</strong> Normal (approval), Sandbox (confined), Super-mode (autonomous)</li>
          <li>Separated self-evolving vectors: <strong>Skills</strong>, <strong>Custom Tools</strong>, <strong>Harness Patterns</strong> &amp; <strong>Screenshot RAG</strong></li>
          <li>Workspace-confined <strong>ConPTY Terminal</strong>, local vision capture &amp; headless CDP browser control</li>
          <li>Granular &amp; full memory reset from <strong>Settings</strong> + Skill &amp; MCP Manager</li>
        </ul>
      </details>
    </td>
  </tr>
</table>

<p align="right">(<a href="#readme-top">back to top</a>)</p>

### Built With

* [![Rust][Rust-badge]][Rust-url]
* [![Tauri][Tauri-badge]][Tauri-url]
* [![React][React-badge]][React-url]
* [![TypeScript][TypeScript-badge]][TypeScript-url]
* [![Vite][Vite-badge]][Vite-url]
* [![Vitest][Vitest-badge]][Vitest-url]

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<!-- REPOSITORY METRICS (lowlighter/metrics) -->
## Repository Metrics

Generated automatically with [`lowlighter/metrics`](https://github.com/lowlighter/metrics) (`template: repository`) via [`.github/workflows/metrics.yml`](.github/workflows/metrics.yml):

<div align="center">
  <img src="metrics.repository.svg" alt="Zeor IDE GitHub Repository Metrics" width="680">
</div>

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<!-- GETTING STARTED -->
## Getting Started

### Windows Installer

Download from [**GitHub Releases**](https://github.com/OmYarewar110/zeor-ide/releases/latest):

1. **NSIS Setup Installer (Recommended):** [`Zeor-IDE-0.1.2-x64-setup.exe`](https://github.com/OmYarewar110/zeor-ide/releases/download/v0.1.2/Zeor-IDE-0.1.2-x64-setup.exe)
2. **Portable Executable:** [`zeor-ide.exe`](https://github.com/OmYarewar110/zeor-ide/releases/download/v0.1.2/zeor-ide.exe) *(requires Microsoft Edge WebView2 Runtime, built into Windows 10/11)*

### Prerequisites

* **Node.js** `20+` and **npm**
* **Rust toolchain** (`rustup` / `cargo` stable)
* **WinLibs MinGW-w64** (if targeting GNU on Windows; auto-detected by `scripts/*.ps1`)

### Installation

1. Clone the repository:
   ```sh
   git clone https://github.com/OmYarewar110/zeor-ide.git
   cd zeor-ide
   ```
2. Install frontend dependencies:
   ```sh
   npm install
   ```
3. Launch desktop dev mode:
   ```powershell
   npm run tauri:dev
   ```
4. Build optimized release `.exe` and Windows NSIS installer:
   ```powershell
   npm run tauri:build
   ```
5. Run verification suites:
   ```powershell
   npm run typecheck
   npm run test
   npm run build
   cargo test --manifest-path src-tauri/Cargo.toml -p zeor-core --offline
   ```

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<!-- USAGE -->
## Usage

### Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl+Shift+P` / `F1` | Open Command Palette |
| `Ctrl+P` | Quick Open File |
| `Ctrl+G` | Go to Line in Active File |
| `Ctrl+Shift+F` | Focus Workspace Search |
| `Ctrl+B` | Toggle File Explorer |
| ``Ctrl+` `` | Toggle Integrated ConPTY Terminal |
| `Ctrl+M` / `Alt+Z` | Toggle Minimap / Word Wrap |
| `Ctrl+S` / `Ctrl+W` | Save File / Close Active Tab |
| `Ctrl+,` | Open Settings &amp; Memory Reset |
| `Ctrl+Shift+M` | Open Skill &amp; MCP Manager |
| `Ctrl+Shift+G` | Open Git Workbench &amp; Checkpoints |

### Architecture

- `src/` — React 19 UI, lazy-loaded Monaco Editor &amp; xterm.js dock, Markdown/Mermaid previewer, Command Palette, Skill &amp; MCP Manager, and typed IPC bindings.
- `src-tauri/` — Tauri v2 desktop host (`commands.rs`, `main.rs`, capabilities, NSIS packager config).
- `src-tauri/zeor-core/` — Pure Rust core covering `ai_providers`, `agent_runtime`, `terminal_pty`, `workspace_fs`, `evolve`, `vision`, `mcp`, `git_workflow`, `checkpoints`, and `usage`.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

## Frequently Asked Questions

<details open>
  <summary><strong>What AI models and local LLMs does Zeor IDE support?</strong></summary>
  <p>Zeor IDE supports OpenAI, Anthropic Claude, NVIDIA NIM, Google Gemini, OpenRouter, Groq, DeepSeek, Mistral, xAI, Ollama, LM Studio, and any custom OpenAI-compatible server endpoint and model ID.</p>
</details>

<details>
  <summary><strong>How does Zeor IDE avoid context window bloat during long agent sessions?</strong></summary>
  <p>Skills, custom reusable tools, harness execution patterns, and screenshots are indexed in separated persistent vector RAG stores inside <code>.zeor/</code> with budgeted retrieval and one-click per-scope or full memory reset in Settings (<code>Ctrl+,</code>).</p>
</details>

<details>
  <summary><strong>How do I install Zeor IDE on Windows?</strong></summary>
  <p>Download <code>Zeor-IDE-0.1.2-x64-setup.exe</code> (<code>12.33 MB</code> NSIS installer) or <code>zeor-ide.exe</code> (<code>19.75 MB</code> portable binary) from <a href="https://github.com/OmYarewar110/zeor-ide/releases/latest">GitHub Releases</a>.</p>
</details>

---

<!-- ROADMAP -->
## Roadmap

- [x] Multi-provider cloud &amp; local LLM gateway with endpoint + model ID config
- [x] Integrated PowerShell / WSL ConPTY terminal &amp; workspace file watcher
- [x] Separated self-evolving RAG (`skills`, `tools`, `harness`, `screenshots`) &amp; Settings memory reset
- [x] VS Code Command Palette, Quick Open, Go-to-Line, breadcrumbs &amp; status bar
- [x] Release optimization (`103 KB` entry JS, stripped LTO binary &amp; Windows NSIS `.exe`)
- [ ] Cross-platform macOS &amp; Linux AppImage release pipelines
- [ ] Workspace multi-root &amp; collaborative session export

See the [open issues](https://github.com/OmYarewar110/zeor-ide/issues) for proposed features and known issues.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<!-- CONTRIBUTING -->
## Contributing

1. Fork the Project
2. Create your Feature Branch (`git checkout -b feat/amazing-feature`)
3. Commit your Changes (`git commit -m 'feat: add amazing feature'`)
4. Push to the Branch (`git push origin feat/amazing-feature`)
5. Open a Pull Request

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<!-- CONTACT -->
## Contact

**Om Yarewar** — [@OmYarewar110](https://github.com/OmYarewar110)

Project Link: [https://github.com/OmYarewar110/zeor-ide](https://github.com/OmYarewar110/zeor-ide)

<p align="right">(<a href="#readme-top">back to top</a>)</p>

---

<!-- ACKNOWLEDGMENTS -->
## Acknowledgments

* [Best-README-Template](https://github.com/othneildrew/Best-README-Template)
* [lowlighter/metrics](https://github.com/lowlighter/metrics)
* [Tauri](https://tauri.app/) &amp; [Monaco Editor](https://microsoft.github.io/monaco-editor/)
* [xterm.js](https://xtermjs.org/) &amp; [Lucide Icons](https://lucide.dev/)

<p align="right">(<a href="#readme-top">back to top</a>)</p>

<!-- MARKDOWN LINKS & IMAGES -->
[contributors-shield]: https://img.shields.io/github/contributors/OmYarewar110/zeor-ide.svg?style=for-the-badge
[contributors-url]: https://github.com/OmYarewar110/zeor-ide/graphs/contributors
[forks-shield]: https://img.shields.io/github/forks/OmYarewar110/zeor-ide.svg?style=for-the-badge
[forks-url]: https://github.com/OmYarewar110/zeor-ide/network/members
[stars-shield]: https://img.shields.io/github/stars/OmYarewar110/zeor-ide.svg?style=for-the-badge
[stars-url]: https://github.com/OmYarewar110/zeor-ide/stargazers
[issues-shield]: https://img.shields.io/github/issues/OmYarewar110/zeor-ide.svg?style=for-the-badge
[issues-url]: https://github.com/OmYarewar110/zeor-ide/issues
[release-shield]: https://img.shields.io/github/v/release/OmYarewar110/zeor-ide.svg?style=for-the-badge
[release-url]: https://github.com/OmYarewar110/zeor-ide/releases/latest
[downloads-shield]: https://img.shields.io/github/downloads/OmYarewar110/zeor-ide/total.svg?style=for-the-badge
[Rust-badge]: https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white
[Rust-url]: https://www.rust-lang.org/
[Tauri-badge]: https://img.shields.io/badge/Tauri_v2-24C8D8?style=for-the-badge&logo=tauri&logoColor=white
[Tauri-url]: https://tauri.app/
[React-badge]: https://img.shields.io/badge/React_19-20232A?style=for-the-badge&logo=react&logoColor=61DAFB
[React-url]: https://react.dev/
[TypeScript-badge]: https://img.shields.io/badge/TypeScript-3178C6?style=for-the-badge&logo=typescript&logoColor=white
[TypeScript-url]: https://www.typescriptlang.org/
[Vite-badge]: https://img.shields.io/badge/Vite-646CFF?style=for-the-badge&logo=vite&logoColor=white
[Vite-url]: https://vite.dev/
[Vitest-badge]: https://img.shields.io/badge/Vitest-6E9F18?style=for-the-badge&logo=vitest&logoColor=white
[Vitest-url]: https://vitest.dev/
