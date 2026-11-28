import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { open as openDialog } from '@tauri-apps/plugin-dialog';

export type ProviderKind =
  | 'openai'
  | 'anthropic'
  | 'nvidia_nim'
  | 'gemini'
  | 'openrouter'
  | 'groq'
  | 'deepseek'
  | 'mistral'
  | 'xai'
  | 'ollama'
  | 'lm_studio'
  | 'custom_local'
  | 'cactus_needle';

export interface ProviderPreset {
  kind: ProviderKind;
  displayName: string;
  defaultBaseUrl: string;
  defaultModelId: string;
  requiresApiKey: boolean;
  isLocal: boolean;
  placeholderModelIds: string[];
}

export interface ProviderConfigInput {
  id: string;
  kind: ProviderKind;
  displayName: string;
  baseUrl: string;
  apiKey?: string | null;
  modelId: string;
  enabled: boolean;
}

export interface ProviderSummary {
  id: string;
  kind: ProviderKind;
  displayName: string;
  baseUrl: string;
  hasApiKey: boolean;
  maskedKey?: string | null;
  modelId: string;
  enabled: boolean;
  isLocal: boolean;
}

export interface ProvidersListResponse {
  providers: ProviderSummary[];
  activeId?: string | null;
}

export interface ConnectionCheckResult {
  ok: boolean;
  latencyMs: number;
  availableModels: string[];
  message: string;
}

export type ProjectTemplate = 'empty' | 'rust_cargo' | 'node_ts' | 'web_static';

export interface RecentProject {
  name: string;
  path: string;
  lastOpenedAt: string;
}

export interface FileNode {
  name: string;
  path: string;
  relativePath: string;
  isDir: boolean;
  size: number;
  children: FileNode[];
}

export interface FileBinaryPayload {
  relativePath: string;
  mimeType: string;
  sizeBytes: number;
  base64: string;
}

export interface InstalledDiskSkill {
  id: string;
  name: string;
  description: string;
  body: string;
  source: string;
  path: string;
  enabled: boolean;
}

export interface SearchMatch {
  path: string;
  line: number;
  text: string;
}

export interface ShellProfile {
  id: string;
  label: string;
  program: string;
  args: string[];
  kind: string;
}

export type AgentMode = 'normal' | 'sandbox' | 'super' | 'plan';

export interface CheckpointFileDiff {
  path: string;
  status: string;
  additions: number;
  deletions: number;
  patch: string;
}

export interface CheckpointRecord {
  id: string;
  threadId: string;
  turnId: string;
  label: string;
  createdAt: string;
  messageCount: number;
  filesChanged: string[];
  totalAdditions: number;
  totalDeletions: number;
  preGitRef?: string | null;
  postGitRef?: string | null;
}

export interface CheckpointDiffDetail {
  checkpoint: CheckpointRecord;
  files: CheckpointFileDiff[];
  unifiedDiff: string;
}

export interface RollbackOutcome {
  checkpointId: string;
  restoredFiles: number;
  removedFiles: number;
  trimmedMessageCount: number;
}

export interface GitFileChange {
  path: string;
  status: string;
}

export interface GitWorktreeEntry {
  path: string;
  branch: string;
  head: string;
  isMain: boolean;
}

export interface GitStatusSnapshot {
  gitAvailable: boolean;
  isRepo: boolean;
  branch: string;
  ahead: number;
  behind: number;
  changedFiles: GitFileChange[];
  branches: string[];
  worktrees: GitWorktreeEntry[];
  unifiedDiff: string;
}

export interface UsageTurnRecord {
  id: string;
  timestamp: string;
  threadId: string;
  providerName: string;
  modelId: string;
  mode: string;
  durationMs: number;
  promptChars: number;
  outputChars: number;
  estimatedInputTokens: number;
  estimatedOutputTokens: number;
  toolCalls: number;
  filesChanged: number;
}

export interface UsageModelSummary {
  providerName: string;
  modelId: string;
  turns: number;
  inputTokens: number;
  outputTokens: number;
  avgDurationMs: number;
  toolCalls: number;
}

export interface UsageDashboardSnapshot {
  totalTurns: number;
  totalInputTokens: number;
  totalOutputTokens: number;
  totalToolCalls: number;
  totalFilesChanged: number;
  avgDurationMs: number;
  byModel: UsageModelSummary[];
  recentTurns: UsageTurnRecord[];
}

