import { useState } from 'react';
import {
  Activity,
  Blocks,
  Check,
  Copy,
  Database,
  FolderX,
  Globe,
  RefreshCw,
  RotateCcw,
  Settings,
  Settings2,
  Shield,
  Trash2,
  X,
} from 'lucide-react';
import type { AgentMode, SystemUtilitySnapshot } from '../lib/ipc';

interface SettingsModalProps {
  snapshot: SystemUtilitySnapshot | null;
  agentMode: AgentMode;
  activeWorkspacePath?: string | null;
  onRefresh: () => Promise<void>;
  onResetMemory: (scope: string) => Promise<void>;
  onChangeMode: (mode: AgentMode) => Promise<void>;
  onCloseBrowser: () => Promise<void>;
  onOpenProviders: () => void;
  onOpenManager?: () => void;
  onClose: () => void;
}

const MODE_OPTIONS: Array<{ id: AgentMode; label: string; desc: string }> = [
  { id: 'normal', label: 'Normal', desc: 'Asks before edits & commands' },
  { id: 'sandbox', label: 'Sandbox', desc: 'Workspace-locked & safe cmds' },
  { id: 'super', label: 'Super-mode', desc: 'Autonomous execution inside harness' },
  { id: 'plan', label: 'Plan', desc: 'Read-only planning & research' },
];

