import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { vi, describe, it, expect, beforeEach } from 'vitest';
import { App } from './App';
import { ProviderSetup } from './components/ProviderSetup';
import { AgentChatPanel, applyAgentEventToThread } from './components/AgentChatPanel';
import { TerminalDock } from './components/TerminalDock';
import { ArtifactsPanel } from './components/ArtifactsPanel';
import { McpStoreModal } from './components/McpStoreModal';
import { EditorPane } from './components/EditorPane';
import { GitWorkbenchModal } from './components/GitWorkbenchModal';
import { UsageMetricsModal } from './components/UsageMetricsModal';
import { ProjectHub } from './components/ProjectHub';
import { SettingsModal } from './components/SettingsModal';
import { CommandPalette } from './components/CommandPalette';
import {
  MarkdownMessage,
  sanitizeMermaidFlowchartLabels,
  sanitizeSvg,
} from './components/MarkdownMessage';
import { ipc, type ProviderPreset, type ProviderSummary } from './lib/ipc';

const MOCK_PRESETS: ProviderPreset[] = [
  {
    kind: 'nvidia_nim',
    displayName: 'NVIDIA NIM',
    defaultBaseUrl: 'https://integrate.api.nvidia.com/v1',
    defaultModelId: 'meta/llama-3.3-70b-instruct',
    requiresApiKey: true,
    isLocal: false,
    placeholderModelIds: ['meta/llama-3.3-70b-instruct'],
  },
  {
    kind: 'ollama',
    displayName: 'Ollama (Local)',
    defaultBaseUrl: 'http://127.0.0.1:11434/v1',
    defaultModelId: 'qwen2.5-coder:latest',
    requiresApiKey: false,
    isLocal: true,
    placeholderModelIds: ['qwen2.5-coder:latest'],
  },
];