export type ArtifactKind = 'markdown' | 'image' | 'html' | 'code' | 'file';

export interface ArtifactRecord {
  id: string;
  title: string;
  filename: string;
  kind: ArtifactKind;
  mimeType: string;
  content: string;
  sizeBytes: number;
  createdBy: string;
  updatedAt: string;
}

export interface SaveArtifactInput {
  id?: string;
  title: string;
  filename: string;
  kind?: ArtifactKind;
  mimeType?: string;
  content: string;
  createdBy?: string;
}

export interface WebSearchResult {
  title: string;
  url: string;
  snippet: string;
  engine: string;
  score: number;
}

export interface WebPageContent {
  url: string;
  title: string;
  markdown: string;
  links: string[];
}

export type McpTransport = 'stdio' | 'http';

export interface McpToolInfo {
  name: string;
  description: string;
  inputSchema: unknown;
}

export interface McpServerRecord {
  id: string;
  name: string;
  description: string;
  transport: McpTransport;
  command: string;
  args: string[];
  env: Record<string, string>;
  url: string;
  enabled: boolean;
  tools: McpToolInfo[];
  lastError?: string | null;
}

export interface AgentPluginRecord {
  id: string;
  name: string;
  category: string;
  description: string;
  author: string;
  enabled: boolean;
  instructions: string;
}

export interface StoreCatalogItem {
  id: string;
  kind: 'mcp' | 'plugin';
  name: string;
  category: string;
  description: string;
  author: string;
  transport: McpTransport;
  command: string;
  args: string[];
  envKeys: string[];
  url: string;
  instructions: string;
  installed: boolean;
  stars?: number;
  repoUrl?: string;
  defaultBranch?: string;
}

export interface McpRegistrySnapshot {
  servers: McpServerRecord[];
  plugins: AgentPluginRecord[];
  catalog: StoreCatalogItem[];
}

export interface SkillVectorEntry {
  id: string;
  name: string;
  description: string;
  instructions: string;
  path_globs: string[];
  origin: string;
  disk_path?: string | null;
  enabled: boolean;
  usage_count: number;
  success_count: number;
  failure_count: number;
  updated_at: number;
}

export interface ToolVectorEntry {
  id: string;
  name: string;
  description: string;
  parameters: unknown;
  is_custom: boolean;
  runner_lang: string;
  script_body: string;
  usage_count: number;
  success_count: number;
  failure_count: number;
  avg_latency_ms: number;
  last_hint: string;
  updated_at: number;
}

export interface HarnessPatternEntry {
  id: string;
  kind: string;
  summary: string;
  evidence_count: number;
  confidence: number;
  updated_at: number;
}

export interface EvolveSnapshot {
  evolve_dir: string;
  skill_vector_path: string;
  tool_vector_path: string;
  harness_vector_path: string;
  skills: SkillVectorEntry[];
  custom_tools: ToolVectorEntry[];
  tracked_tools: ToolVectorEntry[];
  harness_patterns: HarnessPatternEntry[];
}

export interface VisionHardwareProfile {
  os: string;
  cpuCores: number;
  totalRamMb: number;
  availableRamMb: number;
  hasCuda: boolean;
  gpuName: string;
  gpuVramMb: number;
  pythonPath?: string | null;
  torchInstalled: boolean;
  transformersInstalled: boolean;
  modelCached: boolean;
  recommendedTier: string;
}

export interface VisionConfig {
  modelId: string;
  autoTune: boolean;
  device: string;
  dtype: string;
  cpuThreads: number;
  maxImageDim: number;
  minPixels: number;
  maxPixels: number;
  maxNewTokens: number;
  temperature: number;
  doSample: boolean;
  repetitionPenalty: number;
  lowCpuMemUsage: boolean;
  autoDownload: boolean;
  pythonOverride?: string | null;
}

export interface VisionEffectiveParams {
  modelId: string;
  device: string;
  dtype: string;
  deviceMap: string;
  cpuThreads: number;
  maxImageDim: number;
  minPixels: number;
  maxPixels: number;
  maxNewTokens: number;
  temperature: number;
  doSample: boolean;
  repetitionPenalty: number;
  lowCpuMemUsage: boolean;
}

