import { useEffect, useMemo, useRef, useState } from 'react';
import Editor, { DiffEditor, type OnMount } from '@monaco-editor/react';
import {
  Check,
  ChevronRight,
  Code2,
  Columns2,
  Eye,
  FileText,
  Film,
  GitBranch,
  GitCompareArrows,
  Globe,
  Image as ImageIcon,
  Keyboard,
  Music,
  Save,
  Search,
  Sparkles,
  WrapText,
  X,
} from 'lucide-react';
import { MarkdownMessage } from './MarkdownMessage';
import { sanitizeSvg } from './MarkdownMessage';
import { AiBrowserView } from './AiBrowserView';
import {
  AI_BROWSER_TAB_PATH,
  classifyFileKind,
  isBinaryPreviewExtension,
  type AgentFileDiff,
  type AiBrowserState,
  type FilePreviewKind,
  type OpenTab,
} from '../lib/fileKinds';

export { classifyFileKind, isBinaryPreviewExtension };
export type { AgentFileDiff, FilePreviewKind, OpenTab };

interface EditorPaneProps {
  tabs: OpenTab[];
  activePath: string | null;
  agentEditingPath: string | null;
  agentDiffs?: Record<string, AgentFileDiff>;
  aiBrowser?: AiBrowserState | null;
  fontSize?: number;
  wordWrap?: boolean;
  minimapEnabled?: boolean;
  gitBranch?: string | null;
  jumpToLineRequest?: { path: string; line: number; seq: number } | null;
  onSelectTab: (path: string) => void;
  onCloseTab: (path: string) => void;
  onChangeContent: (path: string, value: string) => void;
  onSaveFile: (path: string) => Promise<void>;
  onToggleDiffView?: (path: string) => void;
  onDismissDiff?: (path: string) => void;
  onToggleWordWrap?: () => void;
  onToggleMinimap?: () => void;
  onOpenPalette?: (mode: 'commands' | 'files' | 'goto' | 'shortcuts') => void;
  onOpenAiBrowser?: () => void;
  onBrowserNavigate?: (url: string) => Promise<void>;
  onBrowserRefresh?: () => Promise<void>;
  onChangeBrowserSubView?: (subView: AiBrowserState['activeSubView']) => void;
}

type ViewLayoutMode = 'code' | 'preview' | 'split';

function inferLanguage(path: string): string {
  const ext = path.split('.').pop()?.toLowerCase() ?? '';
  const map: Record<string, string> = {
    rs: 'rust',
    ts: 'typescript',
    tsx: 'typescript',
    js: 'javascript',
    jsx: 'javascript',
    json: 'json',
    css: 'css',
    html: 'html',
    htm: 'html',
    svg: 'xml',
    md: 'markdown',
    markdown: 'markdown',
    mdx: 'markdown',
    py: 'python',
    toml: 'ini',
    yaml: 'yaml',
    yml: 'yaml',
    sh: 'shell',
    ps1: 'powershell',
  };
  return map[ext] ?? 'plaintext';
}

