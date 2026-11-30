import { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Activity, Command, FileText, FolderGit2, GitBranch, PanelBottom, PanelLeft, PanelRight, Settings, Settings2 } from 'lucide-react';
import { StartupIntro } from './components/StartupIntro';
import { ProviderSetup } from './components/ProviderSetup';
import { ProjectHub } from './components/ProjectHub';
import { FileExplorer } from './components/FileExplorer';
import {
  AI_BROWSER_TAB_PATH,
  isBinaryPreviewExtension,
  type AgentFileDiff,
  type AiBrowserState,
  type BrowserDomSnapshot,
  type OpenTab,
} from './lib/fileKinds';
import type { PaletteCommand, PaletteMode } from './components/CommandPalette';
import {
  AgentChatPanel,
  applyAgentEventToThread,
  type ChatThreadItem,
  type PendingApproval,
  type QueuedTurnItem,
} from './components/AgentChatPanel';

const EditorPane = lazy(() =>
  import('./components/EditorPane').then((m) => ({ default: m.EditorPane })),
);
const TerminalDock = lazy(() =>
  import('./components/TerminalDock').then((m) => ({ default: m.TerminalDock })),
);
const ArtifactsPanel = lazy(() =>
  import('./components/ArtifactsPanel').then((m) => ({ default: m.ArtifactsPanel })),
);
const McpStoreModal = lazy(() =>
  import('./components/McpStoreModal').then((m) => ({ default: m.McpStoreModal })),
);
const GitWorkbenchModal = lazy(() =>
  import('./components/GitWorkbenchModal').then((m) => ({ default: m.GitWorkbenchModal })),
);
const UsageMetricsModal = lazy(() =>
  import('./components/UsageMetricsModal').then((m) => ({ default: m.UsageMetricsModal })),
);
const SettingsModal = lazy(() =>
  import('./components/SettingsModal').then((m) => ({ default: m.SettingsModal })),
);
const CommandPalette = lazy(() =>
  import('./components/CommandPalette').then((m) => ({ default: m.CommandPalette })),
);
import {
  ipc,
  isTauriRuntime,
  type AgentMode,
  type ArtifactRecord,
  type ChatMessageInput,
  type ChatSessionRecord,
  type CheckpointDiffDetail,
  type CheckpointRecord,
  type EvolveSnapshot,
  type FileNode,
  type GitStatusSnapshot,
  type InstalledDiskSkill,
  type McpRegistrySnapshot,
  type ProviderPreset,
  type ProviderSummary,
  type RecentProject,
  type ShellProfile,
  type SystemUtilitySnapshot,
  type UsageDashboardSnapshot,
  type VisionSnapshot,
} from './lib/ipc';

type Screen = 'startup' | 'providers' | 'projects' | 'workspace';

const FIRST_LAUNCH_KEY = 'zeor:first_launch_done';

const INITIAL_AI_BROWSER_STATE: AiBrowserState = {
  isOpen: false,
  isBrowsing: false,
  activeSubView: 'viewport',
  action: 'idle',
  url: '',
  title: '',
  selector: null,
  textPreview: null,
  statusDetail: '',
  screenshotBase64: null,
  domReport: null,
  contentMarkdown: null,
  modelLabel: 'Needle 3 Web Browser',
  steps: [],
};

