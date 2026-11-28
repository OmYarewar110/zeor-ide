import { useEffect, useRef, useState } from 'react';
import {
  Blocks,
  Camera,
  Check,
  ChevronDown,
  ChevronRight,
  ChevronUp,
  Compass,
  Copy,
  Cpu,
  Eraser,
  GitBranch,
  History,
  ImagePlus,
  Loader2,
  Lock,
  MessageSquare,
  MessageSquarePlus,
  Pencil,
  Play,
  Plus,
  RotateCcw,
  Search,
  Send,
  Shield,
  ShieldAlert,
  Square,
  Terminal,
  Trash2,
  Wrench,
  X,
  Zap,
} from 'lucide-react';
import { MarkdownMessage } from './MarkdownMessage';
import type {
  AgentEvent,
  AgentMode,
  ChatSessionRecord,
  CheckpointRecord,
  ProviderSummary,
  ScreenshotRagEntry,
} from '../lib/ipc';

export interface ToolActivityCard {
  callId: string;
  toolName: string;
  status: 'running' | 'awaiting' | 'done' | 'error';
  summary: string;
  output?: string;
  diffPreview?: string | null;
}

export interface ChatThreadItem {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  tools: ToolActivityCard[];
  modeCreated?: AgentMode;
  checkpoint?: CheckpointRecord;
}

export interface QueuedTurnItem {
  id: string;
  prompt: string;
}

export interface PendingApproval {
  requestId: string;
  toolName: string;
  summary: string;
}

interface AgentChatPanelProps {
  providers: ProviderSummary[];
  activeProviderId: string | null;
  activeFilePath?: string | null;
  mode: AgentMode;
  running: boolean;
  statusDetail: string | null;
  messages: ChatThreadItem[];
  queuedTurns?: QueuedTurnItem[];
  pendingApproval: PendingApproval | null;
  width: number;
  sessions?: ChatSessionRecord[];
  activeSessionId?: string | null;
  showSessions?: boolean;
  mcpActiveCount?: number;
  onOpenMcpStore?: () => void;
  onToggleSessions?: () => void;
  onNewSession?: () => void;
  onSelectSession?: (id: string) => void;
  onRenameSession?: (id: string, title: string) => void;
  onForkSession?: (id: string, upToMessageCount?: number) => void;
  onDeleteSession?: (id: string) => void;
  onSelectProvider: (id: string) => Promise<void>;
  onChangeMode: (mode: AgentMode) => Promise<void>;
  onSendMessage: (prompt: string) => Promise<void>;
  onQueueMessage?: (prompt: string) => void;
  onRemoveQueuedTurn?: (id: string) => void;
  onSteerQueuedTurn?: (id: string) => Promise<void>;
  onInspectCheckpoint?: (checkpointId: string) => Promise<void>;
  onRollbackCheckpoint?: (checkpointId: string) => Promise<void>;
  onExecutePlan?: () => Promise<void>;
  onAttachScreenshotFile?: (filename: string, dataUrl: string) => Promise<ScreenshotRagEntry>;
  onCaptureScreen?: () => Promise<ScreenshotRagEntry>;
  onClearChat: () => void;
  onCancelTurn: () => Promise<void>;
  onResolveApproval: (requestId: string, approved: boolean) => Promise<void>;
}

const MODE_OPTIONS: Array<{
  id: AgentMode;
  label: string;
  desc: string;
  icon: typeof Shield;
}> = [
  { id: 'normal', label: 'Normal', desc: 'Asks before edits & commands', icon: Shield },
  { id: 'sandbox', label: 'Sandbox', desc: 'Workspace-locked & safe cmds', icon: Lock },
  { id: 'super', label: 'Super-mode', desc: 'Autonomous, zero prompts', icon: ShieldAlert },
  { id: 'plan', label: 'Plan', desc: 'Read-only research & architecture plan', icon: Compass },
];