function formatBytes(bytes?: number): string {
  if (!bytes || bytes <= 0) return '';
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

function base64ToBlobUrl(base64: string, mimeType: string): string {
  const binaryStr = window.atob(base64);
  const len = binaryStr.length;
  const bytes = new Uint8Array(len);
  for (let i = 0; i < len; i++) {
    bytes[i] = binaryStr.charCodeAt(i);
  }
  const blob = new Blob([bytes], { type: mimeType || 'application/octet-stream' });
  return URL.createObjectURL(blob);
}

export function EditorPane({
  tabs,
  activePath,
  agentEditingPath,
  agentDiffs = {},
  aiBrowser = null,
  fontSize = 13,
  wordWrap = false,
  minimapEnabled = false,
  gitBranch = null,
  jumpToLineRequest = null,
  onSelectTab,
  onCloseTab,
  onChangeContent,
  onSaveFile,
  onToggleDiffView,
  onDismissDiff,
  onToggleWordWrap,
  onToggleMinimap,
  onOpenPalette,
  onOpenAiBrowser,
  onBrowserNavigate,
  onBrowserRefresh,
  onChangeBrowserSubView,
}: EditorPaneProps) {
  const isBrowserTabActive = activePath === AI_BROWSER_TAB_PATH && Boolean(aiBrowser);
  const activeTab = isBrowserTabActive ? null : tabs.find((t) => t.path === activePath) ?? null;
  const activeDiff = activeTab ? agentDiffs[activeTab.path] : undefined;
  const activeKind: FilePreviewKind = activeTab ? classifyFileKind(activeTab.path) : 'text';
  const supportsToggle =
    activeKind === 'html' || activeKind === 'markdown' || activeKind === 'svg';

  const [viewModes, setViewModes] = useState<Record<string, ViewLayoutMode>>({});
  const [imageZoomFit, setImageZoomFit] = useState(true);
  const [localWrap, setLocalWrap] = useState(false);
  const [localMinimap, setLocalMinimap] = useState(false);
  const [cursorPos, setCursorPos] = useState<{ line: number; col: number }>({ line: 1, col: 1 });
  const [monacoReady, setMonacoReady] = useState<boolean>(
    () => typeof import.meta !== 'undefined' && import.meta.env?.MODE === 'test',
  );
  const monacoEditorRef = useRef<Parameters<OnMount>[0] | null>(null);

  useEffect(() => {
    if (monacoReady) return;
    let active = true;
    void import('../lib/monacoSetup').then((m) => {
      m.initMonacoLocalWorkers();
      if (active) setMonacoReady(true);
    });
    return () => {
      active = false;
    };
  }, [monacoReady]);

  const effectiveWrap = onToggleWordWrap ? wordWrap : localWrap;
  const effectiveMinimap = onToggleMinimap ? minimapEnabled : localMinimap;

  const currentLayout: ViewLayoutMode = activeTab
    ? viewModes[activeTab.path] ?? 'code'
    : 'code';

  const setLayoutForActive = (mode: ViewLayoutMode) => {
    if (!activeTab) return;
    setViewModes((prev) => ({ ...prev, [activeTab.path]: mode }));
  };

  const binaryBlobUrl = useMemo(() => {
    if (!activeTab?.binaryBase64) return null;
    try {
      return base64ToBlobUrl(
        activeTab.binaryBase64,
        activeTab.mimeType ?? 'application/octet-stream',
      );
    } catch {
      return null;
    }
  }, [activeTab?.binaryBase64, activeTab?.mimeType]);

  useEffect(() => {
    return () => {
      if (binaryBlobUrl) URL.revokeObjectURL(binaryBlobUrl);
    };
  }, [binaryBlobUrl]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's' && activeTab && !activeTab.binaryBase64) {
        e.preventDefault();
        void onSaveFile(activeTab.path);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [activeTab, onSaveFile]);

  const handleMount: OnMount = (editor, monaco) => {
    monacoEditorRef.current = editor;
    monaco.editor.defineTheme('zeor-graphite', {
      base: 'vs-dark',
      inherit: true,
      rules: [],
      colors: {
        'editor.background': '#141415',
        'editor.lineHighlightBackground': '#19191b',
        'editorLineNumber.foreground': '#5a5a60',
        'editorLineNumber.activeForeground': '#a1a1a6',
        'editorCursor.foreground': '#4f8ff7',
        'editor.selectionBackground': '#263856',
      },
    });
    monaco.editor.setTheme('zeor-graphite');
    editor.onDidChangeCursorPosition((ev) => {
      setCursorPos({ line: ev.position.lineNumber, col: ev.position.column });
    });
  };

  useEffect(() => {
    setCursorPos({ line: 1, col: 1 });
  }, [activePath]);

  useEffect(() => {
    if (!jumpToLineRequest || jumpToLineRequest.path !== activePath) return;
    const ed = monacoEditorRef.current;
    if (!ed) return;
    ed.revealLineInCenter(jumpToLineRequest.line);
    ed.setPosition({ lineNumber: jumpToLineRequest.line, column: 1 });
    ed.focus();
  }, [jumpToLineRequest, activePath]);

  const renderPreviewSurface = (tab: OpenTab, kind: FilePreviewKind) => {
    if (kind === 'html') {
      return (
        <iframe
          title={`Web preview: ${tab.path}`}
          sandbox="allow-scripts allow-forms allow-modals allow-same-origin"
          srcDoc={tab.content}
          style={{
            width: '100%',
            height: '100%',
            border: 'none',
            background: '#ffffff',
          }}
        />
      );
    }

    if (kind === 'markdown') {
      return (
        <div
          aria-label={`Markdown preview: ${tab.path}`}
          style={{
            width: '100%',
            height: '100%',
            overflowY: 'auto',
            padding: '20px 28px',
            background: 'var(--bg-page)',
          }}
        >
          <div style={{ maxWidth: 820, margin: '0 auto' }}>
            <MarkdownMessage content={tab.content} />
          </div>
        </div>
      );
    }

    if (kind === 'svg') {
      return (
        <div
          style={{
            width: '100%',
            height: '100%',
            overflow: 'auto',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            padding: 24,
            background: '#18181b',
          }}
          dangerouslySetInnerHTML={{ __html: sanitizeSvg(tab.content) }}
        />
      );
    }

    if (kind === 'image' && binaryBlobUrl) {
      return (
        <div
          style={{
            width: '100%',
            height: '100%',
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            justifyContent: 'center',
            gap: 12,
            padding: 20,
            overflow: 'auto',
            background:
              'radial-gradient(circle at center, rgba(255,255,255,0.03), transparent 70%)',
          }}
        >
          <img
            src={binaryBlobUrl}
            alt={tab.path}
            style={{
              maxWidth: imageZoomFit ? '100%' : 'none',
              maxHeight: imageZoomFit ? 'calc(100% - 36px)' : 'none',
              objectFit: 'contain',
              borderRadius: 'var(--radius-sm)',
              border: '1px solid var(--hairline)',
            }}
          />
          <div className="mono" style={{ fontSize: 11, color: 'var(--text-muted)', display: 'flex', alignItems: 'center', gap: 10 }}>
            <span>{tab.mimeType}</span>
            {tab.sizeBytes && <span>{formatBytes(tab.sizeBytes)}</span>}
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => setImageZoomFit((v) => !v)}
            >
              {imageZoomFit ? 'Actual Size' : 'Fit View'}
            </button>
          </div>
        </div>
      );
    }

    if (kind === 'pdf' && binaryBlobUrl) {
      return (
        <div style={{ width: '100%', height: '100%', display: 'flex', flexDirection: 'column' }}>
          <iframe
            title={`PDF preview: ${tab.path}`}
            src={binaryBlobUrl}
            style={{ width: '100%', flex: 1, border: 'none', background: '#1e1e20' }}
          />
        </div>
      );
    }

    if (kind === 'video' && binaryBlobUrl) {
      return (
        <div
          style={{
            width: '100%',
            height: '100%',
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            justifyContent: 'center',
            gap: 10,
            padding: 20,
            background: '#0d0d0f',
          }}
        >
          <video
            controls
            src={binaryBlobUrl}
            style={{
              maxWidth: '100%',
              maxHeight: 'calc(100% - 32px)',
              borderRadius: 'var(--radius-md)',
              border: '1px solid var(--hairline)',
              background: '#000',
            }}
          />
          <span className="mono" style={{ fontSize: 11, color: 'var(--text-muted)' }}>
            {tab.path} {tab.sizeBytes ? `· ${formatBytes(tab.sizeBytes)}` : ''}
          </span>
        </div>
      );
    }

    if (kind === 'audio' && binaryBlobUrl) {
      return (
        <div
          style={{
            width: '100%',
            height: '100%',
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            justifyContent: 'center',
            gap: 14,
            padding: 24,
          }}
        >
          <Music size={32} strokeWidth={1.3} color="var(--accent)" />
          <div style={{ fontSize: 13.5, fontWeight: 500 }}>{tab.path}</div>
          <audio controls src={binaryBlobUrl} style={{ width: 'min(420px, 90%)' }} />
          {tab.sizeBytes && (
            <span className="mono" style={{ fontSize: 11, color: 'var(--text-muted)' }}>
              {tab.mimeType} · {formatBytes(tab.sizeBytes)}
            </span>
          )}
        </div>
      );
    }

    return null;
  };

  const renderTabIcon = (kind: FilePreviewKind) => {
    if (kind === 'image' || kind === 'svg') return <ImageIcon size={11} strokeWidth={1.6} color="var(--text-muted)" />;
    if (kind === 'video') return <Film size={11} strokeWidth={1.6} color="var(--text-muted)" />;
    if (kind === 'pdf') return <FileText size={11} strokeWidth={1.6} color="var(--text-muted)" />;
    if (kind === 'html') return <Globe size={11} strokeWidth={1.6} color="var(--text-muted)" />;
    return null;
  };

  return (
    <section
      aria-label="Code Editor"
      style={{
        flex: 1,
        minHeight: 0,
        display: 'flex',
        flexDirection: 'column',
        background: 'var(--bg-page)',
      }}
    >
      {/* Tab Strip & Preview Switcher */}
      <div
        style={{
          height: 36,
          background: 'var(--bg-deepest)',
          borderBottom: '1px solid var(--hairline)',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          paddingRight: 8,
          gap: 8,
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', overflowX: 'auto', height: '100%', minWidth: 0, flex: 1 }}>
          {tabs.map((tab) => {
            const active = tab.path === activePath;
            const dirty = !tab.binaryBase64 && tab.content !== tab.savedContent;
            const fileName = tab.path.split('/').pop() ?? tab.path;
            const isAgentEditing = agentEditingPath === tab.path;
            const tabKind = classifyFileKind(tab.path);
            return (
              <div
                key={tab.path}
                onAuxClick={(e) => {
                  if (e.button === 1) {
                    e.preventDefault();
                    onCloseTab(tab.path);
                  }
                }}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: 8,
                  height: '100%',
                  padding: '0 12px',
                  borderRight: '1px solid var(--hairline)',
                  background: active ? 'var(--bg-page)' : 'transparent',
                  borderTop: active ? '2px solid var(--accent)' : '2px solid transparent',
                  flexShrink: 0,
                }}
              >
                <button
                  type="button"
                  onClick={() => onSelectTab(tab.path)}
                  style={{
                    background: 'transparent',
                    border: 'none',
                    padding: 0,
                    fontSize: 12,
                    color: active ? 'var(--text-primary)' : 'var(--text-secondary)',
                    display: 'flex',
                    alignItems: 'center',
                    gap: 6,
                  }}
                >
                  {renderTabIcon(tabKind)}
                  <span>{fileName}</span>
                  {dirty && (
                    <span
                      title="Unsaved changes"
                      style={{
                        width: 6,
                        height: 6,
                        borderRadius: '50%',
                        background: 'var(--accent)',
                      }}
                    />
                  )}
                  {isAgentEditing && (
                    <span className="mono" style={{ fontSize: 10, color: 'var(--accent)' }}>
                      AI
                    </span>
                  )}
                </button>
                <button
                  type="button"
                  aria-label={`Close ${fileName}`}
                  onClick={() => onCloseTab(tab.path)}
                  style={{
                    background: 'transparent',
                    border: 'none',
                    padding: 2,
                    display: 'inline-flex',
                    color: 'var(--text-muted)',
                  }}
                >
                  <X size={12} strokeWidth={1.5} />
                </button>
              </div>
            );
          })}
          {aiBrowser?.isOpen && (
            <div
              key={AI_BROWSER_TAB_PATH}
              onAuxClick={(e) => {
                if (e.button === 1) {
                  e.preventDefault();
                  onCloseTab(AI_BROWSER_TAB_PATH);
                }
              }}
              style={{
                display: 'flex',
                alignItems: 'center',
                gap: 8,
                height: '100%',
                padding: '0 12px',
                borderRight: '1px solid var(--hairline)',
                background: isBrowserTabActive ? 'var(--bg-page)' : 'transparent',
                borderTop: isBrowserTabActive ? '2px solid var(--accent)' : '2px solid transparent',
                flexShrink: 0,
              }}
            >
              <button
                type="button"
                onClick={() => onSelectTab(AI_BROWSER_TAB_PATH)}
                style={{
                  background: 'transparent',
                  border: 'none',
                  padding: 0,
                  fontSize: 12,
                  color: isBrowserTabActive ? 'var(--text-primary)' : 'var(--text-secondary)',
                  display: 'flex',
                  alignItems: 'center',
                  gap: 6,
                }}
              >
                <Globe size={12} strokeWidth={1.6} color="var(--accent)" />
                <span>AI Browser</span>
                {aiBrowser.isBrowsing && (
                  <span
                    title="AI currently browsing"
                    style={{
                      width: 6,
                      height: 6,
                      borderRadius: '50%',
                      background: 'var(--accent)',
                    }}
                  />
                )}
              </button>
              <button
                type="button"
                aria-label="Close AI Browser"
                onClick={() => onCloseTab(AI_BROWSER_TAB_PATH)}
                style={{
                  background: 'transparent',
                  border: 'none',
                  padding: 2,
                  display: 'inline-flex',
                  color: 'var(--text-muted)',
                }}
              >
                <X size={12} strokeWidth={1.5} />
              </button>
            </div>
          )}
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 4, flexShrink: 0 }}>
          {onOpenAiBrowser && (
            <button
              type="button"
              className={`bar-btn${isBrowserTabActive ? ' is-active' : ''}`}
              title="Open Live AI Browser View in Editor"
              aria-label="Open Live AI Browser View"
              onClick={onOpenAiBrowser}
              style={
                isBrowserTabActive
                  ? { background: 'var(--accent-muted)', color: 'var(--accent)' }
                  : undefined
              }
            >
              <Globe size={12} strokeWidth={1.6} />
              <span>AI Browser</span>
            </button>
          )}
          {activeTab && supportsToggle && (
            <div style={{ display: 'flex', alignItems: 'center', gap: 2 }}>
              <button
                type="button"
                className={`bar-btn${currentLayout === 'code' ? ' is-active' : ''}`}
                onClick={() => setLayoutForActive('code')}
                style={currentLayout === 'code' ? { background: 'var(--accent-muted)', color: 'var(--accent)' } : undefined}
              >
                <Code2 size={12} strokeWidth={1.6} />
                Code
              </button>
              <button
                type="button"
                className={`bar-btn${currentLayout === 'split' ? ' is-active' : ''}`}
                onClick={() => setLayoutForActive('split')}
                style={currentLayout === 'split' ? { background: 'var(--accent-muted)', color: 'var(--accent)' } : undefined}
              >
                <Columns2 size={12} strokeWidth={1.6} />
                Split
              </button>
              <button
                type="button"
                className={`bar-btn${currentLayout === 'preview' ? ' is-active' : ''}`}
                onClick={() => setLayoutForActive('preview')}
                style={currentLayout === 'preview' ? { background: 'var(--accent-muted)', color: 'var(--accent)' } : undefined}
              >
                {activeKind === 'html' ? <Globe size={12} strokeWidth={1.6} /> : <Eye size={12} strokeWidth={1.6} />}
                {activeKind === 'html' ? 'Web Preview' : 'Preview'}
              </button>
            </div>
          )}

          {activeTab && !activeTab.binaryBase64 && (
            <>
              <button
                type="button"
                className="icon-btn"
                title="Find in File (Ctrl+F)"
                aria-label="Find in file"
                onClick={() => monacoEditorRef.current?.getAction('actions.find')?.run()}
              >
                <Search size={12} strokeWidth={1.5} />
              </button>
              <button
                type="button"
                className="icon-btn"
                title="Format Document (Shift+Alt+F)"
                aria-label="Format document"
                onClick={() => monacoEditorRef.current?.getAction('editor.action.formatDocument')?.run()}
              >
                <Sparkles size={12} strokeWidth={1.5} />
              </button>
            </>
          )}

          {activeTab && !activeTab.binaryBase64 && activeTab.content !== activeTab.savedContent && (
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => void onSaveFile(activeTab.path)}
            >
              <Save size={12} strokeWidth={1.5} />
              Save
            </button>
          )}
        </div>
      </div>

      {/* VS Code Breadcrumbs Bar */}
      {activeTab && (
        <div
          aria-label="Editor breadcrumbs"
          style={{
            height: 24,
            padding: '0 12px',
            borderBottom: '1px solid var(--hairline)',
            background: '#121213',
            display: 'flex',
            alignItems: 'center',
            gap: 4,
            fontSize: 11.5,
            color: 'var(--text-muted)',
            overflow: 'hidden',
            flexShrink: 0,
          }}
        >
          {activeTab.path
            .replace(/\\/g, '/')
            .split('/')
            .filter(Boolean)
            .map((seg, idx, arr) => (
              <span key={`${seg}-${idx}`} style={{ display: 'inline-flex', alignItems: 'center', gap: 4, minWidth: 0 }}>
                {idx > 0 && <ChevronRight size={11} strokeWidth={1.5} />}
                <span
                  className="mono"
                  style={{
                    color: idx === arr.length - 1 ? 'var(--text-primary)' : 'var(--text-muted)',
                    whiteSpace: 'nowrap',
                  }}
                >
                  {seg}
                </span>
              </span>
            ))}
        </div>
      )}

      {/* Live agent coding indicator bar */}
      {agentEditingPath && (
        <div
          className="anim-enter"
          style={{
            background: 'var(--bg-card)',
            borderBottom: '1px solid var(--hairline)',
            padding: '6px 12px',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            fontSize: 12,
          }}
        >
          <span style={{ color: 'var(--text-secondary)' }}>
            Agent updating <span className="mono" style={{ color: 'var(--text-primary)' }}>{agentEditingPath}</span>
          </span>
          <div style={{ width: 120 }} className="coding-rail coding-rail-active" />
        </div>
      )}

      {/* Agent Red/Green Change Diff Banner */}
      {activeTab && activeDiff && (
        <div
          className="anim-block"
          style={{
            background: 'var(--bg-card)',
            borderBottom: '1px solid var(--hairline)',
            padding: '4px 12px',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            flexWrap: 'wrap',
            gap: 8,
            fontSize: 12,
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <GitCompareArrows size={13} strokeWidth={1.6} color="var(--accent)" />
            <span style={{ color: 'var(--text-secondary)' }}>Agent changes</span>
            <span className="mono" style={{ fontSize: 11.5, color: 'var(--positive)' }}>
              +{activeDiff.added}
            </span>
            <span className="mono" style={{ fontSize: 11.5, color: 'var(--negative)' }}>
              -{activeDiff.removed}
            </span>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 4 }}>
            <button
              type="button"
              className="bar-btn"
              onClick={() => onToggleDiffView?.(activeTab.path)}
              style={
                activeDiff.viewDiff
                  ? { background: 'var(--accent-muted)', color: 'var(--accent)' }
                  : undefined
              }
            >
              {activeDiff.viewDiff ? 'Edit Code' : 'View Red/Green Diff'}
            </button>
            <button
              type="button"
              className="icon-btn"
              title="Dismiss diff highlight"
              aria-label="Dismiss diff highlight"
              onClick={() => onDismissDiff?.(activeTab.path)}
            >
              <Check size={13} strokeWidth={1.7} color="var(--positive)" />
            </button>
          </div>
        </div>
      )}

      {/* Editor & Rich Preview Surface */}
      <div style={{ flex: 1, minHeight: 0, position: 'relative', display: 'flex' }}>
        {isBrowserTabActive && aiBrowser ? (
          <AiBrowserView
            state={aiBrowser}
            onNavigate={onBrowserNavigate}
            onRefresh={onBrowserRefresh}
            onChangeSubView={onChangeBrowserSubView}
          />
        ) : activeTab ? (
          activeTab.binaryBase64 ? (
            renderPreviewSurface(activeTab, activeKind)
          ) : supportsToggle && currentLayout === 'preview' ? (
            <div style={{ flex: 1, minWidth: 0, height: '100%' }}>
              {renderPreviewSurface(activeTab, activeKind)}
            </div>
          ) : !monacoReady ? (
            <div
              style={{
                flex: 1,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                fontSize: 12.5,
                color: 'var(--text-muted)',
              }}
            >
              Initializing editor…
            </div>
          ) : activeDiff && activeDiff.viewDiff ? (
            <DiffEditor
              height="100%"
              original={activeDiff.before}
              modified={activeDiff.after}
              language={inferLanguage(activeTab.path)}
              theme="zeor-graphite"
              onMount={(diffEditor, monaco) => {
                handleMount(diffEditor.getModifiedEditor(), monaco);
              }}
              options={{
                readOnly: true,
                renderSideBySide: false,
                automaticLayout: true,
                fontFamily: "'JetBrains Mono', 'Cascadia Code', monospace",
                fontSize: 13,
                lineHeight: 20,
                minimap: { enabled: false },
                scrollBeyondLastLine: false,
                renderIndicators: true,
              }}
            />
          ) : supportsToggle && currentLayout === 'split' ? (
            <div style={{ flex: 1, minWidth: 0, height: '100%', display: 'flex' }}>
              <div style={{ flex: 1, minWidth: 0, height: '100%', borderRight: '1px solid var(--hairline)' }}>
                <Editor
                  height="100%"
                  path={activeTab.path}
                  language={inferLanguage(activeTab.path)}
                  theme="zeor-graphite"
                  value={activeTab.content}
                  onMount={handleMount}
                  onChange={(val) => onChangeContent(activeTab.path, val ?? '')}
                  options={{
                    automaticLayout: true,
                    fontFamily: "'JetBrains Mono', 'Cascadia Code', monospace",
                    fontSize,
                    lineHeight: Math.round(fontSize * 1.54),
                    wordWrap: effectiveWrap ? 'on' : 'off',
                    minimap: { enabled: effectiveMinimap },
                    scrollBeyondLastLine: false,
                    padding: { top: 12 },
                    smoothScrolling: true,
                    bracketPairColorization: { enabled: true },
                    guides: { indentation: true },
                  }}
                />
              </div>
              <div style={{ flex: 1, minWidth: 0, height: '100%' }}>
                {renderPreviewSurface(activeTab, activeKind)}
              </div>
            </div>
          ) : (
            <div style={{ flex: 1, minWidth: 0, height: '100%' }}>
              <Editor
                height="100%"
                path={activeTab.path}
                language={inferLanguage(activeTab.path)}
                theme="zeor-graphite"
                value={activeTab.content}
                onMount={handleMount}
                onChange={(val) => onChangeContent(activeTab.path, val ?? '')}
                options={{
                  automaticLayout: true,
                  fontFamily: "'JetBrains Mono', 'Cascadia Code', monospace",
                  fontSize,
                  lineHeight: Math.round(fontSize * 1.54),
                  wordWrap: effectiveWrap ? 'on' : 'off',
                  minimap: { enabled: effectiveMinimap },
                  scrollBeyondLastLine: false,
                  padding: { top: 12 },
                  smoothScrolling: true,
                  bracketPairColorization: { enabled: true },
                  guides: { indentation: true },
                }}
              />
            </div>
          )
        ) : (
          <div
            style={{
              flex: 1,
              height: '100%',
              padding: 20,
              textAlign: 'center',
              display: 'flex',
              flexDirection: 'column',
              alignItems: 'center',
              justifyContent: 'center',
              gap: 10,
              color: 'var(--text-muted)',
            }}
          >
            <Code2 size={28} strokeWidth={1.25} />
            <div className="zeor-display" style={{ fontSize: 13.5, color: 'var(--text-secondary)' }}>
              Select a file from the explorer (code, HTML, Markdown, PDF, image, video) or ask Zeor Agent to build one
            </div>
            <div style={{ display: 'flex', flexWrap: 'wrap', justifyContent: 'center', gap: 10, fontSize: 12 }}>
              <span className="keycap">Ctrl + P</span>
              <span>Quick Open</span>
              <span className="keycap">Ctrl + Shift + P</span>
              <span>Command Palette</span>
              <span className="keycap">Ctrl + S</span>
              <span>Save</span>
            </div>
          </div>
        )}
      </div>

      {/* VS Code Bottom Status Bar */}
      <div
        role="status"
        aria-label="Editor Status Bar"
        style={{
          height: 24,
          padding: '0 10px',
          borderTop: '1px solid var(--hairline)',
          background: 'var(--bg-deepest)',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 10,
          fontSize: 11,
          color: 'var(--text-muted)',
          flexShrink: 0,
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, minWidth: 0 }}>
          {gitBranch && (
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: 4, color: 'var(--text-secondary)' }}>
              <GitBranch size={11} strokeWidth={1.5} color="var(--accent)" />
              <span className="mono">{gitBranch}</span>
            </span>
          )}
          <span className="mono">
            {tabs.filter((t) => !t.binaryBase64 && t.content !== t.savedContent).length} unsaved
          </span>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexShrink: 0 }}>
          {activeTab && !activeTab.binaryBase64 && (
            <>
              <button
                type="button"
                className="bar-btn"
                title="Go to Line (Ctrl+G)"
                onClick={() => onOpenPalette?.('goto')}
                style={{ height: 18, padding: '0 5px', fontSize: 11 }}
              >
                <span className="mono">
                  Ln {cursorPos.line}, Col {cursorPos.col}
                </span>
              </button>
              <span className="mono">UTF-8</span>
              <span className="mono">{inferLanguage(activeTab.path)}</span>
              <button
                type="button"
                className="bar-btn"
                title="Toggle Word Wrap (Alt+Z)"
                onClick={() => (onToggleWordWrap ? onToggleWordWrap() : setLocalWrap((v) => !v))}
                style={{
                  height: 18,
                  padding: '0 5px',
                  fontSize: 11,
                  color: effectiveWrap ? 'var(--accent)' : 'var(--text-muted)',
                }}
              >
                <WrapText size={11} />
                Wrap: {effectiveWrap ? 'On' : 'Off'}
              </button>
              <button
                type="button"
                className="bar-btn"
                title="Toggle Minimap (Ctrl+M)"
                onClick={() => (onToggleMinimap ? onToggleMinimap() : setLocalMinimap((v) => !v))}
                style={{
                  height: 18,
                  padding: '0 5px',
                  fontSize: 11,
                  color: effectiveMinimap ? 'var(--accent)' : 'var(--text-muted)',
                }}
              >
                Minimap: {effectiveMinimap ? 'On' : 'Off'}
              </button>
            </>
          )}
          <button
            type="button"
            className="bar-btn"
            title="Command Palette & Shortcuts (Ctrl+Shift+P)"
            onClick={() => onOpenPalette?.('shortcuts')}
            style={{ height: 18, padding: '0 5px', fontSize: 11 }}
          >
            <Keyboard size={11} />
            Shortcuts
          </button>
        </div>
      </div>
    </section>
  );
}
