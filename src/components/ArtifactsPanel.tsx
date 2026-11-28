import { useRef, useState } from 'react';
import {
  Check,
  Code2,
  Copy,
  Download,
  Eye,
  FileText,
  FolderOutput,
  Globe,
  Image as ImageIcon,
  Loader2,
  Pencil,
  Plus,
  Search,
  Trash2,
  Upload,
  X,
} from 'lucide-react';
import { MarkdownMessage } from './MarkdownMessage';
import {
  ipc,
  isTauriRuntime,
  type ArtifactKind,
  type ArtifactRecord,
  type SaveArtifactInput,
  type WebSearchResult,
} from '../lib/ipc';

interface ArtifactsPanelProps {
  artifacts: ArtifactRecord[];
  width: number;
  onRefreshArtifacts: () => Promise<void>;
  onSaveArtifact: (input: SaveArtifactInput) => Promise<ArtifactRecord>;
  onDeleteArtifact: (id: string) => Promise<void>;
  onExportToWorkspace: (id: string, targetPath?: string) => Promise<string | null>;
  onClose: () => void;
}

const FILTER_TABS: Array<{ id: 'all' | ArtifactKind; label: string }> = [
  { id: 'all', label: 'All' },
  { id: 'markdown', label: '.md' },
  { id: 'image', label: 'Images' },
  { id: 'html', label: 'HTML' },
  { id: 'code', label: 'Code' },
];