describe('Zeor IDE UI & Workflows', () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    window.localStorage.clear();
  });

  it('renders StartupIntro with logo zoom animation and advances to ProviderSetup only on first launch', async () => {
    render(<App />);
    expect(screen.getByText('Zeor IDE')).toBeInTheDocument();
    const logoMark = screen.getByTestId('startup-logo-mark');
    expect(logoMark).toHaveClass('anim-logo-zoom');
    await waitFor(() => {
      expect(logoMark).toHaveAttribute('data-zoom-started', 'true');
    });

    fireEvent.click(screen.getByRole('button', { name: 'Continue' }));
    await waitFor(() => {
      expect(screen.getByText('Connect AI Providers & Local Models')).toBeInTheDocument();
    });

    // Simulate second launch after onboarding completed
    window.localStorage.setItem('zeor:first_launch_done', '1');
    render(<App />);
    const continueButtons = screen.getAllByRole('button', { name: 'Continue' });
    fireEvent.click(continueButtons[continueButtons.length - 1]);
    await waitFor(() => {
      expect(screen.getByText('Recent workspaces')).toBeInTheDocument();
    });
  });

  it('supports switching presets, editing an existing connection, and auto-fetching working models', async () => {
    const providers: ProviderSummary[] = [
      {
        id: 'nim-1',
        kind: 'nvidia_nim',
        displayName: 'NVIDIA NIM',
        baseUrl: 'https://integrate.api.nvidia.com/v1',
        hasApiKey: true,
        maskedKey: 'nvap••••1234',
        modelId: 'meta/llama-3.3-70b-instruct',
        enabled: true,
        isLocal: false,
      },
    ];

    const spyFetch = vi.spyOn(ipc, 'testProviderConnection').mockResolvedValue({
      ok: true,
      latencyMs: 42,
      availableModels: ['qwen2.5-coder:32b', 'llama3.2:latest'],
      message: 'Connected (2 working models found)',
    });

    render(
      <ProviderSetup
        presets={MOCK_PRESETS}
        providers={providers}
        activeProviderId="nim-1"
        onRefresh={async () => {}}
        onContinue={() => {}}
      />,
    );

    const ollamaBtns = screen.getAllByRole('button', { name: /Ollama \(Local\)/i });
    fireEvent.click(ollamaBtns[0]);

    const urlInput = screen.getByLabelText('Base URL') as HTMLInputElement;
    const modelInput = screen.getByLabelText('Model ID (cloud or local)') as HTMLInputElement;
    expect(urlInput.value).toBe('http://127.0.0.1:11434/v1');
    expect(modelInput.value).toBe('qwen2.5-coder:latest');
    expect(screen.getByText(/optional for local AI/i)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Fetch Models' }));
    await waitFor(() => {
      expect(spyFetch).toHaveBeenCalledTimes(1);
      expect(modelInput.value).toBe('qwen2.5-coder:32b');
      expect(screen.getByRole('button', { name: 'llama3.2:latest' })).toBeInTheDocument();
    });

    fireEvent.click(screen.getByRole('button', { name: 'Edit NVIDIA NIM' }));
    expect(screen.getByRole('button', { name: 'Update Connection' })).toBeInTheDocument();
    expect(modelInput.value).toBe('meta/llama-3.3-70b-instruct');
  });

  it('switches between Normal, Sandbox, and Super-mode and tracks tool events + diffs', () => {
    const onChangeMode = vi.fn(async () => {});
    const onSelectProvider = vi.fn(async () => {});
    const onResolveApproval = vi.fn(async () => {});
    const onClearChat = vi.fn();
    const onNewSession = vi.fn();
    const onSelectSession = vi.fn();
    const onDeleteSession = vi.fn();

    let thread = applyAgentEventToThread(
      [{ id: 'ast-1', role: 'assistant', content: '', tools: [] }],
      'ast-1',
      {
        type: 'tool_start',
        turn_id: 't1',
        call_id: 'c1',
        tool_name: 'write_file',
        arguments: { path: 'src/main.rs' },
      },
    );
    thread = applyAgentEventToThread(thread, 'ast-1', {
      type: 'tool_finished',
      turn_id: 't1',
      call_id: 'c1',
      tool_name: 'write_file',
      success: true,
      output: 'Wrote src/main.rs (12 bytes)',
      changed_file: 'src/main.rs',
      diff_preview: '+fn main() {}',
    });

    thread = applyAgentEventToThread(thread, 'ast-1', {
      type: 'turn_completed',
      turn_id: 't1',
      final_text: '**Option 1: Open file**\n1. Run `tic-tac-toe.html`\n```html\n<h1>Ready</h1>\n```',
    });

    render(
      <AgentChatPanel
        providers={[
          {
            id: 'local-1',
            kind: 'ollama',
            displayName: 'Ollama (Local)',
            baseUrl: 'http://127.0.0.1:11434/v1',
            hasApiKey: false,
            maskedKey: null,
            modelId: 'qwen2.5-coder:14b',
            enabled: true,
            isLocal: true,
          },
          {
            id: 'nim-2',
            kind: 'nvidia_nim',
            displayName: 'NVIDIA NIM',
            baseUrl: 'https://integrate.api.nvidia.com/v1',
            hasApiKey: true,
            maskedKey: 'nvap••••9999',
            modelId: 'meta/llama-3.3-70b-instruct',
            enabled: true,
            isLocal: false,
          },
        ]}
        activeProviderId="local-1"
        activeFilePath="src/main.rs"
        mode="normal"
        running={true}
        statusDetail="Executing write_file"
        messages={thread}
        pendingApproval={{
          requestId: 'req-1',
          toolName: 'write_file',
          summary: "Write file 'src/main.rs'",
        }}
        width={600}
        sessions={[
          {
            id: 'sess-1',
            title: 'Current 3D Game',
            updatedAt: '2026-11-27T17:00:00Z',
            messages: thread,
          },
          {
            id: 'sess-0',
            title: 'Older Auth Session',
            updatedAt: '2026-11-27T16:00:00Z',
            messages: [],
          },
        ]}
        activeSessionId="sess-1"
        showSessions={true}
        onNewSession={onNewSession}
        onSelectSession={onSelectSession}
        onDeleteSession={onDeleteSession}
        onSelectProvider={onSelectProvider}
        onChangeMode={onChangeMode}
        onSendMessage={async () => {}}
        onClearChat={onClearChat}
        onCancelTurn={async () => {}}
        onResolveApproval={onResolveApproval}
      />,
    );

    expect(screen.getByText('Executing write_file')).toBeInTheDocument();
    expect(screen.getByText("Write file 'src/main.rs'")).toBeInTheDocument();
    expect(screen.getByText('+fn main() {}')).toBeInTheDocument();
    expect(screen.getByText('Option 1: Open file').tagName).toBe('STRONG');
    expect(screen.getByText('tic-tac-toe.html').tagName).toBe('CODE');
    expect(screen.getByText('<h1>Ready</h1>')).toBeInTheDocument();

    // Open Mode dropdown in composer and select Super-mode
    fireEvent.click(screen.getByRole('button', { name: 'Permission mode' }));
    fireEvent.click(screen.getByRole('menuitemradio', { name: /Super-mode/i }));
    expect(onChangeMode).toHaveBeenCalledWith('super');

    // Open Model dropdown in composer and switch provider
    fireEvent.click(screen.getByRole('button', { name: 'Active AI model' }));
    fireEvent.click(screen.getByRole('menuitemradio', { name: /NVIDIA NIM/i }));
    expect(onSelectProvider).toHaveBeenCalledWith('nim-2');

    fireEvent.click(screen.getByRole('button', { name: 'Approve' }));
    expect(onResolveApproval).toHaveBeenCalledWith('req-1', true);

    // Verify expanded session manager switching, creation, and deletion
    expect(screen.getByText('Chat Sessions')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Older Auth Session' }));
    expect(onSelectSession).toHaveBeenCalledWith('sess-0');
    fireEvent.click(screen.getByRole('button', { name: 'New Chat' }));
    expect(onNewSession).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole('button', { name: 'Delete Older Auth Session' }));
    expect(onDeleteSession).toHaveBeenCalledWith('sess-0');
  });

  it('renders TerminalDock cleanly without + Linux button', () => {
    render(
      <TerminalDock
        profiles={[
          {
            id: 'powershell',
            label: 'Windows PowerShell',
            program: 'powershell.exe',
            args: ['-NoLogo'],
            kind: 'powershell',
          },
          {
            id: 'cmd',
            label: 'Command Prompt',
            program: 'cmd.exe',
            args: [],
            kind: 'cmd',
          },
        ]}
        workspacePath="C:\\Users\\lenovo\\Project"
        height={220}
      />,
    );

    expect(screen.queryByRole('button', { name: /\+ Linux/i })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'New Shell' })).toBeInTheDocument();
    expect(screen.getByLabelText('Shell profile')).toBeInTheDocument();
  });

  it('renders ArtifactsPanel with markdown & image artifacts and creates new notes', async () => {
    const onSaveArtifact = vi.fn(async (input) => ({
      id: 'art-new',
      title: input.title,
      filename: input.filename,
      kind: input.kind ?? ('markdown' as const),
      mimeType: 'text/markdown',
      content: input.content,
      sizeBytes: input.content.length,
      createdBy: 'user',
      updatedAt: '2026-11-27T18:00:00Z',
    }));

    render(
      <ArtifactsPanel
        artifacts={[
          {
            id: 'art-1',
            title: 'Research Summary',
            filename: 'research.md',
            kind: 'markdown',
            mimeType: 'text/markdown',
            content: '# Findings\n\n**Wigolo search** verified.',
            sizeBytes: 38,
            createdBy: 'agent',
            updatedAt: '2026-11-27T17:50:00Z',
          },
          {
            id: 'art-2',
            title: 'Architecture Diagram',
            filename: 'arch.png',
            kind: 'image',
            mimeType: 'image/png',
            content: 'data:image/png;base64,SGVsbG8=',
            sizeBytes: 28,
            createdBy: 'user',
            updatedAt: '2026-11-27T17:40:00Z',
          },
        ]}
        width={340}
        onRefreshArtifacts={async () => {}}
        onSaveArtifact={onSaveArtifact}
        onDeleteArtifact={async () => {}}
        onExportToWorkspace={async () => 'research.md'}
        onClose={() => {}}
      />,
    );

    expect(screen.getByText('Wigolo search').tagName).toBe('STRONG');
    fireEvent.click(screen.getByRole('button', { name: /Architecture Diagram/i }));
    expect(screen.getByAltText('Architecture Diagram')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'New Markdown artifact' }));
    await waitFor(() => {
      expect(onSaveArtifact).toHaveBeenCalledTimes(1);
    });
  });

  it('renders responsive Markdown tables, Mermaid diagrams, and sanitized SVG blocks', () => {
    const md = [
      '| # | Source | Details |',
      '| --- | --- | --- |',
      '| 1 | [The Register](https://www.theregister.com) | SQL injection advisory patched upstream. |',
      '',
      '```mermaid',
      'flowchart TD',
      '  A["Search"] --> B["Scrapling Fetch"]',
      '```',
      '',
      '```svg',
      '<svg viewBox="0 0 40 20"><script>alert(1)</script><rect width="40" height="20"/></svg>',
      '```',
    ].join('\n');

    render(<MarkdownMessage content={md} />);

    expect(screen.getByRole('region', { name: 'Markdown table' })).toBeInTheDocument();
    expect(screen.getByText('1 row · 3 cols')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Copy markdown table' })).toBeInTheDocument();
    expect(screen.getByRole('region', { name: 'Mermaid diagram' })).toBeInTheDocument();
    const svgRegion = screen.getByRole('region', { name: 'SVG diagram' });
    expect(svgRegion).toBeInTheDocument();
    expect(svgRegion.innerHTML).not.toContain('<script>');
    expect(sanitizeSvg('<svg onload="evil()"><script>x</script></svg>')).toBe('<svg></svg>');
  });

  it('opens Skill & MCP Manager, manages AI-installed disk skills, installs from marketplace, and toggles MCP servers', async () => {
    const onInstall = vi.fn(async () => {});
    const onRefreshGithub = vi.fn(async () => {});
    const onSaveServer = vi.fn(async () => {});
    const onToggleServer = vi.fn(async () => {});
    const onDeleteServer = vi.fn(async () => {});
    const onConnectServer = vi.fn(async () => {});
    const onSavePlugin = vi.fn(async () => {});
    const onTogglePlugin = vi.fn(async () => {});
    const onDeletePlugin = vi.fn(async () => {});
    const onToggleDiskSkill = vi.fn(async () => {});
    const onDeleteDiskSkill = vi.fn(async () => {});

    render(
      <McpStoreModal
        registry={{
          servers: [
            {
              id: 'sqlite_srv',
              name: 'SQLite MCP',
              description: 'Read SQLite tables',
              transport: 'stdio',
              command: 'npx',
              args: ['-y', '@modelcontextprotocol/server-sqlite'],
              env: {},
              url: '',
              enabled: true,
              tools: [{ name: 'query', description: 'Run SELECT', inputSchema: {} }],
              lastError: null,
            },
          ],
          plugins: [],
          catalog: [
            {
              id: 'context7',
              kind: 'mcp',
              name: 'Context7 Docs MCP',
              category: 'Documentation',
              description: 'Fetch live library docs',
              author: 'Upstash',
              transport: 'stdio',
              command: 'npx',
              args: ['-y', '@upstash/context7-mcp'],
              envKeys: [],
              url: '',
              instructions: '',
              installed: false,
            },
          ],
        }}
        diskSkills={[
          {
            id: 'disk_unslop',
            name: 'Unslop UI',
            description: 'Refines UI craft',
            body: '# Unslop Rules\nUse 4px grid.',
            source: 'Workspace (.agents/skills)',
            path: 'C:/repo/.agents/skills/unslop',
            enabled: true,
          },
        ]}
        onClose={() => {}}
        onRefreshGithub={onRefreshGithub}
        onInstallCatalogItem={onInstall}
        onSaveServer={onSaveServer}
        onToggleServer={onToggleServer}
        onDeleteServer={onDeleteServer}
        onConnectServer={onConnectServer}
        onSavePlugin={onSavePlugin}
        onTogglePlugin={onTogglePlugin}
        onDeletePlugin={onDeletePlugin}
        onToggleDiskSkill={onToggleDiskSkill}
        onDeleteDiskSkill={onDeleteDiskSkill}
      />,
    );

    expect(screen.getByText('Skill & MCP Manager')).toBeInTheDocument();
    expect(screen.getByText('Unslop UI')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'SKILL.md' }));
    expect(screen.getByText(/Use 4px grid\./)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Enabled' }));
    await waitFor(() =>
      expect(onToggleDiskSkill).toHaveBeenCalledWith('C:/repo/.agents/skills/unslop', false),
    );
    fireEvent.click(screen.getByRole('button', { name: 'Delete skill Unslop UI' }));
    await waitFor(() =>
      expect(onDeleteDiskSkill).toHaveBeenCalledWith('C:/repo/.agents/skills/unslop'),
    );

    fireEvent.click(screen.getByRole('button', { name: /Marketplace \(1\)/i }));
    expect(screen.getByText('Context7 Docs MCP')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Sync Marketplaces' }));
    await waitFor(() => expect(onRefreshGithub).toHaveBeenCalledTimes(1));

    fireEvent.click(screen.getByRole('button', { name: 'Install' }));
    await waitFor(() => expect(onInstall).toHaveBeenCalledWith('context7'));

    fireEvent.click(screen.getByRole('button', { name: /MCP Servers \(1\)/i }));
    expect(screen.getByText('SQLite MCP')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Enabled' }));
    expect(onToggleServer).toHaveBeenCalledWith('sqlite_srv', false);
  });

  it('manages separated Skill, Custom Tool, and Harness Evolution vectors in Manager', async () => {
    const onToggleEvolveSkill = vi.fn(async () => {});
    const onDeleteEvolveSkill = vi.fn(async () => {});
    const onDeleteCustomTool = vi.fn(async () => {});
    const onDeleteHarnessPattern = vi.fn(async () => {});

    render(
      <McpStoreModal
        registry={{ servers: [], plugins: [], catalog: [] }}
        diskSkills={[]}
        evolveSnapshot={{
          evolve_dir: 'C:/cfg/evolve',
          skill_vector_path: 'C:/cfg/evolve/skills_vector.json',
          tool_vector_path: 'C:/cfg/evolve/tools_vector.json',
          harness_vector_path: 'C:/cfg/evolve/harness_vector.json',
          skills: [
            {
              id: 'skill_evolved_verify',
              name: 'evolved-verify',
              description: 'Runs offline Rust verification',
              instructions: 'Run cargo test --offline',
              path_globs: ['**/*.rs'],
              origin: 'ai_evolved',
              disk_path: null,
              enabled: true,
              usage_count: 3,
              success_count: 3,
              failure_count: 0,
              updated_at: 1795850000,
            },
          ],
          custom_tools: [
            {
              id: 'custom__cargo_check',
              name: 'custom__cargo_check',
              description: 'Runs offline crate check',
              parameters: { type: 'object', properties: {} },
              is_custom: true,
              runner_lang: 'powershell',
              script_body: 'cargo test --offline',
              usage_count: 2,
              success_count: 2,
              failure_count: 0,
              avg_latency_ms: 410,
              last_hint: '',
              updated_at: 1795850000,
            },
          ],
          tracked_tools: [],
          harness_patterns: [
            {
              id: 'pat_verification_test',
              kind: 'verification',
              summary: 'Preferred command: vitest run',
              evidence_count: 4,
              confidence: 0.9,
              updated_at: 1795850000,
            },
          ],
        }}
        onClose={() => {}}
        onInstallCatalogItem={async () => {}}
        onSaveServer={async () => {}}
        onToggleServer={async () => {}}
        onDeleteServer={async () => {}}
        onConnectServer={async () => {}}
        onSavePlugin={async () => {}}
        onTogglePlugin={async () => {}}
        onDeletePlugin={async () => {}}
        onToggleEvolveSkill={onToggleEvolveSkill}
        onDeleteEvolveSkill={onDeleteEvolveSkill}
        onDeleteCustomTool={onDeleteCustomTool}
        onDeleteHarnessPattern={onDeleteHarnessPattern}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: /AI Vectors & Tools \(3\)/i }));
    expect(screen.getByText('evolved-verify')).toBeInTheDocument();
    expect(screen.getByText('custom__cargo_check')).toBeInTheDocument();
    expect(screen.getByText('Preferred command: vitest run')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Enabled' }));
    await waitFor(() => expect(onToggleEvolveSkill).toHaveBeenCalledWith('skill_evolved_verify', false));
    fireEvent.click(screen.getByRole('button', { name: 'Delete vector skill evolved-verify' }));
    await waitFor(() => expect(onDeleteEvolveSkill).toHaveBeenCalledWith('skill_evolved_verify'));
    fireEvent.click(screen.getByRole('button', { name: 'Delete custom tool custom__cargo_check' }));
    await waitFor(() => expect(onDeleteCustomTool).toHaveBeenCalledWith('custom__cargo_check'));
    fireEvent.click(screen.getByRole('button', { name: 'Delete harness pattern pat_verification_test' }));
    await waitFor(() => expect(onDeleteHarnessPattern).toHaveBeenCalledWith('pat_verification_test'));
  });

  it('renders HTML web preview, Markdown preview, PDF iframe, and Video/Image previews in EditorPane', () => {
    if (!URL.createObjectURL) {
      URL.createObjectURL = vi.fn(() => 'blob:zeor-test-url');
    }
    if (!URL.revokeObjectURL) {
      URL.revokeObjectURL = vi.fn();
    }

    const tabs = [
      { path: 'index.html', content: '<h1>Live HTML</h1>', savedContent: '<h1>Live HTML</h1>' },
      { path: 'README.md', content: '# Doc Title\n\nRendered body.', savedContent: '# Doc Title\n\nRendered body.' },
      { path: 'spec.pdf', content: '', savedContent: '', binaryBase64: 'JVBERi0xLjQ=', mimeType: 'application/pdf', sizeBytes: 1024 },
      { path: 'demo.mp4', content: '', savedContent: '', binaryBase64: 'AAAA', mimeType: 'video/mp4', sizeBytes: 2048 },
    ];

    const { rerender } = render(
      <EditorPane
        tabs={tabs}
        activePath="index.html"
        agentEditingPath={null}
        onSelectTab={() => {}}
        onCloseTab={() => {}}
        onChangeContent={() => {}}
        onSaveFile={async () => {}}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Web Preview' }));
    expect(screen.getByTitle('Web preview: index.html')).toBeInTheDocument();

    rerender(
      <EditorPane
        tabs={tabs}
        activePath="README.md"
        agentEditingPath={null}
        onSelectTab={() => {}}
        onCloseTab={() => {}}
        onChangeContent={() => {}}
        onSaveFile={async () => {}}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Preview' }));
    expect(screen.getByText('Doc Title')).toBeInTheDocument();

    rerender(
      <EditorPane
        tabs={tabs}
        activePath="spec.pdf"
        agentEditingPath={null}
        onSelectTab={() => {}}
        onCloseTab={() => {}}
        onChangeContent={() => {}}
        onSaveFile={async () => {}}
      />,
    );
    expect(screen.getByTitle('PDF preview: spec.pdf')).toBeInTheDocument();

    rerender(
      <EditorPane
        tabs={tabs}
        activePath="demo.mp4"
        agentEditingPath={null}
        onSelectTab={() => {}}
        onCloseTab={() => {}}
        onChangeContent={() => {}}
        onSaveFile={async () => {}}
      />,
    );
    expect(document.querySelector('video')).toBeInTheDocument();
  });

  it('supports Plan mode execution, queued turn steering, turn checkpoints, Git workbench, and usage telemetry', async () => {
    const mockProv: ProviderSummary = {
      id: 'prov-1',
      kind: 'openai',
      displayName: 'OpenAI',
      baseUrl: 'https://api.openai.com/v1',
      hasApiKey: true,
      modelId: 'gpt-5',
      enabled: true,
      isLocal: false,
    };
    const onQueueMessage = vi.fn();
    const onSteerQueuedTurn = vi.fn(async () => {});
    const onExecutePlan = vi.fn(async () => {});
    const onInspectCheckpoint = vi.fn(async () => {});
    const onRollbackCheckpoint = vi.fn(async () => {});
    const onForkSession = vi.fn();

    const { rerender } = render(
      <AgentChatPanel
        providers={[mockProv]}
        activeProviderId={mockProv.id}
        mode="plan"
        running={true}
        statusDetail="Planning workspace changes"
        queuedTurns={[{ id: 'q-1', prompt: 'Add unit tests next' }]}
        sessions={[
          { id: 'sess-1', title: 'Auth Plan', updatedAt: '2026-11-28T01:00:00Z', messages: [] },
        ]}
        activeSessionId="sess-1"
        messages={[
          { id: 'u1', role: 'user', content: 'Plan refactor', tools: [] },
          {
            id: 'a1',
            role: 'assistant',
            content: '1. Split handler',
            tools: [],
            modeCreated: 'plan',
            checkpoint: {
              id: 'chk_1',
              threadId: 'sess-1',
              turnId: 'turn-1',
              label: 'Plan refactor',
              createdAt: '2026-11-28T01:00:00Z',
              messageCount: 1,
              filesChanged: ['src/App.tsx'],
              totalAdditions: 5,
              totalDeletions: 2,
            },
          },
        ]}
        pendingApproval={null}
        width={420}
        onForkSession={onForkSession}
        onQueueMessage={onQueueMessage}
        onSteerQueuedTurn={onSteerQueuedTurn}
        onExecutePlan={onExecutePlan}
        onInspectCheckpoint={onInspectCheckpoint}
        onRollbackCheckpoint={onRollbackCheckpoint}
        onSelectProvider={async () => {}}
        onChangeMode={async () => {}}
        onSendMessage={async () => {}}
        onClearChat={() => {}}
        onCancelTurn={async () => {}}
        onResolveApproval={async () => {}}
      />,
    );

    expect(screen.getByLabelText('Queued agent turns')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Steer Now' }));
    expect(onSteerQueuedTurn).toHaveBeenCalledWith('q-1');

    fireEvent.change(
      screen.getByPlaceholderText('Ask Zeor Agent to code, inspect, or run commands'),
      { target: { value: 'Follow-up task' } },
    );
    fireEvent.click(screen.getByRole('button', { name: 'Queue' }));
    expect(onQueueMessage).toHaveBeenCalledWith('Follow-up task');

    rerender(
      <AgentChatPanel
        providers={[mockProv]}
        activeProviderId={mockProv.id}
        mode="plan"
        running={false}
        statusDetail={null}
        sessions={[
          { id: 'sess-1', title: 'Auth Plan', updatedAt: '2026-11-28T01:00:00Z', messages: [] },
        ]}
        activeSessionId="sess-1"
        messages={[
          { id: 'u1', role: 'user', content: 'Plan refactor', tools: [] },
          {
            id: 'a1',
            role: 'assistant',
            content: '1. Split handler',
            tools: [],
            modeCreated: 'plan',
            checkpoint: {
              id: 'chk_1',
              threadId: 'sess-1',
              turnId: 'turn-1',
              label: 'Plan refactor',
              createdAt: '2026-11-28T01:00:00Z',
              messageCount: 1,
              filesChanged: ['src/App.tsx'],
              totalAdditions: 5,
              totalDeletions: 2,
            },
          },
        ]}
        pendingApproval={null}
        width={420}
        onForkSession={onForkSession}
        onExecutePlan={onExecutePlan}
        onInspectCheckpoint={onInspectCheckpoint}
        onRollbackCheckpoint={onRollbackCheckpoint}
        onSelectProvider={async () => {}}
        onChangeMode={async () => {}}
        onSendMessage={async () => {}}
        onClearChat={() => {}}
        onCancelTurn={async () => {}}
        onResolveApproval={async () => {}}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: 'Approve & Execute Plan' }));
    expect(onExecutePlan).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole('button', { name: /Diff \(1f \+5\/-2\)/i }));
    expect(onInspectCheckpoint).toHaveBeenCalledWith('chk_1');
    fireEvent.click(screen.getByRole('button', { name: 'Restore' }));
    expect(onRollbackCheckpoint).toHaveBeenCalledWith('chk_1');
    fireEvent.click(screen.getByRole('button', { name: 'Fork' }));
    expect(onForkSession).toHaveBeenCalledWith('sess-1', 2);

    render(
      <GitWorkbenchModal
        workspacePath="C:/repo"
        gitStatus={{
          gitAvailable: true,
          isRepo: true,
          branch: 'main',
          ahead: 0,
          behind: 0,
          changedFiles: [{ path: 'src/App.tsx', status: 'M' }],
          branches: ['main', 'feat/x'],
          worktrees: [],
          unifiedDiff: '',
        }}
        checkpoints={[]}
        initialDiff={null}
        onRefresh={async () => {}}
        onInitGit={async () => {}}
        onCheckoutBranch={async () => {}}
        onCommitAndPush={async () => {}}
        onCreateWorktree={async () => 'C:/repo-wt'}
        onRemoveWorktree={async () => {}}
        onOpenWorktree={async () => {}}
        onInspectCheckpoint={async () => ({
          checkpoint: {
            id: 'chk_1',
            threadId: 'sess-1',
            turnId: 'turn-1',
            label: 'test',
            createdAt: '2026-11-28T01:00:00Z',
            messageCount: 1,
            filesChanged: [],
            totalAdditions: 0,
            totalDeletions: 0,
          },
          files: [],
          unifiedDiff: '',
        })}
        onRollbackCheckpoint={async () => {}}
        onClose={() => {}}
      />,
    );
    expect(screen.getByText('Checkpoints & Git Workflow')).toBeInTheDocument();

    render(
      <UsageMetricsModal
        usage={{
          totalTurns: 3,
          totalInputTokens: 1200,
          totalOutputTokens: 600,
          totalToolCalls: 4,
          totalFilesChanged: 2,
          avgDurationMs: 1400,
          byModel: [],
          recentTurns: [],
        }}
        onRefresh={async () => {}}
        onClear={async () => {}}
        onClose={() => {}}
      />,
    );
    expect(screen.getByText('Usage & Run Telemetry')).toBeInTheDocument();
  });

  it('configures CPU/GPU Xiaomi-OCR-0 parameters and manages Old/New/Combined/User Screenshot RAG entries', async () => {
    const onUpdateVisionConfig = vi.fn(async () => {});
    const onDeleteScreenshotEntry = vi.fn(async () => {});
    const onCaptureScreenVision = vi.fn(async () => {});

    render(
      <McpStoreModal
        registry={{ servers: [], plugins: [], catalog: [] }}
        diskSkills={[]}
        visionSnapshot={{
          visionDir: 'C:/cfg/vision',
          ragStorePath: 'C:/cfg/vision/screenshots_vector.json',
          workerScriptPath: 'C:/cfg/vision/xiaomi_ocr_worker.py',
          hardware: {
            os: 'windows',
            cpuCores: 16,
            totalRamMb: 16384,
            availableRamMb: 9000,
            hasCuda: false,
            gpuName: 'AMD Radeon 780M Graphics',
            gpuVramMb: 0,
            pythonPath: 'C:/py/python.exe',
            torchInstalled: true,
            transformersInstalled: true,
            modelCached: false,
            recommendedTier: 'cpu_standard',
          },
          config: {
            modelId: 'xiaomi-research/Xiaomi-OCR-0',
            autoTune: true,
            device: 'auto',
            dtype: 'auto',
            cpuThreads: 14,
            maxImageDim: 1024,
            minPixels: 100352,
            maxPixels: 642252,
            maxNewTokens: 768,
            temperature: 0,
            doSample: false,
            repetitionPenalty: 1.05,
            lowCpuMemUsage: true,
            autoDownload: true,
            pythonOverride: null,
          },
          effectiveParams: {
            modelId: 'xiaomi-research/Xiaomi-OCR-0',
            device: 'cpu',
            dtype: 'float32',
            deviceMap: 'cpu',
            cpuThreads: 14,
            maxImageDim: 1024,
            minPixels: 100352,
            maxPixels: 642252,
            maxNewTokens: 768,
            temperature: 0,
            doSample: false,
            repetitionPenalty: 1.05,
            lowCpuMemUsage: true,
          },
          counts: { total: 3, newCount: 1, oldCount: 1, combinedCount: 1, userCount: 0 },
          entries: [
            {
              id: 'ss_old_1',
              timelineRole: 'old',
              captureKind: 'website',
              targetLabel: 'http://localhost:5173',
              sessionGroup: 'http_localhost_5173',
              imagePath: 'C:/cfg/vision/captures/old.png',
              width: 1440,
              height: 900,
              dhashHex: '0011223344556677',
              ocrText: 'Old header',
              structuredMarkdown: 'Old header',
              detectedErrors: [],
              userNote: 'Before fix',
              aiSummary: 'Broken navbar layout',
              backendUsed: 'xiaomi_ocr_0',
              createdAt: 1795850000,
              updatedAt: 1795850000,
            },
            {
              id: 'ss_new_2',
              timelineRole: 'new',
              captureKind: 'website',
              targetLabel: 'http://localhost:5173',
              sessionGroup: 'http_localhost_5173',
              imagePath: 'C:/cfg/vision/captures/new.png',
              width: 1440,
              height: 900,
              dhashHex: '0011223344556679',
              diffPercent: 18.4,
              ocrText: 'Fixed header',
              structuredMarkdown: 'Fixed header',
              detectedErrors: [],
              userNote: 'After fix',
              aiSummary: 'Clean navbar alignment',
              backendUsed: 'xiaomi_ocr_0',
              createdAt: 1795850100,
              updatedAt: 1795850100,
            },
            {
              id: 'ss_comb_3',
              timelineRole: 'combined',
              captureKind: 'website',
              targetLabel: 'http://localhost:5173',
              sessionGroup: 'http_localhost_5173',
              imagePath: 'C:/cfg/vision/captures/new.png',
              width: 1440,
              height: 900,
              dhashHex: '0011223344556679',
              diffPercent: 18.4,
              ocrText: '',
              structuredMarkdown: '',
              detectedErrors: [],
              userNote: '',
              aiSummary: 'Combined Old vs New verified 18.4% delta',
              backendUsed: 'pixel+dhash+ocr_delta',
              createdAt: 1795850200,
              updatedAt: 1795850200,
            },
          ],
        }}
        onClose={() => {}}
        onUpdateVisionConfig={onUpdateVisionConfig}
        onCaptureScreenVision={onCaptureScreenVision}
        onDeleteScreenshotEntry={onDeleteScreenshotEntry}
        onInstallCatalogItem={async () => {}}
        onSaveServer={async () => {}}
        onToggleServer={async () => {}}
        onDeleteServer={async () => {}}
        onConnectServer={async () => {}}
        onSavePlugin={async () => {}}
        onTogglePlugin={async () => {}}
        onDeletePlugin={async () => {}}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: /Vision & SS RAG \(3\)/i }));
    expect(screen.getByText(/cpu_standard/)).toBeInTheDocument();
    expect(screen.getByText('Broken navbar layout')).toBeInTheDocument();
    expect(screen.getByText('Clean navbar alignment')).toBeInTheDocument();
    expect(screen.getByText('Combined Old vs New verified 18.4% delta')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Old (1)' }));
    expect(screen.getByText('Broken navbar layout')).toBeInTheDocument();
    expect(screen.queryByText('Clean navbar alignment')).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'All (3)' }));
    fireEvent.click(screen.getByRole('button', { name: 'Save Vision Params' }));
    await waitFor(() => expect(onUpdateVisionConfig).toHaveBeenCalledTimes(1));

    fireEvent.click(screen.getByRole('button', { name: 'Capture Screen SS' }));
    await waitFor(() => expect(onCaptureScreenVision).toHaveBeenCalledWith('harness_window', 'Manual Screen SS'));

    fireEvent.click(screen.getByRole('button', { name: 'Delete screenshot entry ss_old_1' }));
    await waitFor(() => expect(onDeleteScreenshotEntry).toHaveBeenCalledWith('ss_old_1'));
  });

  it('opens Settings from Projects Hub, resets individual and full AI memory vectors, and invokes utilities', async () => {
    const onOpenSettings = vi.fn();
    render(
      <ProjectHub
        recentProjects={[]}
        activeProviderLabel="NVIDIA NIM (nemotron)"
        onOpenProject={async () => {}}
        onConfigureProviders={() => {}}
        onOpenSettings={onOpenSettings}
      />,
    );

    const settingsBtn = screen.getByRole('button', { name: 'Settings' });
    expect(settingsBtn).toBeInTheDocument();
    fireEvent.click(settingsBtn);
    expect(onOpenSettings).toHaveBeenCalledTimes(1);

    const onResetMemory = vi.fn(async () => {});
    const onChangeMode = vi.fn(async () => {});
    const onCloseBrowser = vi.fn(async () => {});
    render(
      <SettingsModal
        snapshot={{
          configDir: 'C:/cfg',
          evolveDir: 'C:/cfg/evolve',
          visionDir: 'C:/cfg/vision',
          memoryDir: 'C:/cfg/memory',
          skillVectorCount: 4,
          customToolCount: 2,
          trackedToolCount: 3,
          harnessPatternCount: 5,
          screenshotRagCount: 6,
          episodicMemoryFiles: 2,
          chatSessionFiles: 3,
          checkpointWorkspaces: 1,
          usageTotalTurns: 12,
          mcpServerCount: 1,
          recentProjectsCount: 3,
        }}
        agentMode="normal"
        activeWorkspacePath="C:/repo"
        onRefresh={async () => {}}
        onResetMemory={onResetMemory}
        onChangeMode={onChangeMode}
        onCloseBrowser={onCloseBrowser}
        onOpenProviders={() => {}}
        onOpenManager={() => {}}
        onClose={() => {}}
      />,
    );

    expect(screen.getByText('Settings & Utilities')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Reset Skill Memory Vector' }));
    await waitFor(() => expect(onResetMemory).toHaveBeenCalledWith('skills'));

    fireEvent.click(screen.getByRole('button', { name: 'Reset All AI Memory' }));
    fireEvent.click(screen.getByRole('button', { name: 'Confirm Reset All' }));
    await waitFor(() => expect(onResetMemory).toHaveBeenCalledWith('all'));

    fireEvent.click(screen.getByRole('button', { name: 'Sandbox' }));
    await waitFor(() => expect(onChangeMode).toHaveBeenCalledWith('sandbox'));

    fireEvent.click(screen.getByRole('button', { name: 'Close Harness Browser' }));
    await waitFor(() => expect(onCloseBrowser).toHaveBeenCalledTimes(1));
  });

  it('provides VS Code Command Palette, Quick Open, Go-to-Line, and Editor Status Bar + Breadcrumbs', () => {
    const onOpenFile = vi.fn();
    const onGoToLine = vi.fn();
    const onRunCmd = vi.fn();
    const onOpenPalette = vi.fn();

    render(
      <CommandPalette
        mode="files"
        tree={[
          {
            name: 'src',
            path: 'C:/repo/src',
            relativePath: 'src',
            isDir: true,
            size: 0,
            children: [
              {
                name: 'App.tsx',
                path: 'C:/repo/src/App.tsx',
                relativePath: 'src/App.tsx',
                isDir: false,
                size: 120,
                children: [],
              },
            ],
          },
          {
            name: 'Cargo.toml',
            path: 'C:/repo/Cargo.toml',
            relativePath: 'Cargo.toml',
            isDir: false,
            size: 80,
            children: [],
          },
        ]}
        commands={[
          { id: 'save', label: 'Save Active File', category: 'File', shortcut: 'Ctrl+S', run: onRunCmd },
        ]}
        onSwitchMode={() => {}}
        onOpenFile={onOpenFile}
        onGoToLine={onGoToLine}
        onClose={() => {}}
      />,
    );

    const paletteInput = screen.getByPlaceholderText(/Quick Open file by name/i);
    fireEvent.change(paletteInput, { target: { value: 'App.tsx' } });
    fireEvent.click(screen.getByText('App.tsx'));
    expect(onOpenFile).toHaveBeenCalledWith('src/App.tsx');

    fireEvent.change(paletteInput, { target: { value: '>Save' } });
    fireEvent.click(screen.getByText('Save Active File'));
    expect(onRunCmd).toHaveBeenCalledTimes(1);

    fireEvent.change(paletteInput, { target: { value: ':42' } });
    fireEvent.keyDown(paletteInput, { key: 'Enter' });
    expect(onGoToLine).toHaveBeenCalledWith(42);

    render(
      <EditorPane
        tabs={[{ path: 'src/App.tsx', content: 'const x = 1;', savedContent: 'const x = 1;' }]}
        activePath="src/App.tsx"
        agentEditingPath={null}
        gitBranch="main"
        onSelectTab={() => {}}
        onCloseTab={() => {}}
        onChangeContent={() => {}}
        onSaveFile={async () => {}}
        onOpenPalette={onOpenPalette}
      />,
    );

    expect(screen.getByLabelText('Editor breadcrumbs')).toHaveTextContent('srcApp.tsx');
    const status = screen.getByRole('status', { name: 'Editor Status Bar' });
    expect(status).toHaveTextContent('main');
    expect(status).toHaveTextContent('Ln 1, Col 1');
    expect(status).toHaveTextContent('Wrap: Off');
    expect(status).toHaveTextContent('Minimap: Off');

    fireEvent.click(screen.getByTitle('Go to Line (Ctrl+G)'));
    expect(onOpenPalette).toHaveBeenCalledWith('goto');
  });

  it('renders Live AI Browser View inside EditorPane and supports Needle 3 Web Browser local preset', async () => {
    const onNavigate = vi.fn().mockResolvedValue(undefined);
    const onChangeSubView = vi.fn();

    render(
      <EditorPane
        tabs={[{ path: 'src/index.ts', content: 'console.log(1);', savedContent: 'console.log(1);' }]}
        activePath="__zeor_ai_browser__"
        agentEditingPath={null}
        aiBrowser={{
          isOpen: true,
          isBrowsing: true,
          activeSubView: 'viewport',
          action: 'navigate',
          url: 'https://cactuscompute.com/needle',
          title: 'Needle 3 - Cactus Compute',
          selector: 'a.docs-link',
          statusDetail: 'Opening https://cactuscompute.com/needle',
          screenshotBase64: 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=',
          domReport: {
            url: 'https://cactuscompute.com/needle',
            title: 'Needle 3 - Cactus Compute',
            textExcerpt: 'Needle 3 foundation model for tool calls.',
            interactiveCount: 18,
            brokenImages: 0,
            horizontalOverflowPx: 0,
            consoleErrors: [],
          },
          contentMarkdown: '# Needle 3',
          modelLabel: 'Needle 3 Web Browser (Cactus Local)',
          steps: [
            {
              id: 's1',
              action: 'navigate',
              status: 'done',
              url: 'https://cactuscompute.com/needle',
              title: 'Needle 3 - Cactus Compute',
              selector: null,
              textPreview: null,
              statusDetail: 'Completed navigate',
              modelLabel: 'Needle 3 Web Browser (Cactus Local)',
              timestamp: '19:30:00',
            },
          ],
        }}
        onSelectTab={() => {}}
        onCloseTab={() => {}}
        onChangeContent={() => {}}
        onSaveFile={async () => {}}
        onOpenAiBrowser={() => {}}
        onBrowserNavigate={onNavigate}
        onChangeBrowserSubView={onChangeSubView}
      />,
    );

    expect(screen.getByLabelText('Live AI Browser View')).toBeInTheDocument();
    expect(screen.getByText('AI Browsing')).toBeInTheDocument();
    expect(screen.getByText('Needle 3 Web Browser (Cactus Local)')).toBeInTheDocument();
    expect(screen.getByLabelText('AI Browsing Timeline')).toHaveTextContent('1. navigate');

    const urlBox = screen.getByLabelText('AI Browser URL') as HTMLInputElement;
    fireEvent.change(urlBox, { target: { value: 'https://docs.rs' } });
    fireEvent.submit(urlBox.closest('form')!);
    await waitFor(() => {
      expect(onNavigate).toHaveBeenCalledWith('https://docs.rs');
    });

    fireEvent.click(screen.getByRole('button', { name: 'DOM' }));
    expect(onChangeSubView).toHaveBeenCalledWith('dom');
  });

  it('auto-quotes unquoted Mermaid node labels with parentheses/colons/slashes so Mermaid 12 parses cleanly', () => {
    const raw = [
      'flowchart TD',
      '  A[Start] --> B[Verify: run_command (build/test/lint)]',
      '  B --> C{Check: pass/fail?}',
      '  C --> D["Already quoted (ok)"]',
      '  D --> E[(Database)]',
    ].join('\n');

    const fixed = sanitizeMermaidFlowchartLabels(raw);
    expect(fixed).toContain('B["Verify: run_command (build/test/lint)"]');
    expect(fixed).toContain('C{"Check: pass/fail?"}');
    expect(fixed).toContain('D["Already quoted (ok)"]');
    expect(fixed).toContain('E[(Database)]');
  });
});