export function SettingsModal({
  snapshot,
  agentMode,
  activeWorkspacePath,
  onRefresh,
  onResetMemory,
  onChangeMode,
  onCloseBrowser,
  onOpenProviders,
  onOpenManager,
  onClose,
}: SettingsModalProps) {
  const [busyScope, setBusyScope] = useState<string | null>(null);
  const [confirmResetAll, setConfirmResetAll] = useState(false);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  const runUtility = async (key: string, fn: () => Promise<void>, okText: string) => {
    setBusyScope(key);
    setStatusMsg(null);
    try {
      await fn();
      setStatusMsg(okText);
    } catch (err) {
      const msg =
        typeof err === 'object' && err !== null && 'message' in err
          ? String((err as { message: string }).message)
          : String(err);
      setStatusMsg(msg);
    } finally {
      setBusyScope(null);
    }
  };

  const handleCopyPath = async (key: string, path: string) => {
    try {
      await navigator.clipboard.writeText(path);
      setCopiedKey(key);
      window.setTimeout(() => setCopiedKey((c) => (c === key ? null : c)), 1200);
    } catch {
      // Clipboard unavailable in restricted browser tests
    }
  };

  const memoryRows: Array<{
    scope: string;
    title: string;
    desc: string;
    count: number;
    unit: string;
  }> = [
    {
      scope: 'skills',
      title: 'Skill Memory Vector',
      desc: 'Indexed disk skills & AI-evolved workflow entries (`skills_vector.json`).',
      count: snapshot?.skillVectorCount ?? 0,
      unit: 'entries',
    },
    {
      scope: 'tools',
      title: 'Tool Memory Vector & Custom Tools',
      desc: 'Forged custom scripts, tool metrics, and reliability hints (`tools_vector.json`).',
      count: (snapshot?.customToolCount ?? 0) + (snapshot?.trackedToolCount ?? 0),
      unit: 'tools',
    },
    {
      scope: 'harness',
      title: 'Harness Evolution Vector',
      desc: 'Learned stack, verification commands, and workflow preferences (`harness_vector.json`).',
      count: snapshot?.harnessPatternCount ?? 0,
      unit: 'patterns',
    },
    {
      scope: 'screenshots',
      title: 'Screenshot Vision RAG & Browser Cache',
      desc: 'Old, New, Combined, User SS vectors plus in-harness browser profile & PNG captures.',
      count: snapshot?.screenshotRagCount ?? 0,
      unit: 'screenshots',
    },
    {
      scope: 'episodic',
      title: 'Workspace Episodic Memory & Chat History',
      desc: 'Cross-model compacted session summaries and persistent workspace chat logs.',
      count: (snapshot?.episodicMemoryFiles ?? 0) + (snapshot?.chatSessionFiles ?? 0),
      unit: 'files',
    },
  ];

  const storagePaths = snapshot
    ? [
        { key: 'config', label: 'Zeor Config Dir', path: snapshot.configDir },
        { key: 'evolve', label: 'Vector Stores Dir', path: snapshot.evolveDir },
        { key: 'vision', label: 'Vision & SS RAG Dir', path: snapshot.visionDir },
        { key: 'memory', label: 'Episodic Memory Dir', path: snapshot.memoryDir },
      ]
    : [];

  return (
    <div
      role="dialog"
      aria-label="Settings and Utilities"
      className="anim-modal-backdrop"
      style={{
        position: 'fixed',
        inset: 0,
        background: 'rgba(0, 0, 0, 0.72)',
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        padding: 16,
        zIndex: 70,
      }}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        className="zeor-card anim-modal-panel"
        style={{
          width: '100%',
          maxWidth: 780,
          maxHeight: '86vh',
          display: 'flex',
          flexDirection: 'column',
          borderRadius: 'var(--radius-xl)',
          overflow: 'hidden',
        }}
      >
        <div
          style={{
            padding: '14px 16px',
            borderBottom: '1px solid var(--hairline)',
            background: 'var(--bg-deepest)',
            display: 'flex',
            justifyContent: 'space-between',
            alignItems: 'center',
            gap: 12,
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <Settings size={16} strokeWidth={1.5} color="var(--accent)" />
            <div>
              <div className="zeor-display" style={{ fontSize: 15, fontWeight: 500 }}>
                Settings & Utilities
              </div>
              <div style={{ fontSize: 12, color: 'var(--text-muted)' }}>
                Reset AI agent memory vectors, clear caches, and manage IDE harness utilities
              </div>
            </div>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <button
              type="button"
              className="btn btn-sm"
              disabled={busyScope === 'refresh'}
              onClick={() => void runUtility('refresh', onRefresh, 'Refreshed system statistics')}
            >
              <RefreshCw size={12} className={busyScope === 'refresh' ? 'anim-spin' : undefined} />
              Refresh
            </button>
            <button
              type="button"
              className="icon-btn"
              aria-label="Close Settings and Utilities"
              onClick={onClose}
            >
              <X size={15} strokeWidth={1.5} />
            </button>
          </div>
        </div>

        <div style={{ flex: 1, overflowY: 'auto', padding: 16, display: 'flex', flexDirection: 'column', gap: 18 }}>
          {statusMsg && (
            <div
              style={{
                padding: '8px 12px',
                borderRadius: 'var(--radius-sm)',
                background: 'rgba(79, 143, 247, 0.10)',
                border: '1px solid rgba(79, 143, 247, 0.30)',
                fontSize: 12,
                color: 'var(--text-primary)',
              }}
            >
              {statusMsg}
            </div>
          )}

          {/* Section 1: Reset AI Agent Memory */}
          <section style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 13, fontWeight: 500 }}>
                <Database size={14} strokeWidth={1.5} color="var(--accent)" />
                <span>AI Agent Memory & Vector Stores</span>
              </div>
              {!confirmResetAll ? (
                <button
                  type="button"
                  className="btn btn-sm"
                  style={{ color: '#f3a1a4', borderColor: 'rgba(229, 72, 77, 0.35)' }}
                  onClick={() => setConfirmResetAll(true)}
                >
                  <Trash2 size={12} strokeWidth={1.5} />
                  Reset All AI Memory
                </button>
              ) : (
                <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                  <span style={{ fontSize: 11.5, color: '#f3a1a4' }}>Confirm full wipe?</span>
                  <button
                    type="button"
                    className="btn btn-sm"
                    disabled={busyScope === 'all'}
                    style={{ background: 'rgba(229, 72, 77, 0.18)', color: '#f3a1a4', borderColor: 'rgba(229, 72, 77, 0.45)' }}
                    onClick={() => {
                      setConfirmResetAll(false);
                      void runUtility('all', () => onResetMemory('all'), 'Reset all AI memory, vectors, screenshots, and sessions');
                    }}
                  >
                    Confirm Reset All
                  </button>
                  <button type="button" className="btn btn-sm" onClick={() => setConfirmResetAll(false)}>
                    Cancel
                  </button>
                </div>
              )}
            </div>

            <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
              {memoryRows.map((row) => (
                <div
                  key={row.scope}
                  style={{
                    padding: 12,
                    borderRadius: 'var(--radius-md)',
                    border: '1px solid var(--hairline)',
                    background: 'var(--bg-deepest)',
                    display: 'flex',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    gap: 12,
                    flexWrap: 'wrap',
                  }}
                >
                  <div style={{ minWidth: 220, flex: 1 }}>
                    <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                      <span style={{ fontSize: 12.5, fontWeight: 500 }}>{row.title}</span>
                      <span className="keycap">
                        {row.count} {row.unit}
                      </span>
                    </div>
                    <div style={{ fontSize: 11.5, color: 'var(--text-muted)', marginTop: 2 }}>{row.desc}</div>
                  </div>
                  <button
                    type="button"
                    className="btn btn-sm"
                    aria-label={`Reset ${row.title}`}
                    disabled={busyScope === row.scope}
                    onClick={() =>
                      void runUtility(
                        row.scope,
                        () => onResetMemory(row.scope),
                        `Reset ${row.title}`,
                      )
                    }
                  >
                    <RotateCcw size={12} strokeWidth={1.5} />
                    Reset
                  </button>
                </div>
              ))}
            </div>
          </section>

          {/* Section 2: IDE & Harness Utilities */}
          <section style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 13, fontWeight: 500 }}>
              <Shield size={14} strokeWidth={1.5} color="var(--accent)" />
              <span>Harness & Workspace Utilities</span>
            </div>

            <div
              style={{
                padding: 12,
                borderRadius: 'var(--radius-md)',
                border: '1px solid var(--hairline)',
                background: 'var(--bg-deepest)',
                display: 'flex',
                flexDirection: 'column',
                gap: 12,
              }}
            >
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
                <div>
                  <div style={{ fontSize: 12.5, fontWeight: 500 }}>Default Agent Permission Mode</div>
                  <div style={{ fontSize: 11.5, color: 'var(--text-muted)' }}>
                    Applies across project sessions inside the workspace harness
                  </div>
                </div>
                <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
                  {MODE_OPTIONS.map((opt) => (
                    <button
                      key={opt.id}
                      type="button"
                      className="bar-btn"
                      title={opt.desc}
                      onClick={() =>
                        void runUtility(`mode-${opt.id}`, () => onChangeMode(opt.id), `Agent mode set to ${opt.label}`)
                      }
                      style={
                        agentMode === opt.id
                          ? { background: 'var(--accent-muted)', color: 'var(--accent)' }
                          : undefined
                      }
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
              </div>

              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8, borderTop: '1px solid var(--hairline)', paddingTop: 10 }}>
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => {
                    onClose();
                    onOpenProviders();
                  }}
                >
                  <Settings2 size={12} strokeWidth={1.5} />
                  Configure AI Providers
                </button>
                {onOpenManager && (
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => {
                      onClose();
                      onOpenManager();
                    }}
                  >
                    <Blocks size={12} strokeWidth={1.5} />
                    Open Skill & Vision Manager
                  </button>
                )}
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={busyScope === 'browser'}
                  onClick={() =>
                    void runUtility('browser', onCloseBrowser, 'Closed active in-harness browser session')
                  }
                >
                  <Globe size={12} strokeWidth={1.5} />
                  Close Harness Browser
                </button>
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={busyScope === 'usage'}
                  onClick={() =>
                    void runUtility(
                      'usage',
                      () => onResetMemory('usage'),
                      'Cleared usage telemetry counters',
                    )
                  }
                >
                  <Activity size={12} strokeWidth={1.5} />
                  Reset Telemetry ({snapshot?.usageTotalTurns ?? 0} turns)
                </button>
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={busyScope === 'checkpoints'}
                  onClick={() =>
                    void runUtility(
                      'checkpoints',
                      () => onResetMemory('checkpoints'),
                      'Cleared saved workspace checkpoints',
                    )
                  }
                >
                  <Trash2 size={12} strokeWidth={1.5} />
                  Clear Checkpoints ({snapshot?.checkpointWorkspaces ?? 0})
                </button>
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={busyScope === 'recent_projects'}
                  onClick={() =>
                    void runUtility(
                      'recent_projects',
                      () => onResetMemory('recent_projects'),
                      'Cleared recent workspace history list',
                    )
                  }
                >
                  <FolderX size={12} strokeWidth={1.5} />
                  Clear Recent Projects ({snapshot?.recentProjectsCount ?? 0})
                </button>
              </div>
            </div>
          </section>

          {/* Section 3: Data Locations */}
          {storagePaths.length > 0 && (
            <section style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
              <div style={{ fontSize: 12, fontWeight: 500, color: 'var(--text-secondary)' }}>
                Active Storage Paths {activeWorkspacePath ? `(Workspace: ${activeWorkspacePath})` : ''}
              </div>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                {storagePaths.map((item) => (
                  <div
                    key={item.key}
                    style={{
                      padding: '8px 10px',
                      borderRadius: 'var(--radius-sm)',
                      border: '1px solid var(--hairline)',
                      background: 'var(--bg-deepest)',
                      display: 'flex',
                      justifyContent: 'space-between',
                      alignItems: 'center',
                      gap: 8,
                    }}
                  >
                    <div style={{ minWidth: 0 }}>
                      <div style={{ fontSize: 11.5, fontWeight: 500 }}>{item.label}</div>
                      <div className="mono" style={{ fontSize: 11, color: 'var(--text-muted)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                        {item.path}
                      </div>
                    </div>
                    <button
                      type="button"
                      className="icon-btn"
                      aria-label={`Copy ${item.label}`}
                      onClick={() => void handleCopyPath(item.key, item.path)}
                    >
                      {copiedKey === item.key ? <Check size={12} color="var(--positive)" /> : <Copy size={12} />}
                    </button>
                  </div>
                ))}
              </div>
            </section>
          )}
        </div>
      </div>
    </div>
  );
}