export function AgentChatPanel({
  providers,
  activeProviderId,
  activeFilePath,
  mode,
  running,
  statusDetail,
  messages,
  queuedTurns = [],
  pendingApproval,
  width,
  sessions = [],
  activeSessionId = null,
  showSessions = false,
  mcpActiveCount = 0,
  onOpenMcpStore,
  onToggleSessions,
  onNewSession,
  onSelectSession,
  onRenameSession,
  onForkSession,
  onDeleteSession,
  onSelectProvider,
  onChangeMode,
  onSendMessage,
  onQueueMessage,
  onRemoveQueuedTurn,
  onSteerQueuedTurn,
  onInspectCheckpoint,
  onRollbackCheckpoint,
  onExecutePlan,
  onAttachScreenshotFile,
  onCaptureScreen,
  onClearChat,
  onCancelTurn,
  onResolveApproval,
}: AgentChatPanelProps) {
  const [input, setInput] = useState('');
  const [attachedScreenshots, setAttachedScreenshots] = useState<ScreenshotRagEntry[]>([]);
  const [ssBusy, setSsBusy] = useState(false);
  const ssFileInputRef = useRef<HTMLInputElement | null>(null);
  const [expandedTools, setExpandedTools] = useState<Record<string, boolean>>({});
  const [copiedId, setCopiedId] = useState<string | null>(null);
  const [openMenu, setOpenMenu] = useState<'mode' | 'model' | null>(null);
  const [sessionFilter, setSessionFilter] = useState('');
  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [renameValue, setRenameValue] = useState('');
  const composerRef = useRef<HTMLDivElement | null>(null);
  const endRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    endRef.current?.scrollIntoView?.({ behavior: 'auto' });
  }, [messages, pendingApproval]);

  useEffect(() => {
    if (!openMenu) return;
    const onPointerDown = (ev: MouseEvent) => {
      if (composerRef.current && !composerRef.current.contains(ev.target as Node)) {
        setOpenMenu(null);
      }
    };
    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape') setOpenMenu(null);
    };
    document.addEventListener('mousedown', onPointerDown);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('mousedown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [openMenu]);

  const activeModeOpt = MODE_OPTIONS.find((m) => m.id === mode) ?? MODE_OPTIONS[0];
  const ActiveModeIcon = activeModeOpt.icon;
  const activeProvider = providers.find((p) => p.id === activeProviderId) ?? null;

  const handleSubmit = async () => {
    const trimmed = input.trim();
    if (!trimmed && attachedScreenshots.length === 0) return;
    const ssLines = attachedScreenshots.map(
      (ss) =>
        `[Attached User Screenshot: ${ss.imagePath} (ss_id=${ss.id}, ${ss.width}x${ss.height}) — inspect it with analyze_screenshot(ss_id_or_path="${ss.id}") and fix or verify the issue]`,
    );
    const fullPrompt = [trimmed || 'Inspect the attached screenshot and help fix any issues.', ...ssLines]
      .filter(Boolean)
      .join('\n\n');
    if (running) {
      if (onQueueMessage) {
        setInput('');
        setAttachedScreenshots([]);
        onQueueMessage(fullPrompt);
      }
      return;
    }
    setInput('');
    setAttachedScreenshots([]);
    await onSendMessage(fullPrompt);
  };

  const ingestImageBlob = async (filename: string, blob: Blob) => {
    if (!onAttachScreenshotFile) return;
    setSsBusy(true);
    try {
      const dataUrl = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result || ''));
        reader.onerror = () => reject(new Error('Failed reading image file'));
        reader.readAsDataURL(blob);
      });
      if (!dataUrl) return;
      const entry = await onAttachScreenshotFile(filename, dataUrl);
      setAttachedScreenshots((prev) => [...prev, entry]);
    } finally {
      setSsBusy(false);
    }
  };

  const handleCopy = async (id: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedId(id);
      window.setTimeout(() => setCopiedId((cur) => (cur === id ? null : cur)), 1200);
    } catch {
      // Clipboard unavailable in restricted browser tests
    }
  };

  const toggleToolOutput = (callId: string) => {
    setExpandedTools((prev) => ({ ...prev, [callId]: !prev[callId] }));
  };

  const filteredSessions = sessions.filter((s) => {
    const q = sessionFilter.trim().toLowerCase();
    if (!q) return true;
    if (s.title.toLowerCase().includes(q)) return true;
    return s.messages.some(
      (m) =>
        typeof m === 'object' &&
        m !== null &&
        'content' in m &&
        typeof (m as { content?: unknown }).content === 'string' &&
        ((m as { content: string }).content.toLowerCase().includes(q)),
    );
  });

  const commitRename = (id: string) => {
    const next = renameValue.trim();
    setRenamingId(null);
    if (next && onRenameSession) {
      onRenameSession(id, next);
    }
  };

  return (
    <aside
      aria-label="AI Agent Chat"
      className="anim-panel-right"
      style={{
        width,
        minWidth: showSessions ? 380 : 240,
        maxWidth: '100%',
        height: '100%',
        background: 'var(--bg-deepest)',
        borderLeft: '1px solid var(--hairline)',
        display: 'flex',
        flexDirection: 'row',
        flexShrink: 0,
        overflow: 'hidden',
        transition: 'width var(--dur-mid) var(--ease-zeor)',
      }}
    >
      {/* Expandable Sessions Manager Rail */}
      {showSessions && (
        <div
          aria-label="Chat sessions sidebar"
          className="anim-panel-left"
          style={{
            width: Math.min(224, Math.max(176, Math.floor(width * 0.44))),
            flexShrink: 0,
            height: '100%',
            background: 'var(--bg-card)',
            borderRight: '1px solid var(--hairline)',
            display: 'flex',
            flexDirection: 'column',
            minWidth: 0,
          }}
        >
          <div
            style={{
              padding: '10px 10px 8px',
              borderBottom: '1px solid var(--hairline)',
              display: 'flex',
              flexDirection: 'column',
              gap: 8,
            }}
          >
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <span style={{ fontSize: 12, fontWeight: 500, color: 'var(--text-secondary)' }}>
                Chat Sessions
              </span>
              <span className="mono" style={{ fontSize: 10, color: 'var(--text-muted)' }}>
                {sessions.length}
              </span>
            </div>
            {onNewSession && (
              <button
                type="button"
                className="btn btn-sm btn-accent"
                onClick={onNewSession}
                style={{ width: '100%', justifyContent: 'center' }}
              >
                <Plus size={12} strokeWidth={1.8} />
                New Chat
              </button>
            )}
            <div style={{ position: 'relative' }}>
              <Search
                size={11}
                strokeWidth={1.5}
                color="var(--text-muted)"
                style={{ position: 'absolute', left: 8, top: 8 }}
              />
              <input
                type="text"
                className="input"
                value={sessionFilter}
                onChange={(e) => setSessionFilter(e.target.value)}
                placeholder="Search sessions"
                style={{ height: 28, fontSize: 11.5, paddingLeft: 24 }}
              />
            </div>
          </div>

          <div style={{ flex: 1, overflowY: 'auto', padding: 6, display: 'flex', flexDirection: 'column', gap: 4 }}>
            {filteredSessions.length === 0 ? (
              <div style={{ padding: 12, fontSize: 11.5, color: 'var(--text-muted)' }}>
                {sessions.length === 0
                  ? 'No saved sessions yet. Start typing or click New Chat.'
                  : 'No sessions match filter.'}
              </div>
            ) : (
              filteredSessions.map((sess) => {
                const isActive = sess.id === activeSessionId;
                const isEditing = renamingId === sess.id;
                return (
                  <div
                    key={sess.id}
                    className={`session-row anim-block${isActive ? ' is-active' : ''}`}
                    style={{
                      padding: '8px 9px 8px 11px',
                      borderRadius: 'var(--radius-md)',
                      display: 'flex',
                      flexDirection: 'column',
                      gap: 5,
                    }}
                  >
                    {isActive && (
                      <span
                        aria-hidden="true"
                        style={{
                          position: 'absolute',
                          left: 0,
                          top: 8,
                          bottom: 8,
                          width: 2,
                          borderRadius: '0 2px 2px 0',
                          background: 'var(--accent)',
                        }}
                      />
                    )}
                    {isEditing ? (
                      <input
                        type="text"
                        className="input"
                        autoFocus
                        value={renameValue}
                        onChange={(e) => setRenameValue(e.target.value)}
                        onBlur={() => commitRename(sess.id)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') commitRename(sess.id);
                          if (e.key === 'Escape') setRenamingId(null);
                        }}
                        style={{ height: 24, fontSize: 11.5, padding: '0 6px' }}
                      />
                    ) : (
                      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 4, minWidth: 0 }}>
                        <button
                          type="button"
                          onClick={() => onSelectSession?.(sess.id)}
                          title={sess.title}
                          style={{
                            flex: 1,
                            minWidth: 0,
                            background: 'transparent',
                            border: 'none',
                            padding: 0,
                            display: 'flex',
                            alignItems: 'center',
                            gap: 7,
                            textAlign: 'left',
                            color: isActive ? 'var(--text-primary)' : 'var(--text-secondary)',
                            fontSize: 12,
                            fontWeight: isActive ? 500 : 400,
                            lineHeight: '16px',
                          }}
                        >
                          <MessageSquare
                            size={12}
                            strokeWidth={1.6}
                            color={isActive ? 'var(--accent)' : 'var(--text-muted)'}
                            style={{ flexShrink: 0 }}
                          />
                          <span
                            style={{
                              overflow: 'hidden',
                              textOverflow: 'ellipsis',
                              whiteSpace: 'nowrap',
                              minWidth: 0,
                              flex: 1,
                            }}
                          >
                            {sess.title}
                          </span>
                        </button>
                        <div className="session-row-actions">
                          {onForkSession && (
                            <button
                              type="button"
                              className="session-action-btn"
                              title="Fork chat thread"
                              aria-label={`Fork ${sess.title}`}
                              onClick={() => onForkSession(sess.id)}
                            >
                              <GitBranch size={11} strokeWidth={1.5} />
                            </button>
                          )}
                          {onRenameSession && (
                            <button
                              type="button"
                              className="session-action-btn"
                              title="Rename session"
                              aria-label={`Rename ${sess.title}`}
                              onClick={() => {
                                setRenamingId(sess.id);
                                setRenameValue(sess.title);
                              }}
                            >
                              <Pencil size={11} strokeWidth={1.5} />
                            </button>
                          )}
                          {onDeleteSession && (
                            <button
                              type="button"
                              className="session-action-btn is-danger"
                              title="Delete session"
                              aria-label={`Delete ${sess.title}`}
                              onClick={() => onDeleteSession(sess.id)}
                            >
                              <Trash2 size={11} strokeWidth={1.5} />
                            </button>
                          )}
                        </div>
                      </div>
                    )}
                    <div
                      className="mono"
                      style={{
                        fontSize: 10.5,
                        lineHeight: '14px',
                        color: 'var(--text-muted)',
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        gap: 8,
                        paddingLeft: 19,
                      }}
                    >
                      <span>{sess.messages.length} msgs</span>
                      <span>{formatShortTime(sess.updatedAt)}</span>
                    </div>
                  </div>
                );
              })
            )}
          </div>
        </div>
      )}

      {/* Main Chat Column */}
      <div style={{ flex: 1, minWidth: 0, height: '100%', display: 'flex', flexDirection: 'column' }}>
      {/* Compact Panel Header */}
      <div
        style={{
          height: 40,
          padding: '0 10px 0 14px',
          borderBottom: '1px solid var(--hairline)',
          display: 'flex',
          justifyContent: 'space-between',
          alignItems: 'center',
          gap: 8,
          flexShrink: 0,
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
          <span className="zeor-display" style={{ fontSize: 13.5, fontWeight: 600, whiteSpace: 'nowrap' }}>
            Zeor Agent
          </span>
          {activeFilePath && (
            <span
              className="mono"
              title="Open editor file context"
              style={{
                fontSize: 11,
                color: 'var(--text-muted)',
                maxWidth: 130,
                overflow: 'hidden',
                textOverflow: 'ellipsis',
                whiteSpace: 'nowrap',
              }}
            >
              {activeFilePath}
            </span>
          )}
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 2, flexShrink: 0 }}>
          {onOpenMcpStore && (
            <button
              type="button"
              className="icon-btn"
              title="Skill & MCP Manager"
              aria-label="Open Skill and MCP Manager"
              onClick={onOpenMcpStore}
            >
              <Blocks size={14} strokeWidth={1.5} color={mcpActiveCount > 0 ? 'var(--accent)' : undefined} />
              {mcpActiveCount > 0 && (
                <span className="mono" style={{ fontSize: 10.5, color: 'var(--accent)' }}>
                  {mcpActiveCount}
                </span>
              )}
            </button>
          )}
          {onNewSession && (
            <button
              type="button"
              className="icon-btn"
              title="New chat session"
              aria-label="New chat session"
              onClick={onNewSession}
            >
              <MessageSquarePlus size={14} strokeWidth={1.5} />
            </button>
          )}
          {onToggleSessions && (
            <button
              type="button"
              className={`icon-btn${showSessions ? ' is-active' : ''}`}
              title="Manage chat sessions"
              aria-label="Manage chat sessions"
              aria-pressed={showSessions}
              onClick={onToggleSessions}
            >
              <History size={14} strokeWidth={1.5} />
            </button>
          )}
          {messages.length > 0 && !running && (
            <button
              type="button"
              className="icon-btn"
              title="Clear chat"
              aria-label="Clear chat"
              onClick={onClearChat}
            >
              <Eraser size={14} strokeWidth={1.5} />
            </button>
          )}
        </div>
      </div>

      {/* Live Coding-Time Motion Rail */}
      <div className={running ? 'coding-rail coding-rail-active' : 'coding-rail'} />

      {running && statusDetail && (
        <div
          className="anim-enter"
          style={{
            padding: '7px 12px',
            background: 'var(--bg-card)',
            borderBottom: '1px solid var(--hairline)',
            fontSize: 12,
            color: 'var(--accent)',
            display: 'flex',
            alignItems: 'center',
            gap: 8,
          }}
        >
          <Loader2 size={12} strokeWidth={2} className="anim-spin" />
          <span>{statusDetail}</span>
        </div>
      )}

      {/* Conversation & Tool Activity */}
      <div
        style={{
          flex: 1,
          overflowY: 'auto',
          display: 'flex',
          flexDirection: 'column',
        }}
      >
        {messages.length === 0 ? (
          <div
            style={{
              padding: '20px 16px',
              fontSize: 13,
              color: 'var(--text-secondary)',
              display: 'flex',
              flexDirection: 'column',
              gap: 6,
            }}
          >
            <div style={{ color: 'var(--text-primary)', fontWeight: 500 }}>
              Ready to inspect and edit your workspace
            </div>
            <div>
              Ask the agent to create files, refactor modules, search code, or run commands in PowerShell/CMD.
            </div>
          </div>
        ) : (
          messages.map((msg, msgIdx) => {
            const isStreamingMsg =
              running && msg.role === 'assistant' && msgIdx === messages.length - 1;
            const isUser = msg.role === 'user';
            return (
              <div
                key={msg.id}
                className="anim-enter"
                style={{
                  padding: isUser ? '12px 16px 12px 14px' : '14px 16px',
                  borderLeft: isUser ? '2px solid var(--accent)' : '2px solid transparent',
                  borderBottom:
                    msgIdx < messages.length - 1 ? '1px solid var(--hairline)' : 'none',
                  background: isUser ? 'rgba(255, 255, 255, 0.02)' : 'transparent',
                  display: 'flex',
                  flexDirection: 'column',
                  gap: 8,
                }}
              >
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', fontSize: 11, color: isUser ? 'var(--accent)' : 'var(--text-muted)' }}>
                <span style={{ fontWeight: isUser ? 500 : 400 }}>
                  {isUser ? 'You' : 'Zeor Agent'}
                </span>
                {msg.role === 'assistant' && msg.content && (
                  <button
                    type="button"
                    aria-label="Copy response"
                    onClick={() => void handleCopy(msg.id, msg.content)}
                    style={{
                      background: 'transparent',
                      border: 'none',
                      padding: 2,
                      display: 'inline-flex',
                      alignItems: 'center',
                      gap: 4,
                      color: copiedId === msg.id ? 'var(--positive)' : 'var(--text-muted)',
                      fontSize: 11,
                    }}
                  >
                    <Copy size={11} strokeWidth={1.5} />
                    {copiedId === msg.id && <span>copied</span>}
                  </button>
                )}
              </div>

              {msg.tools.length > 0 && (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                  {msg.tools.map((tool, idx) => {
                    const expanded = !!expandedTools[tool.callId];
                    const hasDetail = Boolean(tool.output || tool.diffPreview);
                    return (
                      <div
                        key={tool.callId}
                        className="anim-enter"
                        style={{
                          animationDelay: `${Math.min(idx, 5) * 45}ms`,
                          padding: 8,
                          borderRadius: 'var(--radius-sm)',
                          background: 'var(--bg-deepest)',
                          border: '1px solid',
                          borderColor:
                            tool.status === 'running'
                              ? 'var(--accent)'
                              : tool.status === 'error'
                                ? 'rgba(229, 72, 77, 0.35)'
                                : 'var(--hairline)',
                          display: 'flex',
                          flexDirection: 'column',
                          gap: 6,
                        }}
                      >
                        <button
                          type="button"
                          onClick={() => hasDetail && toggleToolOutput(tool.callId)}
                          style={{
                            background: 'transparent',
                            border: 'none',
                            padding: 0,
                            display: 'flex',
                            justifyContent: 'space-between',
                            alignItems: 'center',
                            fontSize: 12,
                            width: '100%',
                          }}
                        >
                          <span className="mono" style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                            {hasDetail ? (
                              expanded ? (
                                <ChevronDown size={11} strokeWidth={1.5} color="var(--text-muted)" />
                              ) : (
                                <ChevronRight size={11} strokeWidth={1.5} color="var(--text-muted)" />
                              )
                            ) : null}
                            {tool.toolName === 'run_command' ? (
                              <Terminal size={12} strokeWidth={1.5} color="var(--text-secondary)" />
                            ) : (
                              <Wrench size={12} strokeWidth={1.5} color="var(--text-secondary)" />
                            )}
                            {tool.toolName}
                          </span>
                          <span
                            className="mono"
                            style={{
                              fontSize: 11,
                              color:
                                tool.status === 'done'
                                  ? 'var(--positive)'
                                  : tool.status === 'error'
                                    ? 'var(--negative)'
                                    : 'var(--accent)',
                            }}
                          >
                            {tool.status}
                          </span>
                        </button>

                        {tool.diffPreview && (
                          <DiffBlock diff={tool.diffPreview} />
                        )}

                        {expanded && tool.output && !tool.diffPreview && (
                          <pre
                            className="mono"
                            style={{
                              margin: 0,
                              padding: 6,
                              borderRadius: 'var(--radius-sm)',
                              background: '#0b0b0c',
                              fontSize: 11,
                              lineHeight: '16px',
                              overflowX: 'auto',
                              maxHeight: 160,
                              color: 'var(--text-secondary)',
                              whiteSpace: 'pre-wrap',
                            }}
                          >
                            {tool.output}
                          </pre>
                        )}
                      </div>
                    );
                  })}
                </div>
              )}

              {msg.content ? (
                msg.role === 'assistant' ? (
                  <MarkdownMessage content={msg.content} streaming={isStreamingMsg} />
                ) : (
                  <div style={{ fontSize: 13, lineHeight: '20px', whiteSpace: 'pre-wrap' }}>
                    {msg.content}
                  </div>
                )
              ) : (
                isStreamingMsg && (
                  <div style={{ fontSize: 12, color: 'var(--text-muted)', display: 'flex', alignItems: 'center', gap: 6 }}>
                    <span>Thinking</span>
                    <span className="zeor-stream-caret" aria-hidden="true" />
                  </div>
                )
              )}

              {msg.role === 'assistant' && !isStreamingMsg && (msg.checkpoint || (msg.modeCreated === 'plan' && msg.content && msgIdx === messages.length - 1) || (onForkSession && activeSessionId && msg.content)) && (
                <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexWrap: 'wrap', paddingTop: 2 }}>
                  {msg.checkpoint && onInspectCheckpoint && (
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => void onInspectCheckpoint(msg.checkpoint!.id)}
                    >
                      <span className="mono" style={{ fontSize: 11 }}>
                        Diff ({msg.checkpoint.filesChanged.length}f +{msg.checkpoint.totalAdditions}/-{msg.checkpoint.totalDeletions})
                      </span>
                    </button>
                  )}
                  {msg.checkpoint && onRollbackCheckpoint && (
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => void onRollbackCheckpoint(msg.checkpoint!.id)}
                      style={{ color: '#f3a1a4' }}
                    >
                      <RotateCcw size={11} strokeWidth={1.6} />
                      Restore
                    </button>
                  )}
                  {msg.modeCreated === 'plan' && msg.content && msgIdx === messages.length - 1 && onExecutePlan && (
                    <button
                      type="button"
                      className="btn btn-sm btn-accent"
                      onClick={() => void onExecutePlan()}
                    >
                      <Play size={11} strokeWidth={1.6} />
                      Approve & Execute Plan
                    </button>
                  )}
                  {onForkSession && activeSessionId && msg.content && (
                    <button
                      type="button"
                      className="btn btn-sm"
                      title="Fork conversation from this turn"
                      onClick={() => onForkSession(activeSessionId, msgIdx + 1)}
                    >
                      <GitBranch size={11} strokeWidth={1.5} />
                      Fork
                    </button>
                  )}
                </div>
              )}
            </div>
          );
          })
        )}
        <div ref={endRef} />
      </div>

      {/* Normal Mode Approval Banner */}
      {pendingApproval && (
        <div
          className="anim-enter"
          style={{
            margin: '0 12px 10px',
            padding: 12,
            borderRadius: 'var(--radius-md)',
            background: 'var(--bg-card)',
            border: '1px solid var(--accent)',
            display: 'flex',
            flexDirection: 'column',
            gap: 8,
          }}
        >
          <div style={{ fontSize: 12, fontWeight: 500 }}>Permission required (Normal mode)</div>
          <div className="mono" style={{ fontSize: 12, color: 'var(--text-secondary)' }}>
            {pendingApproval.summary}
          </div>
          <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8 }}>
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => void onResolveApproval(pendingApproval.requestId, false)}
            >
              <X size={12} strokeWidth={1.5} />
              Deny
            </button>
            <button
              type="button"
              className="btn btn-sm btn-accent"
              onClick={() => void onResolveApproval(pendingApproval.requestId, true)}
            >
              <Check size={12} strokeWidth={1.75} />
              Approve
            </button>
          </div>
        </div>
      )}

      {/* Unified Composer + Mode & Model Dropdowns */}
      <div
        ref={composerRef}
        style={{
          padding: 12,
          borderTop: '1px solid var(--hairline)',
          position: 'relative',
        }}
      >
        {/* Mode Upward Dropdown Menu */}
        {openMenu === 'mode' && (
          <div
            role="menu"
            aria-label="Agent permission mode menu"
            className="anim-menu-up"
            style={{
              position: 'absolute',
              left: 12,
              right: 12,
              bottom: 'calc(100% - 4px)',
              background: 'var(--bg-card)',
              border: '1px solid var(--hairline-strong)',
              borderRadius: 'var(--radius-md)',
              padding: 4,
              boxShadow: '0 -8px 24px rgba(0, 0, 0, 0.45)',
              zIndex: 30,
              display: 'flex',
              flexDirection: 'column',
              gap: 2,
            }}
          >
            {MODE_OPTIONS.map((opt) => {
              const Icon = opt.icon;
              const active = mode === opt.id;
              const isSuper = opt.id === 'super';
              return (
                <button
                  key={opt.id}
                  type="button"
                  role="menuitemradio"
                  aria-checked={active}
                  onClick={() => {
                    setOpenMenu(null);
                    void onChangeMode(opt.id);
                  }}
                  style={{
                    width: '100%',
                    padding: '7px 10px',
                    borderRadius: 'var(--radius-sm)',
                    border: 'none',
                    background: active ? 'var(--bg-raised)' : 'transparent',
                    color: active && isSuper ? 'var(--warning)' : 'var(--text-primary)',
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: 8,
                    textAlign: 'left',
                  }}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                    <Icon
                      size={13}
                      strokeWidth={1.6}
                      color={isSuper ? 'var(--warning)' : active ? 'var(--accent)' : 'var(--text-secondary)'}
                    />
                    <div>
                      <div style={{ fontSize: 12, fontWeight: 500 }}>{opt.label}</div>
                      <div style={{ fontSize: 11, color: 'var(--text-muted)' }}>{opt.desc}</div>
                    </div>
                  </div>
                  {active && <Check size={13} strokeWidth={1.8} color="var(--accent)" />}
                </button>
              );
            })}
          </div>
        )}

        {/* Model Upward Dropdown Menu */}
        {openMenu === 'model' && (
          <div
            role="menu"
            aria-label="Active AI model menu"
            className="anim-menu-up"
            style={{
              position: 'absolute',
              left: 12,
              right: 12,
              bottom: 'calc(100% - 4px)',
              maxHeight: 240,
              overflowY: 'auto',
              background: 'var(--bg-card)',
              border: '1px solid var(--hairline-strong)',
              borderRadius: 'var(--radius-md)',
              padding: 4,
              boxShadow: '0 -8px 24px rgba(0, 0, 0, 0.45)',
              zIndex: 30,
              display: 'flex',
              flexDirection: 'column',
              gap: 2,
            }}
          >
            {providers.length === 0 ? (
              <div style={{ padding: '10px 12px', fontSize: 12, color: 'var(--text-muted)' }}>
                No AI provider configured yet
              </div>
            ) : (
              providers.map((p) => {
                const active = p.id === activeProviderId;
                return (
                  <button
                    key={p.id}
                    type="button"
                    role="menuitemradio"
                    aria-checked={active}
                    onClick={() => {
                      setOpenMenu(null);
                      void onSelectProvider(p.id);
                    }}
                    style={{
                      width: '100%',
                      padding: '7px 10px',
                      borderRadius: 'var(--radius-sm)',
                      border: 'none',
                      background: active ? 'var(--bg-raised)' : 'transparent',
                      color: 'var(--text-primary)',
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 8,
                      textAlign: 'left',
                    }}
                  >
                    <div style={{ minWidth: 0 }}>
                      <div style={{ fontSize: 12, fontWeight: 500, display: 'flex', alignItems: 'center', gap: 6 }}>
                        <span>{p.displayName}</span>
                        <span style={{ fontSize: 10, color: 'var(--text-muted)' }}>
                          {p.isLocal ? 'local' : 'cloud'}
                        </span>
                      </div>
                      <div
                        className="mono"
                        style={{
                          fontSize: 11,
                          color: active ? 'var(--accent)' : 'var(--text-secondary)',
                          overflow: 'hidden',
                          textOverflow: 'ellipsis',
                          whiteSpace: 'nowrap',
                        }}
                      >
                        {p.modelId}
                      </div>
                    </div>
                    {active && <Check size={13} strokeWidth={1.8} color="var(--accent)" />}
                  </button>
                );
              })
            )}
          </div>
        )}

        {queuedTurns.length > 0 && (
          <div
            aria-label="Queued agent turns"
            style={{
              marginBottom: 8,
              borderRadius: 'var(--radius-sm)',
              border: '1px solid var(--hairline)',
              background: 'var(--bg-card)',
              padding: '6px 8px',
              display: 'flex',
              flexDirection: 'column',
              gap: 4,
            }}
          >
            <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11, color: 'var(--text-muted)' }}>
              <span>Queued turns ({queuedTurns.length}) — auto-runs after current turn</span>
            </div>
            {queuedTurns.map((q) => (
              <div
                key={q.id}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: 6,
                  padding: '3px 6px',
                  borderRadius: 'var(--radius-sm)',
                  background: 'var(--bg-deepest)',
                  fontSize: 11.5,
                }}
              >
                <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', color: 'var(--text-secondary)', flex: 1 }}>
                  {q.prompt}
                </span>
                {onSteerQueuedTurn && (
                  <button
                    type="button"
                    className="btn btn-sm"
                    title="Interrupt current turn and run now"
                    onClick={() => void onSteerQueuedTurn(q.id)}
                    style={{ height: 22, padding: '0 6px', fontSize: 10.5 }}
                  >
                    <Zap size={10} />
                    Steer Now
                  </button>
                )}
                {onRemoveQueuedTurn && (
                  <button
                    type="button"
                    className="icon-btn"
                    aria-label="Remove queued turn"
                    onClick={() => onRemoveQueuedTurn(q.id)}
                    style={{ width: 20, height: 20 }}
                  >
                    <X size={10} />
                  </button>
                )}
              </div>
            ))}
          </div>
        )}

        <div
          style={{
            borderRadius: 'var(--radius-md)',
            border: '1px solid var(--hairline)',
            background: 'var(--bg-card)',
            display: 'flex',
            flexDirection: 'column',
          }}
        >
          {attachedScreenshots.length > 0 && (
            <div
              style={{
                padding: '6px 10px 0',
                display: 'flex',
                flexWrap: 'wrap',
                gap: 6,
              }}
            >
              {attachedScreenshots.map((ss) => (
                <span
                  key={ss.id}
                  className="keycap"
                  style={{
                    display: 'inline-flex',
                    alignItems: 'center',
                    gap: 6,
                    padding: '2px 8px',
                    fontSize: 11,
                    color: 'var(--accent)',
                  }}
                >
                  <Camera size={11} strokeWidth={1.5} />
                  <span>{ss.targetLabel} ({ss.width}x{ss.height})</span>
                  <button
                    type="button"
                    aria-label={`Remove screenshot ${ss.id}`}
                    onClick={() =>
                      setAttachedScreenshots((prev) => prev.filter((item) => item.id !== ss.id))
                    }
                    style={{ border: 'none', background: 'transparent', color: 'inherit', padding: 0, cursor: 'pointer', display: 'inline-flex' }}
                  >
                    <X size={10} />
                  </button>
                </span>
              ))}
            </div>
          )}
          <textarea
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onPaste={(e) => {
              const items = e.clipboardData?.items;
              if (!items || !onAttachScreenshotFile) return;
              for (const item of Array.from(items)) {
                if (item.type.startsWith('image/')) {
                  const file = item.getAsFile();
                  if (file) {
                    e.preventDefault();
                    void ingestImageBlob(file.name || 'pasted_ss.png', file);
                    break;
                  }
                }
              }
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && !e.shiftKey) {
                e.preventDefault();
                void handleSubmit();
              }
              if (e.key === 'Escape' && running) {
                e.preventDefault();
                void onCancelTurn();
              }
            }}
            placeholder="Ask Zeor Agent to code, inspect, or run commands"
            rows={3}
            style={{
              width: '100%',
              resize: 'none',
              padding: '10px 12px',
              border: 'none',
              background: 'transparent',
              color: 'var(--text-primary)',
              fontSize: 13,
              lineHeight: '19px',
              outline: 'none',
            }}
          />
          <div
            style={{
              padding: '6px 8px',
              borderTop: '1px solid var(--hairline)',
              display: 'flex',
              justifyContent: 'space-between',
              alignItems: 'center',
              gap: 6,
            }}
          >
            {/* Compact Mode + Model Dropdown Triggers */}
            <div style={{ display: 'flex', alignItems: 'center', gap: 4, minWidth: 0, flex: 1 }}>
              <button
                type="button"
                aria-label="Permission mode"
                aria-expanded={openMenu === 'mode'}
                title={activeModeOpt.desc}
                onClick={() => setOpenMenu((cur) => (cur === 'mode' ? null : 'mode'))}
                style={{
                  height: 26,
                  padding: '0 8px',
                  borderRadius: 'var(--radius-sm)',
                  border: '1px solid',
                  borderColor: openMenu === 'mode' ? 'var(--accent)' : 'var(--hairline)',
                  background: mode === 'super' ? 'var(--warning-muted)' : 'var(--bg-raised)',
                  color: mode === 'super' ? 'var(--warning)' : 'var(--text-primary)',
                  display: 'inline-flex',
                  alignItems: 'center',
                  gap: 5,
                  fontSize: 11.5,
                  fontWeight: 500,
                  flexShrink: 0,
                }}
              >
                <ActiveModeIcon size={11} strokeWidth={1.7} />
                <span>{activeModeOpt.label}</span>
                {openMenu === 'mode' ? (
                  <ChevronDown size={11} strokeWidth={1.6} />
                ) : (
                  <ChevronUp size={11} strokeWidth={1.6} />
                )}
              </button>

              <button
                type="button"
                aria-label="Active AI model"
                aria-expanded={openMenu === 'model'}
                title={
                  activeProvider
                    ? `${activeProvider.displayName} — ${activeProvider.modelId}`
                    : 'No AI model connected'
                }
                onClick={() => setOpenMenu((cur) => (cur === 'model' ? null : 'model'))}
                style={{
                  height: 26,
                  padding: '0 8px',
                  borderRadius: 'var(--radius-sm)',
                  border: '1px solid',
                  borderColor: openMenu === 'model' ? 'var(--accent)' : 'var(--hairline)',
                  background: 'var(--bg-raised)',
                  color: 'var(--text-secondary)',
                  display: 'inline-flex',
                  alignItems: 'center',
                  gap: 5,
                  fontSize: 11.5,
                  minWidth: 0,
                  maxWidth: 165,
                }}
              >
                <Cpu size={11} strokeWidth={1.6} style={{ flexShrink: 0 }} />
                <span
                  className="mono"
                  style={{
                    overflow: 'hidden',
                    textOverflow: 'ellipsis',
                    whiteSpace: 'nowrap',
                  }}
                >
                  {activeProvider ? activeProvider.modelId : 'No model'}
                </span>
                {openMenu === 'model' ? (
                  <ChevronDown size={11} strokeWidth={1.6} style={{ flexShrink: 0 }} />
                ) : (
                  <ChevronUp size={11} strokeWidth={1.6} style={{ flexShrink: 0 }} />
                )}
              </button>

              {onAttachScreenshotFile && (
                <>
                  <input
                    ref={ssFileInputRef}
                    type="file"
                    accept="image/*"
                    style={{ display: 'none' }}
                    onChange={(e) => {
                      const file = e.target.files?.[0];
                      if (file) {
                        void ingestImageBlob(file.name, file);
                      }
                      e.target.value = '';
                    }}
                  />
                  <button
                    type="button"
                    className="icon-btn"
                    title="Attach screenshot or UI image to fix"
                    aria-label="Attach screenshot"
                    disabled={ssBusy}
                    onClick={() => ssFileInputRef.current?.click()}
                    style={{ width: 26, height: 26, flexShrink: 0 }}
                  >
                    <ImagePlus size={13} strokeWidth={1.5} />
                  </button>
                </>
              )}

              {onCaptureScreen && (
                <button
                  type="button"
                  className="icon-btn"
                  title="Take primary screen screenshot and attach to chat"
                  aria-label="Take screen screenshot"
                  disabled={ssBusy}
                  onClick={() => {
                    setSsBusy(true);
                    void onCaptureScreen()
                      .then((entry) => setAttachedScreenshots((prev) => [...prev, entry]))
                      .finally(() => setSsBusy(false));
                  }}
                  style={{ width: 26, height: 26, flexShrink: 0 }}
                >
                  <Camera size={13} strokeWidth={1.5} />
                </button>
              )}
            </div>

            {running ? (
              <div style={{ display: 'flex', alignItems: 'center', gap: 4, flexShrink: 0 }}>
                {onQueueMessage && (input.trim() || attachedScreenshots.length > 0) && (
                  <button
                    type="button"
                    className="btn btn-sm btn-accent"
                    onClick={() => void handleSubmit()}
                  >
                    <Plus size={12} strokeWidth={1.6} />
                    Queue
                  </button>
                )}
                <button type="button" className="btn btn-sm" onClick={() => void onCancelTurn()}>
                  <Square size={12} strokeWidth={1.5} />
                  Stop
                </button>
              </div>
            ) : (
              <button
                type="button"
                className="btn btn-sm btn-accent"
                onClick={() => void handleSubmit()}
                disabled={(!input.trim() && attachedScreenshots.length === 0) || providers.length === 0}
                style={{ flexShrink: 0 }}
              >
                <Send size={12} strokeWidth={1.5} />
                Run
              </button>
            )}
          </div>
        </div>
      </div>
      </div>
    </aside>
  );
}