export function App() {
  const [screen, setScreen] = useState<Screen>('startup');
  const [presets, setPresets] = useState<ProviderPreset[]>([]);
  const [providers, setProviders] = useState<ProviderSummary[]>([]);
  const [activeProviderId, setActiveProviderId] = useState<string | null>(null);
  const [recentProjects, setRecentProjects] = useState<RecentProject[]>([]);
  const [shellProfiles, setShellProfiles] = useState<ShellProfile[]>([]);

  const [workspacePath, setWorkspacePath] = useState<string | null>(null);
  const [tree, setTree] = useState<FileNode[]>([]);
  const [tabs, setTabs] = useState<OpenTab[]>([]);
  const [activeFilePath, setActiveFilePath] = useState<string | null>(null);
  const [aiBrowser, setAiBrowser] = useState<AiBrowserState>(INITIAL_AI_BROWSER_STATE);

  const [showExplorer, setShowExplorer] = useState(true);
  const [showTerminal, setShowTerminal] = useState(true);
  const [explorerWidth, setExplorerWidth] = useState(256);
  const [chatWidth, setChatWidth] = useState(380);
  const [artifactsWidth, setArtifactsWidth] = useState(340);
  const [terminalHeight, setTerminalHeight] = useState(230);
  const [showArtifacts, setShowArtifacts] = useState(false);
  const [artifacts, setArtifacts] = useState<ArtifactRecord[]>([]);
  const [mcpRegistry, setMcpRegistry] = useState<McpRegistrySnapshot>({
    servers: [],
    plugins: [],
    catalog: [],
  });
  const [diskSkills, setDiskSkills] = useState<InstalledDiskSkill[]>([]);
  const [evolveSnapshot, setEvolveSnapshot] = useState<EvolveSnapshot | null>(null);
  const [visionSnapshot, setVisionSnapshot] = useState<VisionSnapshot | null>(null);
  const [showMcpStore, setShowMcpStore] = useState(false);
  const [showGitWorkbench, setShowGitWorkbench] = useState(false);
  const [gitStatus, setGitStatus] = useState<GitStatusSnapshot | null>(null);
  const [checkpoints, setCheckpoints] = useState<CheckpointRecord[]>([]);
  const [initialCheckpointDiff, setInitialCheckpointDiff] = useState<CheckpointDiffDetail | null>(null);
  const [showUsageModal, setShowUsageModal] = useState(false);
  const [usageSnapshot, setUsageSnapshot] = useState<UsageDashboardSnapshot | null>(null);
  const [showSettingsModal, setShowSettingsModal] = useState(false);
  const [utilitySnapshot, setUtilitySnapshot] = useState<SystemUtilitySnapshot | null>(null);
  const [paletteMode, setPaletteMode] = useState<PaletteMode | null>(null);
  const [focusSearchSeq, setFocusSearchSeq] = useState(0);
  const [editorFontSize, setEditorFontSize] = useState(13);
  const [wordWrap, setWordWrap] = useState(false);
  const [minimapEnabled, setMinimapEnabled] = useState(false);
  const [jumpToLineRequest, setJumpToLineRequest] = useState<{
    path: string;
    line: number;
    seq: number;
  } | null>(null);
  const [queuedTurns, setQueuedTurns] = useState<QueuedTurnItem[]>([]);
  const [agentDiffs, setAgentDiffs] = useState<Record<string, AgentFileDiff>>({});
  const fileSnapshotsRef = useRef<Map<string, string>>(new Map());
  const tabsRef = useRef<OpenTab[]>([]);
  tabsRef.current = tabs;

  const [mode, setMode] = useState<AgentMode>('normal');
  const [agentRunning, setAgentRunning] = useState(false);
  const [agentStatusDetail, setAgentStatusDetail] = useState<string | null>(null);
  const [agentEditingPath, setAgentEditingPath] = useState<string | null>(null);
  const [pendingApproval, setPendingApproval] = useState<PendingApproval | null>(null);
  const [messages, setMessages] = useState<ChatThreadItem[]>([]);
  const [sessions, setSessions] = useState<ChatSessionRecord[]>([]);
  const [activeSessionId, setActiveSessionId] = useState<string>(() => `sess-${Date.now()}`);
  const [showChatSessions, setShowChatSessions] = useState(false);
  const [viewportWidth, setViewportWidth] = useState<number>(() =>
    typeof window !== 'undefined' ? window.innerWidth : 1440,
  );
  const sessionsRef = useRef<ChatSessionRecord[]>([]);
  sessionsRef.current = sessions;

  useEffect(() => {
    const onResize = () => setViewportWidth(window.innerWidth);
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  const refreshProvidersAndProjects = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const [presetList, provResp, recents, currentMode] = await Promise.all([
      ipc.getProviderPresets(),
      ipc.listProviders(),
      ipc.listRecentProjects(),
      ipc.getAgentMode(),
    ]);
    setPresets(presetList);
    setProviders(provResp.providers);
    setActiveProviderId(provResp.activeId ?? null);
    if (provResp.providers.length > 0) {
      try {
        window.localStorage.setItem(FIRST_LAUNCH_KEY, '1');
      } catch {
        // Storage unavailable
      }
    }
    setRecentProjects(recents);
    setMode(currentMode);
  }, []);

  useEffect(() => {
    void refreshProvidersAndProjects();
  }, [refreshProvidersAndProjects]);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    // Defer non-critical background registries until after startup logo zoom completes
    const timer = window.setTimeout(() => {
      void Promise.all([
        ipc.listShellProfiles().then(setShellProfiles).catch(() => {}),
        ipc.getMcpRegistry().then(setMcpRegistry).catch(() => {}),
        ipc.listInstalledSkills().then(setDiskSkills).catch(() => {}),
        ipc.getEvolveSnapshot().then((s) => s && setEvolveSnapshot(s)).catch(() => {}),
        ipc.getVisionSnapshot().then((v) => v && setVisionSnapshot(v)).catch(() => {}),
      ]);
    }, 1250);
    return () => window.clearTimeout(timer);
  }, []);

  const refreshTree = useCallback(async () => {
    if (!isTauriRuntime() || !workspacePath) return;
    const nodes = await ipc.readTree(false);
    setTree(nodes);
  }, [workspacePath]);

  // Debounce workspace file-system notifications so builds/installs don't flood readTree
  const treeDebounceRef = useRef<number | null>(null);
  useEffect(() => {
    if (!isTauriRuntime() || !workspacePath) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void ipc
      .onWorkspaceFsChanged(() => {
        if (disposed) return;
        if (treeDebounceRef.current !== null) {
          window.clearTimeout(treeDebounceRef.current);
        }
        treeDebounceRef.current = window.setTimeout(() => {
          treeDebounceRef.current = null;
          void refreshTree();
        }, 180);
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      });
    return () => {
      disposed = true;
      if (treeDebounceRef.current !== null) {
        window.clearTimeout(treeDebounceRef.current);
      }
      unlisten?.();
    };
  }, [workspacePath, refreshTree]);

  const startHorizontalDrag = (
    e: React.MouseEvent,
    startVal: number,
    min: number,
    max: number,
    sign: 1 | -1,
    setter: (v: number) => void,
  ) => {
    e.preventDefault();
    const startX = e.clientX;
    const onMove = (ev: MouseEvent) => {
      const next = Math.min(max, Math.max(min, startVal + (ev.clientX - startX) * sign));
      setter(next);
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  const startVerticalDrag = (e: React.MouseEvent) => {
    e.preventDefault();
    const startY = e.clientY;
    const startH = terminalHeight;
    const onMove = (ev: MouseEvent) => {
      const next = Math.min(480, Math.max(120, startH - (ev.clientY - startY)));
      setTerminalHeight(next);
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  const refreshArtifacts = useCallback(async () => {
    if (!isTauriRuntime() || !workspacePath) return;
    const list = await ipc.listArtifacts();
    setArtifacts(list);
  }, [workspacePath]);

  const refreshInstalledSkills = useCallback(async () => {
    if (!isTauriRuntime()) return;
    const [list, evo, vis] = await Promise.all([
      ipc.listInstalledSkills().catch(() => [] as InstalledDiskSkill[]),
      ipc.getEvolveSnapshot().catch(() => null),
      ipc.getVisionSnapshot().catch(() => null),
    ]);
    setDiskSkills(list);
    if (evo) setEvolveSnapshot(evo);
    if (vis) setVisionSnapshot(vis);
  }, []);

  const refreshGitAndCheckpoints = useCallback(async () => {
    if (!isTauriRuntime() || !workspacePath) return;
    const [gs, cps] = await Promise.all([
      ipc.getGitStatus().catch(() => null),
      ipc.listCheckpoints().catch(() => [] as CheckpointRecord[]),
    ]);
    if (gs) setGitStatus(gs);
    setCheckpoints(cps);
  }, [workspacePath]);

  const openSettings = useCallback(async () => {
    setShowSettingsModal(true);
    if (isTauriRuntime()) {
      const snap = await ipc.getUtilitySnapshot().catch(() => null);
      if (snap) setUtilitySnapshot(snap);
    }
  }, []);

  const handleResetMemoryScope = useCallback(
    async (scope: string) => {
      if (!isTauriRuntime()) return;
      const updated = await ipc.resetAgentMemory(scope);
      setUtilitySnapshot(updated);
      if (scope === 'episodic' || scope === 'all') {
        setMessages([]);
        setSessions([]);
      }
      if (scope === 'recent_projects') {
        setRecentProjects([]);
      }
      await refreshInstalledSkills();
      await refreshGitAndCheckpoints();
    },
    [refreshInstalledSkills, refreshGitAndCheckpoints],
  );

  const handleOpenProject = async (path: string) => {
    const cleanInput = path.replace(/^\\\\\?\\UNC\\/, '\\\\').replace(/^\\\\\?\\/, '');
    const openedRaw = isTauriRuntime() ? await ipc.openWorkspace(cleanInput) : cleanInput;
    const opened = openedRaw.replace(/^\\\\\?\\UNC\\/, '\\\\').replace(/^\\\\\?\\/, '');
    setWorkspacePath(opened);
    setTabs([]);
    setActiveFilePath(null);
    setMessages([]);
    if (isTauriRuntime()) {
      const [nodes, recents, savedSessions, savedArtifacts, gs, cps, skillsList, evoSnap] = await Promise.all([
        ipc.readTree(false),
        ipc.listRecentProjects(),
        ipc.listChatSessions(),
        ipc.listArtifacts(),
        ipc.getGitStatus().catch(() => null),
        ipc.listCheckpoints().catch(() => [] as CheckpointRecord[]),
        ipc.listInstalledSkills().catch(() => [] as InstalledDiskSkill[]),
        ipc.getEvolveSnapshot().catch(() => null),
      ]);
      setTree(nodes);
      setRecentProjects(recents);
      setSessions(savedSessions);
      setArtifacts(savedArtifacts);
      setGitStatus(gs);
      setCheckpoints(cps);
      setDiskSkills(skillsList);
      setEvolveSnapshot(evoSnap);
      if (savedSessions.length > 0) {
        setActiveSessionId(savedSessions[0].id);
        setMessages((savedSessions[0].messages as ChatThreadItem[]) ?? []);
      } else {
        setActiveSessionId(`sess-${Date.now()}`);
      }
    } else {
      setSessions([]);
      setArtifacts([]);
      setGitStatus(null);
      setCheckpoints([]);
      setActiveSessionId(`sess-${Date.now()}`);
    }
    setScreen('workspace');
  };

  // Auto-persist active session messages after turns complete
  useEffect(() => {
    if (!isTauriRuntime() || !workspacePath || agentRunning || messages.length === 0) return;
    const existing = sessionsRef.current.find((s) => s.id === activeSessionId);
    const firstUser = messages.find((m) => m.role === 'user')?.content ?? '';
    const autoTitle =
      existing?.title && existing.title !== 'New Chat'
        ? existing.title
        : firstUser.trim().slice(0, 44) || 'New Chat';
    const timer = window.setTimeout(() => {
      void ipc
        .saveChatSession({
          id: activeSessionId,
          title: autoTitle,
          updatedAt: new Date().toISOString(),
          messages,
        })
        .then(setSessions)
        .catch(() => {});
    }, 150);
    return () => window.clearTimeout(timer);
  }, [messages, agentRunning, workspacePath, activeSessionId]);

  const handleOpenFile = async (relativePath: string) => {
    const existing = tabs.find((t) => t.path === relativePath);
    if (existing) {
      setActiveFilePath(relativePath);
      return;
    }
    if (isTauriRuntime() && isBinaryPreviewExtension(relativePath)) {
      const bin = await ipc.readFileBinary(relativePath);
      setTabs((prev) => [
        ...prev,
        {
          path: relativePath,
          content: '',
          savedContent: '',
          binaryBase64: bin.base64,
          mimeType: bin.mimeType,
          sizeBytes: bin.sizeBytes,
        },
      ]);
      setActiveFilePath(relativePath);
      return;
    }
    const content = isTauriRuntime() ? await ipc.readFile(relativePath) : '';
    setTabs((prev) => [...prev, { path: relativePath, content, savedContent: content }]);
    setActiveFilePath(relativePath);
  };

  const handleSaveFile = async (relativePath: string) => {
    const tab = tabs.find((t) => t.path === relativePath);
    if (!tab || tab.binaryBase64) return;
    if (isTauriRuntime()) {
      await ipc.writeFile(relativePath, tab.content);
    }
    setTabs((prev) =>
      prev.map((t) => (t.path === relativePath ? { ...t, savedContent: t.content } : t)),
    );
  };

  const handleCloseTab = (relativePath: string) => {
    if (relativePath === AI_BROWSER_TAB_PATH) {
      setAiBrowser((prev) => ({ ...prev, isOpen: false }));
      if (activeFilePath === AI_BROWSER_TAB_PATH) {
        setActiveFilePath(tabsRef.current[0]?.path ?? null);
      }
      return;
    }
    setTabs((prev) => {
      const next = prev.filter((t) => t.path !== relativePath);
      if (activeFilePath === relativePath) {
        setActiveFilePath(next[0]?.path ?? (aiBrowser.isOpen ? AI_BROWSER_TAB_PATH : null));
      }
      return next;
    });
  };

  const applyManualBrowserResult = (action: string, targetUrl: string, res: unknown) => {
    const obj = (res && typeof res === 'object' ? res : {}) as {
      dom?: BrowserDomSnapshot | null;
      screenshotBase64?: string | null;
      status?: string;
    };
    const dom = obj.dom ?? null;
    const resolvedUrl = dom?.url || targetUrl;
    const resolvedTitle = dom?.title || '';
    setAiBrowser((prev) => ({
      ...prev,
      isOpen: true,
      isBrowsing: false,
      activeSubView: obj.screenshotBase64 ? 'viewport' : prev.activeSubView,
      action,
      url: resolvedUrl || prev.url,
      title: resolvedTitle || prev.title,
      statusDetail: obj.status || `Loaded ${resolvedUrl || prev.url}`,
      screenshotBase64: obj.screenshotBase64 ?? prev.screenshotBase64,
      domReport: dom ?? prev.domReport,
      modelLabel: 'Zeor Browser',
      steps: [
        ...prev.steps.slice(-24),
        {
          id: `manual-${Date.now()}`,
          action,
          status: 'done',
          url: resolvedUrl || prev.url,
          title: resolvedTitle,
          statusDetail: obj.status || `Loaded ${resolvedUrl}`,
          modelLabel: 'Zeor Browser',
          timestamp: new Date().toLocaleTimeString(),
        },
      ],
    }));
  };

  const handleBrowserNavigate = async (url: string) => {
    if (!isTauriRuntime()) return;
    setAiBrowser((prev) => ({
      ...prev,
      isOpen: true,
      isBrowsing: true,
      action: 'navigate',
      url,
      statusDetail: `Opening ${url}`,
    }));
    try {
      const res = await ipc.browserControl({ action: 'navigate', url });
      applyManualBrowserResult('navigate', url, res);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setAiBrowser((prev) => ({
        ...prev,
        isBrowsing: false,
        statusDetail: `ERROR: ${msg}`,
      }));
    }
  };

  const handleBrowserRefresh = async () => {
    if (!isTauriRuntime()) return;
    const targetUrl = aiBrowser.url || 'https://cactuscompute.com/needle';
    setAiBrowser((prev) => ({
      ...prev,
      isBrowsing: true,
      action: 'dom',
      statusDetail: `Refreshing ${targetUrl}`,
    }));
    try {
      const res = aiBrowser.url
        ? await ipc.browserControl({ action: 'dom' })
        : await ipc.browserControl({ action: 'navigate', url: targetUrl });
      applyManualBrowserResult('refresh', targetUrl, res);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setAiBrowser((prev) => ({
        ...prev,
        isBrowsing: false,
        statusDetail: `ERROR: ${msg}`,
      }));
    }
  };

  // Global VS Code IDE keyboard shortcuts across workspace
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const ctrl = e.ctrlKey || e.metaKey;
      const key = e.key.toLowerCase();

      if (e.key === 'F1' || (ctrl && e.shiftKey && key === 'p')) {
        if (screen === 'workspace') {
          e.preventDefault();
          setPaletteMode('commands');
        }
        return;
      }
      if (ctrl && key === ',') {
        e.preventDefault();
        void openSettings();
        return;
      }
      if (screen !== 'workspace') return;

      if (ctrl && !e.shiftKey && key === 'p') {
        e.preventDefault();
        setPaletteMode('files');
      } else if (ctrl && !e.shiftKey && key === 'g') {
        e.preventDefault();
        setPaletteMode('goto');
      } else if (ctrl && e.shiftKey && key === 'f') {
        e.preventDefault();
        setShowExplorer(true);
        setFocusSearchSeq((n) => n + 1);
      } else if (ctrl && key === 'b') {
        e.preventDefault();
        setShowExplorer((v) => !v);
      } else if (ctrl && e.key === '`') {
        e.preventDefault();
        setShowTerminal((v) => !v);
      } else if (ctrl && key === 'm' && !e.shiftKey) {
        e.preventDefault();
        setMinimapEnabled((v) => !v);
      } else if (ctrl && e.shiftKey && key === 'm') {
        e.preventDefault();
        setShowMcpStore(true);
      } else if (ctrl && e.shiftKey && key === 'g') {
        e.preventDefault();
        setShowGitWorkbench(true);
        void refreshGitAndCheckpoints();
      } else if (ctrl && e.shiftKey && key === 'a') {
        e.preventDefault();
        setShowArtifacts((v) => !v);
      } else if (ctrl && e.shiftKey && key === 'h') {
        e.preventDefault();
        setShowChatSessions((v) => !v);
      } else if (ctrl && key === 'w') {
        if (activeFilePath) {
          e.preventDefault();
          handleCloseTab(activeFilePath);
        }
      } else if (e.altKey && !ctrl && key === 'z') {
        e.preventDefault();
        setWordWrap((v) => !v);
      } else if (ctrl && (e.key === '=' || e.key === '+')) {
        e.preventDefault();
        setEditorFontSize((s) => Math.min(24, s + 1));
      } else if (ctrl && e.key === '-') {
        e.preventDefault();
        setEditorFontSize((s) => Math.max(10, s - 1));
      } else if (ctrl && e.key === '0') {
        e.preventDefault();
        setEditorFontSize(13);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [screen, activeFilePath, openSettings, refreshGitAndCheckpoints]);

  const handleOpenFileReload = async (
    relativePath: string,
    recordDiff = false,
    diffPreview?: string | null,
  ) => {
    if (!isTauriRuntime()) return;
    if (isBinaryPreviewExtension(relativePath)) {
      try {
        const bin = await ipc.readFileBinary(relativePath);
        setTabs((prev) => {
          const exists = prev.some((t) => t.path === relativePath);
          const nextTab: OpenTab = {
            path: relativePath,
            content: '',
            savedContent: '',
            binaryBase64: bin.base64,
            mimeType: bin.mimeType,
            sizeBytes: bin.sizeBytes,
          };
          return exists
            ? prev.map((t) => (t.path === relativePath ? nextTab : t))
            : [...prev, nextTab];
        });
        setActiveFilePath(relativePath);
      } catch {
        // Ignore reload error
      }
      return;
    }
    try {
      const fresh = await ipc.readFile(relativePath);
      const snapshotBefore = fileSnapshotsRef.current.get(relativePath);
      const existingTab = tabsRef.current.find((t) => t.path === relativePath);
      const before = snapshotBefore ?? existingTab?.savedContent ?? '';

      if (recordDiff && before !== fresh) {
        let added = 0;
        let removed = 0;
        if (diffPreview) {
          for (const line of diffPreview.split('\n')) {
            if (line.startsWith('+') && !line.startsWith('+++')) added++;
            else if (line.startsWith('-') && !line.startsWith('---')) removed++;
          }
        } else {
          added = fresh.split('\n').length;
          removed = before ? before.split('\n').length : 0;
        }
        setAgentDiffs((prev) => ({
          ...prev,
          [relativePath]: { before, after: fresh, viewDiff: true, added, removed },
        }));
      }
      fileSnapshotsRef.current.delete(relativePath);

      setTabs((prev) => {
        const exists = prev.some((t) => t.path === relativePath);
        if (!exists) {
          return [...prev, { path: relativePath, content: fresh, savedContent: fresh }];
        }
        return prev.map((t) =>
          t.path === relativePath ? { ...t, content: fresh, savedContent: fresh } : t,
        );
      });
      setActiveFilePath(relativePath);
    } catch {
      // Ignore reload failure if file was deleted
    }
  };

  const handleSendAgentMessage = useCallback(async (prompt: string) => {
    if (!isTauriRuntime()) return;
    const turnId = `turn-${Date.now()}`;
    const userMsgId = `user-${Date.now()}`;
    const assistantId = `ast-${Date.now()}`;
    const turnMode = mode;

    const contextualPrompt =
      activeFilePath && !prompt.includes(activeFilePath)
        ? `${prompt}\n\n[Open editor file: ${activeFilePath}]`
        : prompt;

    const history: ChatMessageInput[] = [
      ...messages.map((m) => ({ role: m.role, content: m.content })),
      { role: 'user', content: contextualPrompt },
    ];

    setMessages((prev) => [
      ...prev,
      { id: userMsgId, role: 'user', content: prompt, tools: [] },
      { id: assistantId, role: 'assistant', content: '', tools: [], modeCreated: turnMode },
    ]);
    setAgentRunning(true);
    setAgentStatusDetail('Connecting to model');

    let deltaBuffer = '';
    let rafId: number | null = null;
    const flushDeltas = () => {
      rafId = null;
      if (!deltaBuffer) return;
      const chunk = deltaBuffer;
      deltaBuffer = '';
      setMessages((prev) =>
        applyAgentEventToThread(prev, assistantId, {
          type: 'text_delta',
          turn_id: turnId,
          delta: chunk,
        }),
      );
    };

    const unlisten = await ipc.onAgentEvent((ev) => {
      if (ev.turn_id !== turnId) return;
      if (ev.type === 'text_delta') {
        deltaBuffer += ev.delta;
        if (rafId === null) {
          rafId = window.requestAnimationFrame(flushDeltas);
        }
        return;
      }
      if (rafId !== null) {
        window.cancelAnimationFrame(rafId);
        flushDeltas();
      }
      if (ev.type === 'status') {
        setAgentStatusDetail(ev.detail);
      } else if (ev.type === 'approval_required') {
        setPendingApproval({
          requestId: ev.request_id,
          toolName: ev.tool_name,
          summary: ev.summary,
        });
      } else if (ev.type === 'checkpoint_created') {
        setCheckpoints((prev) => [ev.checkpoint, ...prev.filter((c) => c.id !== ev.checkpoint.id)]);
      } else if (ev.type === 'browser_activity') {
        setActiveFilePath(AI_BROWSER_TAB_PATH);
        setAiBrowser((prev) => {
          const nextSubView: AiBrowserState['activeSubView'] = ev.screenshot_base64
            ? 'viewport'
            : ev.content_markdown && !prev.screenshotBase64
              ? 'markdown'
              : prev.activeSubView;
          const stepId = `${ev.turn_id}-${ev.action}-${ev.url}-${ev.selector ?? ''}`;
          const existingIdx = prev.steps.findIndex((s) => s.id === stepId);
          const nextStep = {
            id: stepId,
            action: ev.action,
            status: ev.status,
            url: ev.url || prev.url,
            title: ev.title || prev.title,
            selector: ev.selector ?? null,
            textPreview: ev.text_preview ?? null,
            statusDetail: ev.status_detail,
            modelLabel: ev.model_label || prev.modelLabel,
            timestamp: new Date().toLocaleTimeString(),
          };
          const steps =
            existingIdx >= 0
              ? prev.steps.map((s, idx) => (idx === existingIdx ? nextStep : s))
              : [...prev.steps.slice(-24), nextStep];
          return {
            isOpen: true,
            isBrowsing: ev.status === 'running',
            activeSubView: nextSubView,
            action: ev.action,
            url: ev.url || prev.url,
            title: ev.title || prev.title,
            selector: ev.selector ?? null,
            textPreview: ev.text_preview ?? null,
            statusDetail: ev.status_detail,
            screenshotBase64: ev.screenshot_base64 ?? prev.screenshotBase64,
            domReport: ev.dom_report ?? prev.domReport,
            contentMarkdown: ev.content_markdown ?? prev.contentMarkdown,
            modelLabel: ev.model_label || prev.modelLabel,
            steps,
          };
        });
      } else if (ev.type === 'tool_start') {
        if (ev.tool_name === 'run_command') {
          setShowTerminal(true);
        }
        const args = ev.arguments as { path?: string } | undefined;
        if (args?.path && (ev.tool_name === 'write_file' || ev.tool_name === 'edit_file')) {
          setAgentEditingPath(args.path);
          const targetPath = args.path;
          const openTab = tabsRef.current.find((t) => t.path === targetPath);
          if (openTab) {
            fileSnapshotsRef.current.set(targetPath, openTab.savedContent);
          } else if (!fileSnapshotsRef.current.has(targetPath)) {
            void ipc
              .readFile(targetPath)
              .then((cur) => {
                if (!fileSnapshotsRef.current.has(targetPath)) {
                  fileSnapshotsRef.current.set(targetPath, cur);
                }
              })
              .catch(() => {
                if (!fileSnapshotsRef.current.has(targetPath)) {
                  fileSnapshotsRef.current.set(targetPath, '');
                }
              });
          }
        }
      } else if (ev.type === 'tool_finished') {
        setAgentEditingPath(null);
        if (ev.tool_name === 'save_artifact' && ev.success) {
          void refreshArtifacts();
          setShowArtifacts(true);
        }
        if (ev.changed_file) {
          void refreshTree();
          if (ev.tool_name === 'delete_file') {
            handleCloseTab(ev.changed_file);
          } else if (ev.tool_name !== 'create_dir') {
            void handleOpenFileReload(ev.changed_file, true, ev.diff_preview);
          }
        }
      }
      setMessages((prev) => applyAgentEventToThread(prev, assistantId, ev));
    });

    try {
      await ipc.startAgentTurn(turnId, activeProviderId, history, activeSessionId);
    } catch (err) {
      const msg =
        typeof err === 'object' && err !== null && 'message' in err
          ? String((err as { message: string }).message)
          : String(err);
      setMessages((prev) =>
        prev.map((m) => (m.id === assistantId ? { ...m, content: `Error: ${msg}` } : m)),
      );
    } finally {
      if (rafId !== null) {
        window.cancelAnimationFrame(rafId);
      }
      flushDeltas();
      unlisten();
      setAgentRunning(false);
      setAgentStatusDetail(null);
      setAgentEditingPath(null);
      setPendingApproval(null);
      setAiBrowser((prev) => (prev.isBrowsing ? { ...prev, isBrowsing: false } : prev));
      void Promise.all([
        refreshTree(),
        refreshGitAndCheckpoints(),
        refreshInstalledSkills(),
      ]);
    }
  }, [activeFilePath, activeProviderId, activeSessionId, messages, mode, refreshArtifacts, refreshGitAndCheckpoints, refreshInstalledSkills, refreshTree]);

  // Auto-dispatch next queued turn once current turn settles cleanly
  useEffect(() => {
    if (agentRunning || pendingApproval || queuedTurns.length === 0) return;
    const [next, ...rest] = queuedTurns;
    setQueuedTurns(rest);
    void handleSendAgentMessage(next.prompt);
  }, [agentRunning, pendingApproval, queuedTurns, handleSendAgentMessage]);

  const handleInspectCheckpoint = async (checkpointId: string) => {
    const detail = await ipc.diffCheckpoint(checkpointId);
    setInitialCheckpointDiff(detail);
    setShowGitWorkbench(true);
    return detail;
  };

  const handleRollbackCheckpoint = async (checkpointId: string) => {
    const outcome = await ipc.rollbackCheckpoint(checkpointId);
    setMessages((prev) => prev.slice(0, outcome.trimmedMessageCount));
    setAgentDiffs({});
    await Promise.all([refreshTree(), refreshGitAndCheckpoints()]);
    // Reload currently open tabs from disk cleanly after rollback
    for (const tab of tabsRef.current) {
      try {
        const fresh = await ipc.readFile(tab.path);
        setTabs((prev) =>
          prev.map((t) => (t.path === tab.path ? { ...t, content: fresh, savedContent: fresh } : t)),
        );
      } catch {
        handleCloseTab(tab.path);
      }
    }
  };

  const handleForkSession = (sourceId: string, upToMessageCount?: number) => {
    if (agentRunning) return;
    if (isTauriRuntime() && workspacePath) {
      void ipc.forkChatSession(sourceId, upToMessageCount).then(async (forked) => {
        const all = await ipc.listChatSessions();
        setSessions(all);
        setActiveSessionId(forked.id);
        setMessages((forked.messages as ChatThreadItem[]) ?? []);
        setShowChatSessions(true);
      });
    } else {
      const src = sessions.find((s) => s.id === sourceId);
      if (!src) return;
      const sliced = upToMessageCount ? src.messages.slice(0, upToMessageCount) : src.messages;
      const forked: ChatSessionRecord = {
        id: `sess-${Date.now()}`,
        title: `${src.title} (Fork)`,
        updatedAt: new Date().toISOString(),
        messages: sliced,
      };
      setSessions((prev) => [forked, ...prev]);
      setActiveSessionId(forked.id);
      setMessages((forked.messages as ChatThreadItem[]) ?? []);
    }
  };

  const handleExecutePlan = async () => {
    if (agentRunning) return;
    const updated = isTauriRuntime() ? await ipc.setAgentMode('sandbox') : 'sandbox';
    setMode(updated);
    await handleSendAgentMessage('Implement the approved plan step by step on disk and verify tests/builds.');
  };

  const activeProviderLabel = useMemo(() => {
    const active = providers.find((p) => p.id === activeProviderId);
    return active ? `${active.displayName} (${active.modelId})` : 'None configured';
  }, [providers, activeProviderId]);

  const workspaceName = useMemo(() => {
    if (!workspacePath) return 'Project';
    return workspacePath.split(/[\\/]/).filter(Boolean).pop() ?? workspacePath;
  }, [workspacePath]);

  // Keep Explorer + Artifacts + Chat proportioned inside small windows so Editor/Terminal stay usable
  const { effExplorerWidth, effArtifactsWidth, effChatWidth } = useMemo(() => {
    const expWanted = showExplorer ? explorerWidth : 0;
    const artWanted = showArtifacts ? artifactsWidth : 0;
    const rawChat = showChatSessions ? chatWidth + 196 : chatWidth;
    const minEditorCenter = viewportWidth >= 900 ? 280 : 180;
    const maxSideBudget = Math.max(240, viewportWidth - minEditorCenter - 16);
    const totalWanted = expWanted + artWanted + rawChat;
    if (totalWanted <= maxSideBudget || totalWanted === 0) {
      return {
        effExplorerWidth: expWanted,
        effArtifactsWidth: artWanted,
        effChatWidth: rawChat,
      };
    }
    const scale = maxSideBudget / totalWanted;
    return {
      effExplorerWidth: showExplorer ? Math.max(160, Math.floor(expWanted * scale)) : 0,
      effArtifactsWidth: showArtifacts ? Math.max(220, Math.floor(artWanted * scale)) : 0,
      effChatWidth: Math.max(240, Math.floor(rawChat * scale)),
    };
  }, [viewportWidth, showExplorer, explorerWidth, showArtifacts, artifactsWidth, showChatSessions, chatWidth]);

  const paletteCommands: PaletteCommand[] = useMemo(
    () => [
      {
        id: 'file-quick-open',
        label: 'Quick Open File',
        category: 'File',
        shortcut: 'Ctrl+P',
        run: () => setPaletteMode('files'),
      },
      {
        id: 'file-save',
        label: 'Save Active File',
        category: 'File',
        shortcut: 'Ctrl+S',
        run: () => {
          if (activeFilePath) void handleSaveFile(activeFilePath);
        },
      },
      {
        id: 'file-save-all',
        label: 'Save All Unsaved Files',
        category: 'File',
        shortcut: 'Ctrl+Alt+S',
        run: () => {
          for (const t of tabsRef.current) {
            if (!t.binaryBase64 && t.content !== t.savedContent) {
              void handleSaveFile(t.path);
            }
          }
        },
      },
      {
        id: 'file-close-tab',
        label: 'Close Active Editor Tab',
        category: 'File',
        shortcut: 'Ctrl+W',
        run: () => {
          if (activeFilePath) handleCloseTab(activeFilePath);
        },
      },
      {
        id: 'edit-goto-line',
        label: 'Go to Line in Active File',
        category: 'Editor',
        shortcut: 'Ctrl+G',
        run: () => setPaletteMode('goto'),
      },
      {
        id: 'search-workspace',
        label: 'Find in Files Across Workspace',
        category: 'Search',
        shortcut: 'Ctrl+Shift+F',
        run: () => {
          setShowExplorer(true);
          setFocusSearchSeq((n) => n + 1);
        },
      },
      {
        id: 'view-explorer',
        label: 'Toggle File Explorer',
        category: 'View',
        shortcut: 'Ctrl+B',
        run: () => setShowExplorer((v) => !v),
      },
      {
        id: 'view-terminal',
        label: 'Toggle Integrated Terminal',
        category: 'View',
        shortcut: 'Ctrl+`',
        run: () => setShowTerminal((v) => !v),
      },
      {
        id: 'view-artifacts',
        label: 'Toggle Artifacts Panel',
        category: 'View',
        shortcut: 'Ctrl+Shift+A',
        run: () => setShowArtifacts((v) => !v),
      },
      {
        id: 'view-sessions',
        label: 'Toggle Chat History Sidebar',
        category: 'View',
        shortcut: 'Ctrl+Shift+H',
        run: () => setShowChatSessions((v) => !v),
      },
      {
        id: 'view-ai-browser',
        label: 'Open Live AI Browser in Editor',
        category: 'View',
        run: () => {
          setAiBrowser((prev) => ({ ...prev, isOpen: true }));
          setActiveFilePath(AI_BROWSER_TAB_PATH);
        },
      },
      {
        id: 'editor-wrap',
        label: 'Toggle Word Wrap',
        category: 'Editor',
        shortcut: 'Alt+Z',
        run: () => setWordWrap((v) => !v),
      },
      {
        id: 'editor-minimap',
        label: 'Toggle Code Minimap',
        category: 'Editor',
        shortcut: 'Ctrl+M',
        run: () => setMinimapEnabled((v) => !v),
      },
      {
        id: 'editor-zoom-in',
        label: 'Zoom In Editor Font',
        category: 'Editor',
        shortcut: 'Ctrl+=',
        run: () => setEditorFontSize((s) => Math.min(24, s + 1)),
      },
      {
        id: 'editor-zoom-out',
        label: 'Zoom Out Editor Font',
        category: 'Editor',
        shortcut: 'Ctrl+-',
        run: () => setEditorFontSize((s) => Math.max(10, s - 1)),
      },
      {
        id: 'editor-zoom-reset',
        label: 'Reset Editor Font Size',
        category: 'Editor',
        shortcut: 'Ctrl+0',
        run: () => setEditorFontSize(13),
      },
      {
        id: 'tools-manager',
        label: 'Open Skill, Vector & Vision Manager',
        category: 'Tools',
        shortcut: 'Ctrl+Shift+M',
        run: () => setShowMcpStore(true),
      },
      {
        id: 'tools-git',
        label: 'Open Git & Checkpoints Workbench',
        category: 'Git',
        shortcut: 'Ctrl+Shift+G',
        run: () => {
          setShowGitWorkbench(true);
          void refreshGitAndCheckpoints();
        },
      },
      {
        id: 'tools-settings',
        label: 'Open Settings & Reset AI Memory',
        category: 'Settings',
        shortcut: 'Ctrl+,',
        run: () => void openSettings(),
      },
      {
        id: 'tools-projects',
        label: 'Switch Workspace / Projects Hub',
        category: 'Workspace',
        run: () => setScreen('projects'),
      },
    ],
    [activeFilePath, openSettings, refreshGitAndCheckpoints],
  );

  if (screen === 'startup') {
    return (
      <StartupIntro
        onComplete={() => {
          let firstLaunchDone = false;
          try {
            firstLaunchDone = window.localStorage.getItem(FIRST_LAUNCH_KEY) === '1';
          } catch {
            firstLaunchDone = false;
          }
          setScreen(providers.length > 0 || firstLaunchDone ? 'projects' : 'providers');
        }}
      />
    );
  }

  if (screen === 'providers') {
    return (
      <ProviderSetup
        presets={presets}
        providers={providers}
        activeProviderId={activeProviderId}
        onRefresh={refreshProvidersAndProjects}
        onContinue={() => {
          try {
            window.localStorage.setItem(FIRST_LAUNCH_KEY, '1');
          } catch {
            // Storage unavailable
          }
          setScreen(workspacePath ? 'workspace' : 'projects');
        }}
        continueLabel={workspacePath ? 'Return to Workspace' : 'Continue to Projects'}
      />
    );
  }

  const settingsModalNode = showSettingsModal ? (
    <Suspense fallback={null}>
      <SettingsModal
        snapshot={utilitySnapshot}
        agentMode={mode}
        activeWorkspacePath={workspacePath}
        onRefresh={async () => {
          if (isTauriRuntime()) {
            setUtilitySnapshot(await ipc.getUtilitySnapshot());
          }
        }}
        onResetMemory={handleResetMemoryScope}
        onChangeMode={async (next) => {
          const updated = await ipc.setAgentMode(next);
          setMode(updated);
        }}
        onCloseBrowser={async () => {
          if (isTauriRuntime()) {
            await ipc.closeHarnessBrowser();
          }
        }}
        onOpenProviders={() => setScreen('providers')}
        onOpenManager={workspacePath ? () => setShowMcpStore(true) : undefined}
        onClose={() => setShowSettingsModal(false)}
      />
    </Suspense>
  ) : null;

  if (screen === 'projects' || !workspacePath) {
    return (
      <>
        <ProjectHub
          recentProjects={recentProjects}
          activeProviderLabel={activeProviderLabel}
          onOpenProject={handleOpenProject}
          onConfigureProviders={() => setScreen('providers')}
          onOpenSettings={() => void openSettings()}
        />
        {settingsModalNode}
      </>
    );
  }

  return (
    <div
      className="anim-screen-enter"
      style={{ height: '100%', width: '100%', display: 'flex', flexDirection: 'column', overflow: 'hidden' }}
    >
      {/* Top Workspace Bar */}
      <header className="zeor-topbar">
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, minWidth: 0, flex: 1 }}>
          <span
            className="zeor-display"
            style={{
              fontWeight: 600,
              fontSize: 13.5,
              display: 'inline-flex',
              alignItems: 'center',
              gap: 7,
              whiteSpace: 'nowrap',
              flexShrink: 0,
            }}
          >
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true">
              <path d="M5 6H19" stroke="#EDEDED" strokeWidth="2.4" strokeLinecap="square" />
              <path d="M18 7L6 17" stroke="#4F8FF7" strokeWidth="2.6" strokeLinecap="square" />
              <path d="M5 18H19" stroke="#EDEDED" strokeWidth="2.4" strokeLinecap="square" />
            </svg>
            Zeor IDE
          </span>
          <span
            className="mono"
            title={workspacePath}
            style={{
              fontSize: 12,
              color: 'var(--text-muted)',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
              minWidth: 0,
            }}
          >
            {workspacePath}
          </span>
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 2, flexShrink: 0 }}>
          <button
            type="button"
            className="bar-btn"
            title="Command Palette & Quick Open (Ctrl+Shift+P / Ctrl+P)"
            aria-label="Open Command Palette"
            onClick={() => setPaletteMode('commands')}
          >
            <Command size={13} strokeWidth={1.5} />
            <span className="zeor-compact-label">Palette</span>
          </button>
          <button
            type="button"
            className={`icon-btn${showExplorer ? ' is-active' : ''}`}
            title="Toggle Explorer (Ctrl+B)"
            aria-label="Toggle Explorer"
            aria-pressed={showExplorer}
            onClick={() => setShowExplorer((v) => !v)}
          >
            <PanelLeft size={14} strokeWidth={1.5} />
          </button>
          <button
            type="button"
            className={`icon-btn${showTerminal ? ' is-active' : ''}`}
            title="Toggle Terminal (Ctrl+`)"
            aria-label="Toggle Terminal"
            aria-pressed={showTerminal}
            onClick={() => setShowTerminal((v) => !v)}
          >
            <PanelBottom size={14} strokeWidth={1.5} />
          </button>
          <button
            type="button"
            className={`icon-btn${showArtifacts ? ' is-active' : ''}`}
            title="Artifacts & Live Web Research"
            aria-label="Toggle Artifacts Panel"
            aria-pressed={showArtifacts}
            onClick={() => setShowArtifacts((v) => !v)}
          >
            <FileText size={14} strokeWidth={1.5} />
            {artifacts.length > 0 && <span className="mono" style={{ fontSize: 11 }}>{artifacts.length}</span>}
          </button>
          <button
            type="button"
            className={`icon-btn${showChatSessions ? ' is-active' : ''}`}
            title="Chat Sessions & History"
            aria-label="Toggle Chat Sessions"
            aria-pressed={showChatSessions}
            onClick={() => setShowChatSessions((v) => !v)}
          >
            <PanelRight size={14} strokeWidth={1.5} />
          </button>
          <button
            type="button"
            className="bar-btn"
            title="Checkpoints, Git & Worktrees"
            onClick={() => {
              setInitialCheckpointDiff(null);
              setShowGitWorkbench(true);
              void refreshGitAndCheckpoints();
            }}
          >
            <GitBranch size={14} strokeWidth={1.5} />
            <span className="zeor-compact-label">
              {gitStatus?.isRepo && gitStatus.branch ? gitStatus.branch : 'Checkpoints'}
            </span>
            {checkpoints.length > 0 && (
              <span className="mono" style={{ fontSize: 11, color: 'var(--accent)' }}>
                {checkpoints.length}
              </span>
            )}
          </button>
          <button
            type="button"
            className="icon-btn"
            title="Usage & Telemetry"
            aria-label="Usage and Run Telemetry"
            onClick={() => {
              setShowUsageModal(true);
              if (isTauriRuntime()) {
                void ipc.getUsageDashboard().then(setUsageSnapshot);
              }
            }}
          >
            <Activity size={14} strokeWidth={1.5} />
          </button>
          <span className="bar-sep" aria-hidden="true" />
          <button
            type="button"
            className="bar-btn"
            title="Projects"
            onClick={() => setScreen('projects')}
          >
            <FolderGit2 size={14} strokeWidth={1.5} />
            <span className="zeor-compact-label">Projects</span>
          </button>
          <button
            type="button"
            className="bar-btn"
            title="AI Providers"
            onClick={() => setScreen('providers')}
          >
            <Settings2 size={14} strokeWidth={1.5} />
            <span className="zeor-compact-label">AI Providers</span>
          </button>
          <button
            type="button"
            className="icon-btn"
            title="Settings & Memory Reset"
            aria-label="Open Settings"
            onClick={() => void openSettings()}
          >
            <Settings size={14} strokeWidth={1.5} />
          </button>
        </div>
      </header>

      {/* Main Resizable 3-Pane IDE + Bottom Terminal */}
      <main style={{ flex: 1, minHeight: 0, minWidth: 0, display: 'flex', overflow: 'hidden' }}>
        {showExplorer && (
          <>
            <FileExplorer
              workspaceName={workspaceName}
              tree={tree}
              activeFilePath={activeFilePath}
              agentEditingPath={agentEditingPath}
              width={effExplorerWidth}
              focusSearchSeq={focusSearchSeq}
              onOpenFile={(rel) => void handleOpenFile(rel)}
              onRefreshTree={refreshTree}
              onEntryRenamed={(oldPath, newPath) => {
                setTabs((prev) =>
                  prev.map((t) => {
                    if (t.path === oldPath) return { ...t, path: newPath };
                    if (t.path.startsWith(`${oldPath}/`)) {
                      return { ...t, path: `${newPath}${t.path.slice(oldPath.length)}` };
                    }
                    return t;
                  }),
                );
                setActiveFilePath((cur) => {
                  if (!cur) return cur;
                  if (cur === oldPath) return newPath;
                  if (cur.startsWith(`${oldPath}/`)) return `${newPath}${cur.slice(oldPath.length)}`;
                  return cur;
                });
                if (!newPath.endsWith('/')) {
                  void handleOpenFileReload(newPath);
                }
              }}
              onEntryDeleted={(deletedPath) => {
                setTabs((prev) => {
                  const next = prev.filter(
                    (t) => t.path !== deletedPath && !t.path.startsWith(`${deletedPath}/`),
                  );
                  if (
                    activeFilePath &&
                    (activeFilePath === deletedPath || activeFilePath.startsWith(`${deletedPath}/`))
                  ) {
                    setActiveFilePath(next[0]?.path ?? null);
                  }
                  return next;
                });
              }}
            />
            <div
              role="separator"
              aria-orientation="vertical"
              className="zeor-splitter"
              onMouseDown={(e) =>
                startHorizontalDrag(e, explorerWidth, 180, 440, 1, setExplorerWidth)
              }
              style={{ width: 4, cursor: 'col-resize', background: 'transparent', flexShrink: 0 }}
            />
          </>
        )}

        <div style={{ flex: 1, minWidth: 0, display: 'flex', flexDirection: 'column' }}>
          <Suspense fallback={<div style={{ flex: 1, background: 'var(--bg-deepest)' }} />}>
            <EditorPane
              tabs={tabs}
              activePath={activeFilePath}
              agentEditingPath={agentEditingPath}
              agentDiffs={agentDiffs}
              aiBrowser={aiBrowser}
              fontSize={editorFontSize}
              wordWrap={wordWrap}
              minimapEnabled={minimapEnabled}
              gitBranch={gitStatus?.isRepo ? gitStatus.branch : null}
              jumpToLineRequest={jumpToLineRequest}
              onSelectTab={setActiveFilePath}
              onCloseTab={handleCloseTab}
              onChangeContent={(path, value) =>
                setTabs((prev) => prev.map((t) => (t.path === path ? { ...t, content: value } : t)))
              }
              onSaveFile={handleSaveFile}
              onToggleWordWrap={() => setWordWrap((v) => !v)}
              onToggleMinimap={() => setMinimapEnabled((v) => !v)}
              onOpenPalette={(m) => setPaletteMode(m)}
              onOpenAiBrowser={() => {
                setAiBrowser((prev) => ({ ...prev, isOpen: true }));
                setActiveFilePath(AI_BROWSER_TAB_PATH);
              }}
              onBrowserNavigate={handleBrowserNavigate}
              onBrowserRefresh={handleBrowserRefresh}
              onChangeBrowserSubView={(subView) =>
                setAiBrowser((prev) => ({ ...prev, activeSubView: subView }))
              }
              onToggleDiffView={(path) =>
                setAgentDiffs((prev) => {
                  const cur = prev[path];
                  if (!cur) return prev;
                  return { ...prev, [path]: { ...cur, viewDiff: !cur.viewDiff } };
                })
              }
              onDismissDiff={(path) =>
                setAgentDiffs((prev) => {
                  const next = { ...prev };
                  delete next[path];
                  return next;
                })
              }
            />
          </Suspense>

          <>
            <div
              role="separator"
              aria-orientation="horizontal"
              className="zeor-splitter"
              onMouseDown={startVerticalDrag}
              style={{
                display: showTerminal ? 'block' : 'none',
                height: 4,
                cursor: 'row-resize',
                background: 'transparent',
                flexShrink: 0,
              }}
            />
            <Suspense fallback={null}>
              <TerminalDock
                profiles={shellProfiles}
                workspacePath={workspacePath}
                height={terminalHeight}
                visible={showTerminal}
              />
            </Suspense>
          </>
        </div>

        {showArtifacts && (
          <>
            <div
              role="separator"
              aria-orientation="vertical"
              className="zeor-splitter"
              onMouseDown={(e) =>
                startHorizontalDrag(e, artifactsWidth, 280, 640, -1, setArtifactsWidth)
              }
              style={{ width: 4, cursor: 'col-resize', background: 'transparent', flexShrink: 0 }}
            />
            <Suspense fallback={null}>
              <ArtifactsPanel
                artifacts={artifacts}
                width={effArtifactsWidth}
                onRefreshArtifacts={refreshArtifacts}
                onSaveArtifact={async (input) => {
                  const saved = await ipc.saveArtifact(input);
                  await refreshArtifacts();
                  return saved;
                }}
                onDeleteArtifact={async (id) => {
                  const remaining = await ipc.deleteArtifact(id);
                  setArtifacts(remaining);
                }}
                onExportToWorkspace={async (id, targetPath) => {
                  const rel = await ipc.exportArtifactToWorkspace(id, targetPath);
                  await refreshTree();
                  return rel;
                }}
                onClose={() => setShowArtifacts(false)}
              />
            </Suspense>
          </>
        )}

        <div
          role="separator"
          aria-orientation="vertical"
          className="zeor-splitter"
          onMouseDown={(e) =>
            startHorizontalDrag(e, chatWidth, 280, 620, -1, setChatWidth)
          }
          style={{ width: 4, cursor: 'col-resize', background: 'transparent', flexShrink: 0 }}
        />

        <AgentChatPanel
          providers={providers}
          activeProviderId={activeProviderId}
          activeFilePath={activeFilePath}
          mode={mode}
          running={agentRunning}
          statusDetail={agentStatusDetail}
          messages={messages}
          queuedTurns={queuedTurns}
          pendingApproval={pendingApproval}
          width={effChatWidth}
          sessions={sessions}
          activeSessionId={activeSessionId}
          showSessions={showChatSessions}
          mcpActiveCount={
            mcpRegistry.servers.filter((s) => s.enabled).length +
            mcpRegistry.plugins.filter((p) => p.enabled).length +
            diskSkills.filter((d) => d.enabled).length
          }
          onOpenMcpStore={() => {
            setShowMcpStore(true);
            void refreshInstalledSkills();
          }}
          onToggleSessions={() => setShowChatSessions((v) => !v)}
          onForkSession={handleForkSession}
          onQueueMessage={(prompt) =>
            setQueuedTurns((prev) => [...prev, { id: `q-${Date.now()}-${prev.length}`, prompt }])
          }
          onRemoveQueuedTurn={(id) =>
            setQueuedTurns((prev) => prev.filter((q) => q.id !== id))
          }
          onSteerQueuedTurn={async (id) => {
            const target = queuedTurns.find((q) => q.id === id);
            if (!target) return;
            setQueuedTurns((prev) => [target, ...prev.filter((q) => q.id !== id)]);
            await ipc.cancelAgentTurn();
          }}
          onInspectCheckpoint={async (checkpointId) => {
            await handleInspectCheckpoint(checkpointId);
          }}
          onRollbackCheckpoint={handleRollbackCheckpoint}
          onExecutePlan={handleExecutePlan}
          onNewSession={() => {
            if (agentRunning) return;
            const newId = `sess-${Date.now()}`;
            setActiveSessionId(newId);
            setMessages([]);
            setShowChatSessions(true);
            if (isTauriRuntime() && workspacePath) {
              void ipc
                .saveChatSession({
                  id: newId,
                  title: 'New Chat',
                  updatedAt: new Date().toISOString(),
                  messages: [],
                })
                .then(setSessions)
                .catch(() => {});
            } else {
              setSessions((prev) => [
                { id: newId, title: 'New Chat', updatedAt: new Date().toISOString(), messages: [] },
                ...prev,
              ]);
            }
          }}
          onSelectSession={(id) => {
            if (agentRunning) return;
            const found = sessions.find((s) => s.id === id);
            if (!found) return;
            setActiveSessionId(found.id);
            setMessages((found.messages as ChatThreadItem[]) ?? []);
          }}
          onRenameSession={(id, title) => {
            const target = sessions.find((s) => s.id === id);
            if (!target) return;
            const updated: ChatSessionRecord = {
              ...target,
              title,
              updatedAt: new Date().toISOString(),
            };
            if (isTauriRuntime() && workspacePath) {
              void ipc.saveChatSession(updated).then(setSessions);
            } else {
              setSessions((prev) => prev.map((s) => (s.id === id ? updated : s)));
            }
          }}
          onDeleteSession={(id) => {
            if (agentRunning) return;
            const applyLocalDelete = (remaining: ChatSessionRecord[]) => {
              setSessions(remaining);
              if (id === activeSessionId) {
                if (remaining.length > 0) {
                  setActiveSessionId(remaining[0].id);
                  setMessages((remaining[0].messages as ChatThreadItem[]) ?? []);
                } else {
                  setActiveSessionId(`sess-${Date.now()}`);
                  setMessages([]);
                }
              }
            };
            if (isTauriRuntime() && workspacePath) {
              void ipc.deleteChatSession(id).then(applyLocalDelete);
            } else {
              applyLocalDelete(sessions.filter((s) => s.id !== id));
            }
          }}
          onSelectProvider={async (id) => {
            await ipc.setActiveProvider(id);
            setActiveProviderId(id);
          }}
          onChangeMode={async (next) => {
            const updated = await ipc.setAgentMode(next);
            setMode(updated);
          }}
          onSendMessage={handleSendAgentMessage}
          onAttachScreenshotFile={async (filename, dataUrl) => {
            const res = await ipc.ingestUserScreenshot(filename, dataUrl, 'Attached in chat', false);
            setVisionSnapshot(await ipc.getVisionSnapshot());
            return res.entry;
          }}
          onCaptureScreen={async () => {
            const res = await ipc.takeScreenCapture('harness_window', 'Quick harness capture from chat', false);
            setVisionSnapshot(await ipc.getVisionSnapshot());
            return res.entry;
          }}
          onClearChat={() => {
            setMessages([]);
            if (isTauriRuntime() && workspacePath) {
              const existing = sessionsRef.current.find((s) => s.id === activeSessionId);
              void ipc
                .saveChatSession({
                  id: activeSessionId,
                  title: existing?.title || 'New Chat',
                  updatedAt: new Date().toISOString(),
                  messages: [],
                })
                .then(setSessions)
                .catch(() => {});
            }
          }}
          onCancelTurn={() => ipc.cancelAgentTurn()}
          onResolveApproval={async (requestId, approved) => {
            await ipc.resolveToolApproval(requestId, approved);
            setPendingApproval(null);
          }}
        />
      </main>

      <Suspense fallback={null}>
        {showMcpStore && (
          <McpStoreModal
          registry={mcpRegistry}
          diskSkills={diskSkills}
          evolveSnapshot={evolveSnapshot}
          visionSnapshot={visionSnapshot}
          onClose={() => setShowMcpStore(false)}
          onRefreshGithub={async (query) => {
            setMcpRegistry(await ipc.refreshMcpStoreFromGithub(query));
          }}
          onRefreshDiskSkills={refreshInstalledSkills}
          onRefreshEvolve={async () => {
            setEvolveSnapshot(await ipc.getEvolveSnapshot());
          }}
          onRefreshVision={async () => {
            setVisionSnapshot(await ipc.getVisionSnapshot());
          }}
          onUpdateVisionConfig={async (cfg) => {
            setVisionSnapshot(await ipc.updateVisionConfig(cfg));
          }}
          onPrepareVisionModel={async () => {
            await ipc.prepareVisionModel();
            setVisionSnapshot(await ipc.getVisionSnapshot());
          }}
          onCaptureScreenVision={async (target, note) => {
            await ipc.takeScreenCapture(target, note, true);
            setVisionSnapshot(await ipc.getVisionSnapshot());
          }}
          onCaptureWebsiteVision={async (url, note) => {
            await ipc.captureWebsiteSs(url, note, true);
            setVisionSnapshot(await ipc.getVisionSnapshot());
          }}
          onAnalyzeScreenshot={async (ssIdOrPath, mode) => {
            await ipc.analyzeScreenshot(ssIdOrPath, undefined, mode ?? 'vqa');
            setVisionSnapshot(await ipc.getVisionSnapshot());
          }}
          onCompareLatestScreenshots={async () => {
            await ipc.compareScreenshots(undefined, undefined, 'Manual comparison');
            setVisionSnapshot(await ipc.getVisionSnapshot());
          }}
          onDeleteScreenshotEntry={async (id) => {
            setVisionSnapshot(await ipc.deleteScreenshotRagEntry(id));
          }}
          onInstallCatalogItem={async (catalogId) => {
            setMcpRegistry(await ipc.installStoreItem(catalogId));
            await refreshInstalledSkills();
          }}
          onSaveServer={async (server) => {
            setMcpRegistry(await ipc.saveMcpServer(server));
          }}
          onToggleServer={async (id, enabled) => {
            setMcpRegistry(await ipc.toggleMcpServer(id, enabled));
          }}
          onDeleteServer={async (id) => {
            setMcpRegistry(await ipc.deleteMcpServer(id));
          }}
          onConnectServer={async (id) => {
            setMcpRegistry(await ipc.connectMcpServer(id));
          }}
          onSavePlugin={async (plugin) => {
            setMcpRegistry(await ipc.saveAgentPlugin(plugin));
            await refreshInstalledSkills();
          }}
          onSaveWorkspaceSkill={async (name, description, body) => {
            await ipc.saveWorkspaceSkill(name, description, body);
            await refreshInstalledSkills();
          }}
          onTogglePlugin={async (id, enabled) => {
            setMcpRegistry(await ipc.toggleAgentPlugin(id, enabled));
            await refreshInstalledSkills();
          }}
          onDeletePlugin={async (id) => {
            setMcpRegistry(await ipc.deleteAgentPlugin(id));
            await refreshInstalledSkills();
          }}
          onToggleDiskSkill={async (path, enabled) => {
            setDiskSkills(await ipc.toggleDiskSkill(path, enabled));
            setEvolveSnapshot(await ipc.getEvolveSnapshot());
          }}
          onDeleteDiskSkill={async (path) => {
            setDiskSkills(await ipc.deleteDiskSkill(path));
            setEvolveSnapshot(await ipc.getEvolveSnapshot());
          }}
          onToggleEvolveSkill={async (idOrName, enabled) => {
            setEvolveSnapshot(await ipc.toggleEvolveSkill(idOrName, enabled));
            setDiskSkills(await ipc.listInstalledSkills());
          }}
          onDeleteEvolveSkill={async (idOrName) => {
            setEvolveSnapshot(await ipc.deleteEvolveSkill(idOrName));
            setDiskSkills(await ipc.listInstalledSkills());
          }}
          onDeleteCustomTool={async (name) => {
            setEvolveSnapshot(await ipc.deleteCustomTool(name));
          }}
          onDeleteHarnessPattern={async (id) => {
            setEvolveSnapshot(await ipc.deleteHarnessPattern(id));
          }}
        />
      )}

      {showGitWorkbench && workspacePath && (
        <GitWorkbenchModal
          workspacePath={workspacePath}
          gitStatus={gitStatus}
          checkpoints={checkpoints}
          initialDiff={initialCheckpointDiff}
          onRefresh={refreshGitAndCheckpoints}
          onInitGit={async () => {
            setGitStatus(await ipc.gitInitWorkspace());
          }}
          onCheckoutBranch={async (branch, create) => {
            setGitStatus(await ipc.gitCheckoutBranch(branch, create));
            await refreshTree();
          }}
          onCommitAndPush={async (message, push) => {
            setGitStatus(await ipc.gitCommitWorkspace(message, push));
          }}
          onCreateWorktree={async (branch) => ipc.gitCreateWorktree(branch)}
          onRemoveWorktree={async (wtPath) => {
            setGitStatus(await ipc.gitRemoveWorktree(wtPath));
          }}
          onOpenWorktree={handleOpenProject}
          onInspectCheckpoint={async (cpId) => ipc.diffCheckpoint(cpId)}
          onRollbackCheckpoint={handleRollbackCheckpoint}
          onClose={() => setShowGitWorkbench(false)}
        />
      )}

      {showUsageModal && usageSnapshot && (
        <UsageMetricsModal
          usage={usageSnapshot}
          onRefresh={async () => {
            setUsageSnapshot(await ipc.getUsageDashboard());
          }}
          onClear={async () => {
            setUsageSnapshot(await ipc.clearUsageMetrics());
          }}
          onClose={() => setShowUsageModal(false)}
        />
      )}

      {paletteMode && (
        <CommandPalette
          mode={paletteMode}
          tree={tree}
          commands={paletteCommands}
          onSwitchMode={setPaletteMode}
          onOpenFile={(rel) => void handleOpenFile(rel)}
          onGoToLine={(line) => {
            if (activeFilePath) {
              setJumpToLineRequest((prev) => ({
                path: activeFilePath,
                line,
                seq: (prev?.seq ?? 0) + 1,
              }));
            }
          }}
          onClose={() => setPaletteMode(null)}
        />
        )}
      </Suspense>

      {settingsModalNode}
    </div>
  );
}

export default App;