export interface ScreenshotRagEntry {
  id: string;
  timelineRole: string;
  captureKind: string;
  targetLabel: string;
  sessionGroup: string;
  imagePath: string;
  width: number;
  height: number;
  dhashHex: string;
  pairedWithId?: string | null;
  diffPercent?: number | null;
  dhashDistance?: number | null;
  ocrText: string;
  structuredMarkdown: string;
  detectedErrors: string[];
  userNote: string;
  aiSummary: string;
  backendUsed: string;
  createdAt: number;
  updatedAt: number;
}

export interface VisionRoleCounts {
  total: number;
  newCount: number;
  oldCount: number;
  combinedCount: number;
  userCount: number;
}

export interface VisionSnapshot {
  visionDir: string;
  ragStorePath: string;
  workerScriptPath: string;
  hardware: VisionHardwareProfile;
  config: VisionConfig;
  effectiveParams: VisionEffectiveParams;
  entries: ScreenshotRagEntry[];
  counts: VisionRoleCounts;
}

export interface VisionAnalyzeOutput {
  ok: boolean;
  backend: string;
  modelId: string;
  device: string;
  dtype: string;
  markdown: string;
  ocrText: string;
  detectedErrors: string[];
  latencyMs: number;
  needsModelDownload: boolean;
  diagnostic: string;
}

export interface VisionCaptureAndAnalyzeResult {
  entry: ScreenshotRagEntry;
  analysis?: VisionAnalyzeOutput | null;
}

export interface ScreenComparisonResult {
  oldId: string;
  newId: string;
  combinedEntry: ScreenshotRagEntry;
  pixelDiffPercent: number;
  dhashDistance: number;
  textAddedLines: string[];
  textRemovedLines: string[];
  summary: string;
}

export interface SystemUtilitySnapshot {
  configDir: string;
  evolveDir: string;
  visionDir: string;
  memoryDir: string;
  skillVectorCount: number;
  customToolCount: number;
  trackedToolCount: number;
  harnessPatternCount: number;
  screenshotRagCount: number;
  episodicMemoryFiles: number;
  chatSessionFiles: number;
  checkpointWorkspaces: number;
  usageTotalTurns: number;
  mcpServerCount: number;
  recentProjectsCount: number;
}

export interface ChatSessionRecord {
  id: string;
  title: string;
  updatedAt: string;
  messages: unknown[];
}

export interface ChatMessageInput {
  role: 'system' | 'user' | 'assistant' | 'tool';
  content: string;
  toolCalls?: Array<{ id: string; name: string; arguments: unknown }>;
  toolCallId?: string | null;
  toolName?: string | null;
}

export type AgentEvent =
  | { type: 'status'; turn_id: string; phase: string; detail: string }
  | { type: 'text_delta'; turn_id: string; delta: string }
  | { type: 'tool_start'; turn_id: string; call_id: string; tool_name: string; arguments: unknown }
  | {
      type: 'approval_required';
      turn_id: string;
      request_id: string;
      tool_name: string;
      summary: string;
      arguments: unknown;
    }
  | {
      type: 'tool_finished';
      turn_id: string;
      call_id: string;
      tool_name: string;
      success: boolean;
      output: string;
      changed_file?: string | null;
      diff_preview?: string | null;
    }
  | { type: 'checkpoint_created'; turn_id: string; checkpoint: CheckpointRecord }
  | {
      type: 'browser_activity';
      turn_id: string;
      action: string;
      status: 'running' | 'done' | 'error';
      url: string;
      title: string;
      selector?: string | null;
      text_preview?: string | null;
      status_detail: string;
      screenshot_base64?: string | null;
      dom_report?: {
        url?: string;
        title?: string;
        textExcerpt?: string;
        interactiveCount?: number;
        brokenImages?: number;
        horizontalOverflowPx?: number;
        consoleErrors?: string[];
      } | null;
      content_markdown?: string | null;
      model_label: string;
    }
  | { type: 'turn_completed'; turn_id: string; final_text: string }
  | { type: 'turn_failed'; turn_id: string; error: { code: string; message: string } };