function formatShortTime(iso: string): string {
  if (!iso) return '';
  const dt = new Date(iso);
  if (Number.isNaN(dt.getTime())) return '';
  return dt.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
}

function DiffBlock({ diff }: { diff: string }) {
  const lines = diff.split('\n');
  let added = 0;
  let removed = 0;
  for (const line of lines) {
    if (line.startsWith('+') && !line.startsWith('+++')) added++;
    else if (line.startsWith('-') && !line.startsWith('---')) removed++;
  }

  return (
    <div
      style={{
        borderRadius: 'var(--radius-sm)',
        border: '1px solid var(--hairline)',
        background: '#0b0b0c',
        overflow: 'hidden',
      }}
    >
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          padding: '4px 8px',
          background: 'var(--bg-card)',
          borderBottom: '1px solid var(--hairline)',
          fontSize: 10.5,
        }}
      >
        <span style={{ color: 'var(--text-muted)' }}>Code diff</span>
        <span className="mono" style={{ display: 'inline-flex', gap: 8 }}>
          <span style={{ color: 'var(--positive)' }}>+{added}</span>
          <span style={{ color: 'var(--negative)' }}>-{removed}</span>
        </span>
      </div>
      <pre
        className="mono"
        style={{
          margin: 0,
          padding: '4px 0',
          fontSize: 11,
          lineHeight: '16px',
          overflowX: 'auto',
          maxHeight: 210,
          whiteSpace: 'pre',
        }}
      >
        {lines.map((line, i) => {
          const isAdd = line.startsWith('+') && !line.startsWith('+++');
          const isDel = line.startsWith('-') && !line.startsWith('---');
          const isHunk = line.startsWith('@@');
          const color = isAdd
            ? '#9be5be'
            : isDel
              ? '#f7a6a9'
              : isHunk
                ? 'var(--accent)'
                : 'var(--text-secondary)';
          const background = isAdd
            ? 'rgba(76, 195, 138, 0.14)'
            : isDel
              ? 'rgba(229, 72, 77, 0.15)'
              : isHunk
                ? 'rgba(79, 143, 247, 0.08)'
                : 'transparent';
          const borderLeft = isAdd
            ? '2px solid var(--positive)'
            : isDel
              ? '2px solid var(--negative)'
              : '2px solid transparent';
          return (
            <div key={i} style={{ color, background, borderLeft, padding: '0 8px' }}>
              {line || ' '}
            </div>
          );
        })}
      </pre>
    </div>
  );
}