export function ArtifactsPanel({
  artifacts,
  width,
  onSaveArtifact,
  onDeleteArtifact,
  onExportToWorkspace,
  onClose,
}: ArtifactsPanelProps) {
  const [selectedId, setSelectedId] = useState<string | null>(artifacts[0]?.id ?? null);
  const [filterKind, setFilterKind] = useState<'all' | ArtifactKind>('all');
  const [searchQuery, setSearchQuery] = useState('');
  const [editing, setEditing] = useState(false);
  const [editContent, setEditContent] = useState('');
  const [editTitle, setEditTitle] = useState('');
  const [htmlViewMode, setHtmlViewMode] = useState<'preview' | 'source'>('preview');
  const [copied, setCopied] = useState(false);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [dragActive, setDragActive] = useState(false);

  // Built-in Live Web Search sub-panel powered by Wigolo-modeled multi-engine backend
  const [webMode, setWebMode] = useState(false);
  const [webQuery, setWebQuery] = useState('');
  const [webSearching, setWebSearching] = useState(false);
  const [webResults, setWebResults] = useState<WebSearchResult[]>([]);

  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const filtered = artifacts.filter((a) => {
    if (filterKind !== 'all' && a.kind !== filterKind) return false;
    const q = searchQuery.trim().toLowerCase();
    return (
      !q ||
      a.title.toLowerCase().includes(q) ||
      a.filename.toLowerCase().includes(q)
    );
  });

  const activeArtifact =
    artifacts.find((a) => a.id === selectedId) ?? filtered[0] ?? artifacts[0] ?? null;

  const notifyStatus = (msg: string) => {
    setStatusMsg(msg);
    window.setTimeout(() => setStatusMsg((cur) => (cur === msg ? null : cur)), 2400);
  };

  const handleCreateMarkdown = async () => {
    const stamp = new Date().toISOString().slice(11, 19).replace(/:/g, '');
    const saved = await onSaveArtifact({
      title: `Note ${stamp}`,
      filename: `note-${stamp}.md`,
      kind: 'markdown',
      content: `# Note\n\nWrite Markdown notes, plans, or diagrams here.\n`,
      createdBy: 'user',
    });
    setSelectedId(saved.id);
    setEditTitle(saved.title);
    setEditContent(saved.content);
    setEditing(true);
    setWebMode(false);
  };

  const ingestUploadedFiles = async (fileList: FileList | null) => {
    if (!fileList || fileList.length === 0) return;
    for (const file of Array.from(fileList)) {
      const lower = file.name.toLowerCase();
      const isImage =
        file.type.startsWith('image/') ||
        /\.(png|jpe?g|gif|webp|svg|bmp)$/i.test(lower);

      const content = await readFileContent(file, isImage);
      const saved = await onSaveArtifact({
        title: file.name,
        filename: file.name,
        kind: isImage ? 'image' : undefined,
        mimeType: file.type || undefined,
        content,
        createdBy: 'user',
      });
      setSelectedId(saved.id);
      setWebMode(false);
      notifyStatus(`Saved ${saved.filename}`);
    }
  };

  const handleSaveEdits = async () => {
    if (!activeArtifact) return;
    const saved = await onSaveArtifact({
      id: activeArtifact.id,
      title: editTitle.trim() || activeArtifact.title,
      filename: activeArtifact.filename,
      kind: activeArtifact.kind,
      mimeType: activeArtifact.mimeType,
      content: editContent,
      createdBy: activeArtifact.createdBy,
    });
    setSelectedId(saved.id);
    setEditing(false);
    notifyStatus(`Updated ${saved.filename}`);
  };

  const handleCopyContent = async () => {
    if (!activeArtifact) return;
    try {
      await navigator.clipboard.writeText(activeArtifact.content);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1200);
    } catch {
      // Clipboard unavailable in restricted browser tests
    }
  };

  const handleDownload = () => {
    if (!activeArtifact) return;
    const href = activeArtifact.content.startsWith('data:')
      ? activeArtifact.content
      : URL.createObjectURL(new Blob([activeArtifact.content], { type: activeArtifact.mimeType }));
    const a = document.createElement('a');
    a.href = href;
    a.download = activeArtifact.filename;
    a.click();
    if (!activeArtifact.content.startsWith('data:')) {
      URL.revokeObjectURL(href);
    }
  };

  const handleWebSearch = async () => {
    const q = webQuery.trim();
    if (!q || webSearching) return;
    setWebSearching(true);
    try {
      const hits = isTauriRuntime() ? await ipc.webSearchQuery(q, 10) : [];
      setWebResults(hits);
    } catch (err) {
      notifyStatus(`Search failed: ${String(err)}`);
    } finally {
      setWebSearching(false);
    }
  };

  const handleSaveWebPageAsArtifact = async (hit: WebSearchResult) => {
    setWebSearching(true);
    try {
      const page = isTauriRuntime()
        ? await ipc.fetchWebpageUrl(hit.url, 10_000)
        : { url: hit.url, title: hit.title, markdown: hit.snippet, links: [] };
      const slug = hit.title
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/(^-|-$)/g, '')
        .slice(0, 36);
      const saved = await onSaveArtifact({
        title: page.title || hit.title,
        filename: `${slug || 'web-research'}.md`,
        kind: 'markdown',
        content: `# ${page.title || hit.title}\n\nSource: ${page.url}\n\n${page.markdown}`,
        createdBy: 'agent',
      });
      setSelectedId(saved.id);
      setWebMode(false);
      notifyStatus(`Saved ${saved.filename}`);
    } catch (err) {
      notifyStatus(`Fetch failed: ${String(err)}`);
    } finally {
      setWebSearching(false);
    }
  };

  return (
    <aside
      aria-label="Artifacts Panel"
      className="anim-panel-right"
      onDragOver={(e) => {
        e.preventDefault();
        setDragActive(true);
      }}
      onDragLeave={() => setDragActive(false)}
      onDrop={(e) => {
        e.preventDefault();
        setDragActive(false);
        void ingestUploadedFiles(e.dataTransfer.files);
      }}
      style={{
        width,
        minWidth: 280,
        height: '100%',
        background: 'var(--bg-deepest)',
        borderLeft: '1px solid var(--hairline)',
        outline: dragActive ? '2px dashed var(--accent)' : 'none',
        outlineOffset: -4,
        display: 'flex',
        flexDirection: 'column',
        flexShrink: 0,
      }}
    >
      {/* Header */}
      <div
        style={{
          height: 40,
          padding: '0 10px 0 12px',
          borderBottom: '1px solid var(--hairline)',
          display: 'flex',
          justifyContent: 'space-between',
          alignItems: 'center',
          gap: 6,
          flexShrink: 0,
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 6, minWidth: 0 }}>
          <FileText size={14} strokeWidth={1.5} color="var(--accent)" style={{ flexShrink: 0 }} />
          <span className="zeor-display" style={{ fontSize: 13.5, fontWeight: 600, whiteSpace: 'nowrap' }}>
            Artifacts
          </span>
          <span className="mono" style={{ fontSize: 11, color: 'var(--text-muted)' }}>
            {artifacts.length}
          </span>
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 2, flexShrink: 0 }}>
          <button
            type="button"
            className={`icon-btn${webMode ? ' is-active' : ''}`}
            title="Live Web Search"
            aria-label="Toggle live web search"
            onClick={() => setWebMode((v) => !v)}
          >
            <Globe size={14} strokeWidth={1.5} />
          </button>
          <button
            type="button"
            className="icon-btn"
            title="New Markdown Artifact"
            aria-label="New Markdown artifact"
            onClick={() => void handleCreateMarkdown()}
          >
            <Plus size={14} strokeWidth={1.5} />
          </button>
          <button
            type="button"
            className="icon-btn"
            title="Upload .md, image, or file"
            aria-label="Upload artifact file"
            onClick={() => fileInputRef.current?.click()}
          >
            <Upload size={14} strokeWidth={1.5} />
          </button>
          <button
            type="button"
            className="icon-btn"
            aria-label="Close artifacts panel"
            onClick={onClose}
          >
            <X size={14} strokeWidth={1.5} />
          </button>
          <input
            ref={fileInputRef}
            type="file"
            multiple
            accept=".md,.markdown,.txt,.json,.html,.svg,.png,.jpg,.jpeg,.gif,.webp,.rs,.ts,.tsx,.js,.py,*"
            style={{ display: 'none' }}
            onChange={(e) => {
              void ingestUploadedFiles(e.target.files);
              e.target.value = '';
            }}
          />
        </div>
      </div>

      {statusMsg && (
        <div
          className="anim-block"
          style={{
            padding: '5px 12px',
            background: 'var(--bg-card)',
            borderBottom: '1px solid var(--hairline)',
            fontSize: 11.5,
            color: 'var(--positive)',
          }}
        >
          {statusMsg}
        </div>
      )}

      {/* Live Web Search View OR Artifacts Vault View */}
      {webMode ? (
        <div style={{ flex: 1, minHeight: 0, display: 'flex', flexDirection: 'column' }}>
          <div
            style={{
              padding: 10,
              borderBottom: '1px solid var(--hairline)',
              display: 'flex',
              gap: 6,
            }}
          >
            <input
              type="text"
              className="input"
              value={webQuery}
              onChange={(e) => setWebQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void handleWebSearch();
              }}
              placeholder="Search live web"
              style={{ height: 30, fontSize: 12 }}
            />
            <button
              type="button"
              className="btn btn-sm btn-accent"
              onClick={() => void handleWebSearch()}
              disabled={webSearching || !webQuery.trim()}
            >
              {webSearching ? <Loader2 size={12} className="anim-spin" /> : <Search size={12} />}
            </button>
          </div>

          <div style={{ flex: 1, overflowY: 'auto', padding: 10, display: 'flex', flexDirection: 'column', gap: 8 }}>
            {webResults.length === 0 ? (
              <div style={{ padding: 12, fontSize: 12, color: 'var(--text-muted)' }}>
                Search real-time web results and save any live webpage cleanly as a `.md` artifact.
              </div>
            ) : (
              webResults.map((hit, idx) => (
                <div
                  key={`${hit.url}-${idx}`}
                  className="anim-block"
                  style={{
                    padding: 10,
                    borderBottom: '1px solid var(--hairline)',
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 4,
                  }}
                >
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 6 }}>
                    <a
                      href={hit.url}
                      target="_blank"
                      rel="noreferrer"
                      style={{ fontSize: 12.5, fontWeight: 500, color: 'var(--accent)', textDecoration: 'none' }}
                    >
                      {hit.title}
                    </a>
                    <button
                      type="button"
                      className="btn btn-sm"
                      title="Fetch page and save as Markdown artifact"
                      onClick={() => void handleSaveWebPageAsArtifact(hit)}
                      style={{ height: 22, padding: '0 6px', fontSize: 11, flexShrink: 0 }}
                    >
                      Save .md
                    </button>
                  </div>
                  <div className="mono" style={{ fontSize: 10.5, color: 'var(--text-muted)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                    {hit.engine} · {hit.url}
                  </div>
                  {hit.snippet && (
                    <div style={{ fontSize: 12, color: 'var(--text-secondary)', lineHeight: '17px' }}>
                      {hit.snippet}
                    </div>
                  )}
                </div>
              ))
            )}
          </div>
        </div>
      ) : (
        <div style={{ flex: 1, minHeight: 0, display: 'flex', flexDirection: 'column' }}>
          {/* Filter + List */}
          <div style={{ padding: '8px 10px', borderBottom: '1px solid var(--hairline)', display: 'flex', flexDirection: 'column', gap: 6 }}>
            <div style={{ display: 'flex', gap: 4 }}>
              {FILTER_TABS.map((tab) => {
                const active = filterKind === tab.id;
                return (
                  <button
                    key={tab.id}
                    type="button"
                    className="btn btn-sm"
                    onClick={() => setFilterKind(tab.id)}
                    style={{
                      height: 22,
                      padding: '0 7px',
                      fontSize: 11,
                      borderColor: active ? 'var(--accent)' : undefined,
                      color: active ? 'var(--accent)' : 'var(--text-secondary)',
                    }}
                  >
                    {tab.label}
                  </button>
                );
              })}
            </div>
            {artifacts.length > 3 && (
              <input
                type="text"
                className="input"
                value={searchQuery}
                onChange={(e) => setSearchQuery(e.target.value)}
                placeholder="Filter saved artifacts..."
                style={{ height: 26, fontSize: 11.5 }}
              />
            )}
            <div style={{ maxHeight: 150, overflowY: 'auto', display: 'flex', flexDirection: 'column', gap: 2 }}>
              {filtered.length === 0 ? (
                <div style={{ padding: '8px 4px', fontSize: 11.5, color: 'var(--text-muted)' }}>
                  Drop any `.md`, image, or HTML file here, upload above, or ask Zeor Agent to save an artifact.
                </div>
              ) : (
                filtered.map((item) => {
                  const isSelected = activeArtifact?.id === item.id;
                  return (
                    <div
                      key={item.id}
                      className="zeor-hover-row"
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        padding: '5px 7px',
                        borderRadius: 'var(--radius-sm)',
                        borderLeft: isSelected ? '2px solid var(--accent)' : '2px solid transparent',
                        background: isSelected ? 'var(--bg-raised)' : 'transparent',
                        gap: 6,
                      }}
                    >
                      <button
                        type="button"
                        onClick={() => {
                          setSelectedId(item.id);
                          setEditing(false);
                        }}
                        style={{
                          flex: 1,
                          minWidth: 0,
                          background: 'transparent',
                          border: 'none',
                          padding: 0,
                          display: 'flex',
                          alignItems: 'center',
                          gap: 6,
                          textAlign: 'left',
                          color: isSelected ? 'var(--text-primary)' : 'var(--text-secondary)',
                          fontSize: 12,
                        }}
                      >
                        {item.kind === 'image' ? (
                          <ImageIcon size={12} strokeWidth={1.6} color="var(--accent)" />
                        ) : item.kind === 'html' ? (
                          <Eye size={12} strokeWidth={1.6} color="var(--accent)" />
                        ) : item.kind === 'code' ? (
                          <Code2 size={12} strokeWidth={1.6} />
                        ) : (
                          <FileText size={12} strokeWidth={1.6} />
                        )}
                        <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                          {item.title}
                        </span>
                      </button>
                      <span className="mono" style={{ fontSize: 10, color: 'var(--text-muted)', flexShrink: 0 }}>
                        {item.filename}
                      </span>
                    </div>
                  );
                })
              )}
            </div>
          </div>

          {/* Active Artifact Viewer / Editor */}
          {activeArtifact && (
            <div style={{ flex: 1, minHeight: 0, display: 'flex', flexDirection: 'column' }}>
              <div
                style={{
                  padding: '8px 12px',
                  background: 'var(--bg-card)',
                  borderBottom: '1px solid var(--hairline)',
                  display: 'flex',
                  justifyContent: 'space-between',
                  alignItems: 'center',
                  gap: 6,
                }}
              >
                <div style={{ minWidth: 0 }}>
                  <div style={{ fontSize: 12.5, fontWeight: 500, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                    {activeArtifact.title}
                  </div>
                  <div className="mono" style={{ fontSize: 10.5, color: 'var(--text-muted)' }}>
                    {activeArtifact.filename} · {formatBytes(activeArtifact.sizeBytes)}
                  </div>
                </div>
                <div style={{ display: 'flex', alignItems: 'center', gap: 4, flexShrink: 0 }}>
                  {activeArtifact.kind === 'html' && !editing && (
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => setHtmlViewMode((m) => (m === 'preview' ? 'source' : 'preview'))}
                    >
                      {htmlViewMode === 'preview' ? 'Source' : 'Preview'}
                    </button>
                  )}
                  {activeArtifact.kind !== 'image' && (
                    <button
                      type="button"
                      className="btn btn-sm"
                      title={editing ? 'Cancel edit' : 'Edit artifact'}
                      aria-label={editing ? 'Cancel edit' : 'Edit artifact'}
                      onClick={() => {
                        if (editing) {
                          setEditing(false);
                        } else {
                          setEditTitle(activeArtifact.title);
                          setEditContent(activeArtifact.content);
                          setEditing(true);
                        }
                      }}
                    >
                      <Pencil size={11} strokeWidth={1.5} />
                    </button>
                  )}
                  <button
                    type="button"
                    className="btn btn-sm"
                    title="Copy content"
                    aria-label="Copy artifact"
                    onClick={() => void handleCopyContent()}
                  >
                    {copied ? <Check size={11} color="var(--positive)" /> : <Copy size={11} />}
                  </button>
                  <button
                    type="button"
                    className="btn btn-sm"
                    title="Save copy into project folder"
                    aria-label="Export artifact to workspace"
                    onClick={() =>
                      void onExportToWorkspace(activeArtifact.id, activeArtifact.filename).then((savedPath) => {
                        if (savedPath) notifyStatus(`Exported to ${savedPath}`);
                      })
                    }
                  >
                    <FolderOutput size={11} strokeWidth={1.5} />
                  </button>
                  <button
                    type="button"
                    className="btn btn-sm"
                    title="Download file"
                    aria-label="Download artifact"
                    onClick={handleDownload}
                  >
                    <Download size={11} strokeWidth={1.5} />
                  </button>
                  <button
                    type="button"
                    className="btn btn-sm"
                    title="Delete artifact"
                    aria-label={`Delete ${activeArtifact.title}`}
                    onClick={() => void onDeleteArtifact(activeArtifact.id)}
                  >
                    <Trash2 size={11} strokeWidth={1.5} />
                  </button>
                </div>
              </div>

              <div style={{ flex: 1, overflowY: 'auto', padding: 12 }}>
                {editing ? (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 8, height: '100%' }}>
                    <input
                      type="text"
                      className="input"
                      value={editTitle}
                      onChange={(e) => setEditTitle(e.target.value)}
                      placeholder="Artifact title"
                      style={{ height: 30, fontSize: 12 }}
                    />
                    <textarea
                      className="mono"
                      value={editContent}
                      onChange={(e) => setEditContent(e.target.value)}
                      style={{
                        flex: 1,
                        minHeight: 220,
                        resize: 'none',
                        padding: 10,
                        borderRadius: 'var(--radius-sm)',
                        border: '1px solid var(--hairline)',
                        background: 'var(--bg-card)',
                        fontSize: 12,
                        lineHeight: '18px',
                        outline: 'none',
                      }}
                    />
                    <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 6 }}>
                      <button type="button" className="btn btn-sm" onClick={() => setEditing(false)}>
                        Cancel
                      </button>
                      <button type="button" className="btn btn-sm btn-accent" onClick={() => void handleSaveEdits()}>
                        Save Artifact
                      </button>
                    </div>
                  </div>
                ) : activeArtifact.kind === 'image' ? (
                  <div style={{ display: 'flex', justifyContent: 'center', padding: 8, background: 'var(--bg-card)', borderRadius: 'var(--radius-md)', border: '1px solid var(--hairline)' }}>
                    {activeArtifact.content.startsWith('data:image/') ? (
                      <img
                        src={activeArtifact.content}
                        alt={activeArtifact.title}
                        style={{ maxWidth: '100%', maxHeight: 440, borderRadius: 'var(--radius-sm)', objectFit: 'contain' }}
                      />
                    ) : activeArtifact.content.trim().startsWith('<svg') ? (
                      <img
                        src={`data:image/svg+xml;utf8,${encodeURIComponent(activeArtifact.content)}`}
                        alt={activeArtifact.title}
                        style={{ maxWidth: '100%', maxHeight: 440 }}
                      />
                    ) : (
                      <pre className="mono" style={{ margin: 0, fontSize: 11, whiteSpace: 'pre-wrap' }}>
                        {activeArtifact.content}
                      </pre>
                    )}
                  </div>
                ) : activeArtifact.kind === 'html' && htmlViewMode === 'preview' ? (
                  <iframe
                    title={activeArtifact.title}
                    sandbox="allow-scripts"
                    srcDoc={activeArtifact.content}
                    style={{
                      width: '100%',
                      height: '100%',
                      minHeight: 300,
                      border: '1px solid var(--hairline)',
                      borderRadius: 'var(--radius-sm)',
                      background: '#ffffff',
                    }}
                  />
                ) : activeArtifact.kind === 'markdown' ? (
                  <MarkdownMessage content={activeArtifact.content} />
                ) : (
                  <pre
                    className="mono"
                    style={{
                      margin: 0,
                      padding: 10,
                      borderRadius: 'var(--radius-sm)',
                      background: '#0b0b0c',
                      border: '1px solid var(--hairline)',
                      fontSize: 11.5,
                      lineHeight: '17px',
                      whiteSpace: 'pre-wrap',
                      overflowX: 'auto',
                    }}
                  >
                    {activeArtifact.content}
                  </pre>
                )}
              </div>
            </div>
          )}
        </div>
      )}
    </aside>
  );
}

function readFileContent(file: File, asDataUrl: boolean): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result ?? ''));
    reader.onerror = () => reject(reader.error ?? new Error('Failed reading file'));
    if (asDataUrl) {
      reader.readAsDataURL(file);
    } else {
      reader.readAsText(file);
    }
  });
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}