export const isTauriRuntime = (): boolean =>
  typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export async function pickFolderDialog(title: string): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await openDialog({ directory: true, multiple: false, title });
  return typeof selected === 'string' ? selected : null;
}

export const ipc = {
  getProviderPresets: (): Promise<ProviderPreset[]> => invoke('get_provider_presets'),
  listProviders: (): Promise<ProvidersListResponse> => invoke('list_providers'),
  saveProvider: (config: ProviderConfigInput, setActive: boolean): Promise<ProviderSummary> =>
    invoke('save_provider', { config, setActive }),
  setActiveProvider: (id: string): Promise<void> => invoke('set_active_provider', { id }),
  deleteProvider: (id: string): Promise<void> => invoke('delete_provider', { id }),
  testProviderConnection: (config: ProviderConfigInput): Promise<ConnectionCheckResult> =>
    invoke('test_provider_connection', { config }),

  listRecentProjects: (): Promise<RecentProject[]> => invoke('list_recent_projects'),
  createProject: (parentDir: string, name: string, template: ProjectTemplate): Promise<string> =>
    invoke('create_project', { parentDir, name, template }),
  openWorkspace: (path: string): Promise<string> => invoke('open_workspace', { path }),
  readTree: (includeIgnored = false): Promise<FileNode[]> => invoke('read_tree', { includeIgnored }),
  readFile: (path: string): Promise<string> => invoke('read_file', { path }),
  readFileBinary: (path: string): Promise<FileBinaryPayload> =>
    invoke('read_file_binary', { path }),
  writeFile: (path: string, content: string): Promise<string> =>
    invoke('write_file', { path, content }),
  createEntry: (path: string, isDir: boolean): Promise<string> =>
    invoke('create_entry', { path, isDir }),
  renameEntry: (from: string, to: string): Promise<string> => invoke('rename_entry', { from, to }),
  deleteEntry: (path: string): Promise<void> => invoke('delete_entry', { path }),
  searchWorkspace: (query: string, maxResults = 100): Promise<SearchMatch[]> =>
    invoke('search_workspace', { query, maxResults }),

  listShellProfiles: (): Promise<ShellProfile[]> => invoke('list_shell_profiles'),
  spawnTerminal: (profileId: string, cols: number, rows: number): Promise<string> =>
    invoke('spawn_terminal', { profileId, cols, rows }),
  writeTerminal: (sessionId: string, data: string): Promise<void> =>
    invoke('write_terminal', { sessionId, data }),
  resizeTerminal: (sessionId: string, cols: number, rows: number): Promise<void> =>
    invoke('resize_terminal', { sessionId, cols, rows }),
  closeTerminal: (sessionId: string): Promise<void> => invoke('close_terminal', { sessionId }),

  getAgentMode: (): Promise<AgentMode> => invoke('get_agent_mode'),
  setAgentMode: (mode: AgentMode): Promise<AgentMode> => invoke('set_agent_mode', { mode }),
  resolveToolApproval: (requestId: string, approved: boolean): Promise<boolean> =>
    invoke('resolve_tool_approval', { requestId, approved }),
  cancelAgentTurn: (): Promise<void> => invoke('cancel_agent_turn'),
  startAgentTurn: (
    turnId: string,
    providerId: string | null,
    history: ChatMessageInput[],
    threadId?: string,
  ): Promise<string> =>
    invoke('start_agent_turn', {
      turnId,
      threadId: threadId ?? null,
      providerId,
      history,
    }),

  listChatSessions: (): Promise<ChatSessionRecord[]> => invoke('list_chat_sessions'),
  saveChatSession: (session: ChatSessionRecord): Promise<ChatSessionRecord[]> =>
    invoke('save_chat_session', { session }),
  deleteChatSession: (sessionId: string): Promise<ChatSessionRecord[]> =>
    invoke('delete_chat_session', { sessionId }),
  forkChatSession: (
    sourceSessionId: string,
    upToMessageCount?: number,
    customTitle?: string,
  ): Promise<ChatSessionRecord> =>
    invoke('fork_chat_session', {
      sourceSessionId,
      upToMessageCount: upToMessageCount ?? null,
      customTitle: customTitle ?? null,
    }),

  listCheckpoints: (threadId?: string): Promise<CheckpointRecord[]> =>
    invoke('list_checkpoints', { threadId: threadId ?? null }),
  diffCheckpoint: (checkpointId: string): Promise<CheckpointDiffDetail> =>
    invoke('diff_checkpoint', { checkpointId }),
  rollbackCheckpoint: (checkpointId: string): Promise<RollbackOutcome> =>
    invoke('rollback_checkpoint', { checkpointId }),

  getGitStatus: (): Promise<GitStatusSnapshot> => invoke('get_git_status'),
  gitInitWorkspace: (): Promise<GitStatusSnapshot> => invoke('git_init_workspace'),
  gitCheckoutBranch: (branch: string, create: boolean): Promise<GitStatusSnapshot> =>
    invoke('git_checkout_workspace_branch', { branch, create }),
  gitCommitWorkspace: (message: string, push: boolean): Promise<GitStatusSnapshot> =>
    invoke('git_commit_workspace', { message, push }),
  gitCreateWorktree: (branch: string): Promise<string> =>
    invoke('git_create_workspace_worktree', { branch }),
  gitRemoveWorktree: (worktreePath: string): Promise<GitStatusSnapshot> =>
    invoke('git_remove_workspace_worktree', { worktreePath }),

  getUsageDashboard: (): Promise<UsageDashboardSnapshot> => invoke('get_usage_dashboard'),
  clearUsageMetrics: (): Promise<UsageDashboardSnapshot> => invoke('clear_usage_metrics'),

  listInstalledSkills: (): Promise<InstalledDiskSkill[]> => invoke('list_installed_skills'),
  saveWorkspaceSkill: (
    name: string,
    description: string,
    body: string,
  ): Promise<InstalledDiskSkill> => invoke('save_workspace_skill', { name, description, body }),
  toggleDiskSkill: (path: string, enabled: boolean): Promise<InstalledDiskSkill[]> =>
    invoke('toggle_disk_skill', { path, enabled }),
  deleteDiskSkill: (path: string): Promise<InstalledDiskSkill[]> =>
    invoke('delete_disk_skill', { path }),

  listArtifacts: (): Promise<ArtifactRecord[]> => invoke('list_artifacts'),
  saveArtifact: (artifact: SaveArtifactInput): Promise<ArtifactRecord> =>
    invoke('save_artifact', { artifact }),
  deleteArtifact: (id: string): Promise<ArtifactRecord[]> => invoke('delete_artifact', { id }),
  exportArtifactToWorkspace: (id: string, targetPath?: string): Promise<string> =>
    invoke('export_artifact_to_workspace', { id, targetPath: targetPath ?? null }),
  webSearchQuery: (query: string, maxResults = 8): Promise<WebSearchResult[]> =>
    invoke('web_search_query', { query, maxResults }),
  fetchWebpageUrl: (url: string, maxChars = 8000): Promise<WebPageContent> =>
    invoke('fetch_webpage_url', { url, maxChars }),

  getMcpRegistry: (): Promise<McpRegistrySnapshot> => invoke('get_mcp_registry'),
  refreshMcpStoreFromGithub: (query?: string): Promise<McpRegistrySnapshot> =>
    invoke('refresh_mcp_store_from_github', { query: query?.trim() || null }),
  installStoreItem: (catalogId: string): Promise<McpRegistrySnapshot> =>
    invoke('install_store_item', { catalogId }),
  saveMcpServer: (server: McpServerRecord): Promise<McpRegistrySnapshot> =>
    invoke('save_mcp_server', { server }),
  toggleMcpServer: (id: string, enabled: boolean): Promise<McpRegistrySnapshot> =>
    invoke('toggle_mcp_server', { id, enabled }),
  deleteMcpServer: (id: string): Promise<McpRegistrySnapshot> =>
    invoke('delete_mcp_server', { id }),
  connectMcpServer: (id: string): Promise<McpRegistrySnapshot> =>
    invoke('connect_mcp_server', { id }),
  saveAgentPlugin: (plugin: AgentPluginRecord): Promise<McpRegistrySnapshot> =>
    invoke('save_agent_plugin', { plugin }),
  toggleAgentPlugin: (id: string, enabled: boolean): Promise<McpRegistrySnapshot> =>
    invoke('toggle_agent_plugin', { id, enabled }),
  deleteAgentPlugin: (id: string): Promise<McpRegistrySnapshot> =>
    invoke('delete_agent_plugin', { id }),

  getEvolveSnapshot: (): Promise<EvolveSnapshot> => invoke('get_evolve_snapshot'),
  toggleEvolveSkill: (idOrName: string, enabled: boolean): Promise<EvolveSnapshot> =>
    invoke('toggle_evolve_skill', { idOrName, enabled }),
  deleteEvolveSkill: (idOrName: string): Promise<EvolveSnapshot> =>
    invoke('delete_evolve_skill', { idOrName }),
  deleteCustomTool: (name: string): Promise<EvolveSnapshot> =>
    invoke('delete_custom_tool', { name }),
  deleteHarnessPattern: (id: string): Promise<EvolveSnapshot> =>
    invoke('delete_harness_pattern', { id }),

  getVisionSnapshot: (): Promise<VisionSnapshot> => invoke('get_vision_snapshot'),
  updateVisionConfig: (config: VisionConfig): Promise<VisionSnapshot> =>
    invoke('update_vision_config', { config }),
  prepareVisionModel: (): Promise<VisionAnalyzeOutput> => invoke('prepare_vision_model'),
  takeScreenCapture: (
    target = 'primary',
    note?: string,
    analyze = true,
  ): Promise<VisionCaptureAndAnalyzeResult> =>
    invoke('take_screen_capture_cmd', { target, note: note ?? null, analyze }),
  captureWebsiteSs: (
    url: string,
    note?: string,
    analyze = true,
  ): Promise<VisionCaptureAndAnalyzeResult> =>
    invoke('capture_website_ss_cmd', { url, note: note ?? null, analyze }),
  ingestUserScreenshot: (
    filename: string,
    base64Data: string,
    note?: string,
    analyze = false,
  ): Promise<VisionCaptureAndAnalyzeResult> =>
    invoke('ingest_user_screenshot', {
      filename,
      base64Data,
      note: note ?? null,
      analyze,
    }),
  analyzeScreenshot: (
    ssIdOrPath: string,
    prompt?: string,
    mode = 'vqa',
  ): Promise<VisionCaptureAndAnalyzeResult> =>
    invoke('analyze_screenshot_cmd', {
      ssIdOrPath,
      prompt: prompt ?? null,
      mode,
    }),
  compareScreenshots: (
    oldId?: string,
    newId?: string,
    note?: string,
  ): Promise<ScreenComparisonResult> =>
    invoke('compare_screenshots_cmd', {
      oldId: oldId ?? null,
      newId: newId ?? null,
      note: note ?? null,
    }),
  deleteScreenshotRagEntry: (id: string): Promise<VisionSnapshot> =>
    invoke('delete_screenshot_rag_entry', { id }),
  browserControl: (params: {
    action: string;
    url?: string;
    selector?: string;
    text?: string;
    expression?: string;
    width?: number;
    height?: number;
  }): Promise<unknown> =>
    invoke('browser_control_cmd', {
      action: params.action,
      url: params.url ?? null,
      selector: params.selector ?? null,
      text: params.text ?? null,
      expression: params.expression ?? null,
      width: params.width ?? null,
      height: params.height ?? null,
    }),

  getUtilitySnapshot: (): Promise<SystemUtilitySnapshot> => invoke('get_utility_snapshot'),
  resetAgentMemory: (scope: string): Promise<SystemUtilitySnapshot> =>
    invoke('reset_agent_memory', { scope }),
  closeHarnessBrowser: (): Promise<void> => invoke('close_harness_browser'),

  onWorkspaceFsChanged: (cb: () => void): Promise<UnlistenFn> =>
    listen('workspace:fs_changed', () => cb()),
  onTerminalOutput: (
    cb: (payload: { sessionId: string; data: string }) => void,
  ): Promise<UnlistenFn> => listen('terminal:output', (ev) => cb(ev.payload as { sessionId: string; data: string })),
  onTerminalExit: (cb: (payload: { sessionId: string }) => void): Promise<UnlistenFn> =>
    listen('terminal:exit', (ev) => cb(ev.payload as { sessionId: string })),
  onAgentEvent: (cb: (ev: AgentEvent) => void): Promise<UnlistenFn> =>
    listen('agent:event', (ev) => cb(ev.payload as AgentEvent)),
};