export function applyAgentEventToThread(
  thread: ChatThreadItem[],
  assistantId: string,
  ev: AgentEvent,
): ChatThreadItem[] {
  return thread.map((msg) => {
    if (msg.id !== assistantId) return msg;
    switch (ev.type) {
      case 'text_delta':
        return { ...msg, content: msg.content + ev.delta };
      case 'tool_start':
        return {
          ...msg,
          tools: [
            ...msg.tools,
            {
              callId: ev.call_id,
              toolName: ev.tool_name,
              status: 'running',
              summary: JSON.stringify(ev.arguments),
            },
          ],
        };
      case 'approval_required':
        return {
          ...msg,
          tools: msg.tools.map((t) =>
            t.toolName === ev.tool_name && t.status === 'running'
              ? { ...t, status: 'awaiting', summary: ev.summary }
              : t,
          ),
        };
      case 'tool_finished':
        return {
          ...msg,
          tools: msg.tools.map((t) =>
            t.callId === ev.call_id
              ? {
                  ...t,
                  status: ev.success ? 'done' : 'error',
                  output: ev.output,
                  diffPreview: ev.diff_preview,
                }
              : t,
          ),
        };
      case 'checkpoint_created':
        return { ...msg, checkpoint: ev.checkpoint };
      case 'turn_completed':
        return { ...msg, content: ev.final_text || msg.content };
      default:
        return msg;
    }
  });
}
