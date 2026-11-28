import { useEffect, useRef, useState } from 'react';
import {
  Check,
  ChevronDown,
  ChevronRight,
  ChevronsDownUp,
  FileCode2,
  FilePlus,
  Folder,
  FolderOpen,
  FolderPlus,
  Pencil,
  RefreshCw,
  Search,
  Trash2,
  X,
} from 'lucide-react';
import { ipc, type FileNode, type SearchMatch } from '../lib/ipc';

interface FileExplorerProps {
  workspaceName: string;
  tree: FileNode[];
  activeFilePath: string | null;
  agentEditingPath: string | null;
  width: number;
  focusSearchSeq?: number;
  onOpenFile: (relativePath: string) => void;
  onRefreshTree: () => Promise<void>;
  onEntryRenamed?: (oldPath: string, newPath: string) => void;
  onEntryDeleted?: (relativePath: string) => void;
}

export function FileExplorer({
  workspaceName,
  tree,
  activeFilePath,
  agentEditingPath,
  width,
  focusSearchSeq = 0,
  onOpenFile,
  onRefreshTree,
  onEntryRenamed,
  onEntryDeleted,
}: FileExplorerProps) {
  const [expanded, setExpanded] = useState<Record<string, boolean>>({ src: true });
  const [creating, setCreating] = useState<{ isDir: boolean } | null>(null);
  const [newPath, setNewPath] = useState('');
  const [renamingPath, setRenamingPath] = useState<string | null>(null);
  const [renameTarget, setRenameTarget] = useState('');
  const [confirmDeletePath, setConfirmDeletePath] = useState<string | null>(null);
  const [searchMode, setSearchMode] = useState(false);
  const [searchQuery, setSearchQuery] = useState('');
  const [matches, setMatches] = useState<SearchMatch[]>([]);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const searchInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    if (focusSearchSeq > 0) {
      setSearchMode(true);
      window.setTimeout(() => searchInputRef.current?.focus(), 0);
    }
  }, [focusSearchSeq]);

  const toggleDir = (rel: string) => {
    setExpanded((prev) => ({ ...prev, [rel]: !prev[rel] }));
  };

  const expandAncestors = (relPath: string) => {
    const parts = relPath.split('/').filter(Boolean);
    if (parts.length <= 1) return;
    setExpanded((prev) => {
      const next = { ...prev };
      let acc = '';
      for (let i = 0; i < parts.length - 1; i += 1) {
        acc = acc ? `${acc}/${parts[i]}` : parts[i];
        next[acc] = true;
      }
      return next;
    });
  };

  const handleCreate = async () => {
    if (!creating || !newPath.trim()) {
      setCreating(null);
      return;
    }
    setErrorMsg(null);
    const created = newPath.trim().replace(/\\/g, '/');
    const isDir = creating.isDir;
    try {
      await ipc.createEntry(created, isDir);
      expandAncestors(created);
      setNewPath('');
      setCreating(null);
      await onRefreshTree();
      if (!isDir) {
        onOpenFile(created);
      }
    } catch (err) {
      setErrorMsg(String(err));
    }
  };

  const handleRename = async () => {
    if (!renamingPath || !renameTarget.trim() || renameTarget.trim() === renamingPath) {
      setRenamingPath(null);
      return;
    }
    setErrorMsg(null);
    try {
      const oldPath = renamingPath;
      const next = renameTarget.trim().replace(/\\/g, '/');
      await ipc.renameEntry(oldPath, next);
      setRenamingPath(null);
      await onRefreshTree();
      onEntryRenamed?.(oldPath, next);
    } catch (err) {
      setErrorMsg(String(err));
    }
  };

  const handleDelete = async (rel: string) => {
    setErrorMsg(null);
    try {
      await ipc.deleteEntry(rel);
      setConfirmDeletePath(null);
      await onRefreshTree();
      onEntryDeleted?.(rel);
    } catch (err) {
      setErrorMsg(String(err));
    }
  };

  const handleSearch = async () => {
    if (!searchQuery.trim()) {
      setMatches([]);
      return;
    }
    setErrorMsg(null);
    try {
      const res = await ipc.searchWorkspace(searchQuery.trim(), 80);
      setMatches(res);
    } catch (err) {
      setErrorMsg(String(err));
    }
  };

  const renderNode = (node: FileNode, depth: number) => {
    const isOpen = !!expanded[node.relativePath];
    const isActive = activeFilePath === node.relativePath;
    const isAgentEditing = agentEditingPath === node.relativePath;
    const isRenaming = renamingPath === node.relativePath;
    const isConfirmDelete = confirmDeletePath === node.relativePath;

    if (isRenaming) {
      return (
        <div
          key={node.relativePath}
          style={{ padding: `2px 8px 2px ${8 + depth * 12}px`, display: 'flex', gap: 4 }}
        >
          <input
            className="input mono"
            style={{ height: 24, fontSize: 12, padding: '0 6px' }}
            value={renameTarget}
            autoFocus
            onChange={(e) => setRenameTarget(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void handleRename();
              if (e.key === 'Escape') setRenamingPath(null);
            }}
          />
          <button type="button" className="btn btn-sm" onClick={() => void handleRename()}>
            <Check size={11} strokeWidth={1.75} />
          </button>
        </div>
      );
    }

    return (
      <div key={node.relativePath}>
        <div
          className="tree-row"
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            height: 28,
            paddingLeft: 8 + depth * 12,
            paddingRight: 8,
            borderRadius: 'var(--radius-sm)',
            background: isActive ? 'var(--bg-raised)' : 'transparent',
            borderLeft: isAgentEditing ? '2px solid var(--accent)' : '2px solid transparent',
            transition: 'background var(--dur-fast) var(--ease-zeor)',
          }}
        >
          <button
            type="button"
            onClick={() => (node.isDir ? toggleDir(node.relativePath) : onOpenFile(node.relativePath))}
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: 6,
              background: 'transparent',
              border: 'none',
              padding: 0,
              flex: 1,
              minWidth: 0,
              textAlign: 'left',
              color: isActive ? 'var(--text-primary)' : 'var(--text-secondary)',
              fontSize: 13,
            }}
          >
            <span style={{ width: 14, display: 'inline-flex', justifyContent: 'center', flexShrink: 0 }}>
              {node.isDir ? (
                isOpen ? (
                  <ChevronDown size={13} strokeWidth={1.5} />
                ) : (
                  <ChevronRight size={13} strokeWidth={1.5} />
                )
              ) : null}
            </span>
            {node.isDir ? (
              isOpen ? (
                <FolderOpen size={14} strokeWidth={1.5} color="var(--accent)" />
              ) : (
                <Folder size={14} strokeWidth={1.5} color="var(--text-muted)" />
              )
            ) : (
              <FileCode2 size={14} strokeWidth={1.5} color={isAgentEditing ? 'var(--accent)' : 'var(--text-muted)'} />
            )}
            <span
              style={{
                overflow: 'hidden',
                textOverflow: 'ellipsis',
                whiteSpace: 'nowrap',
              }}
            >
              {node.name}
            </span>
          </button>

          {isAgentEditing ? (
            <span className="mono" style={{ fontSize: 10, color: 'var(--accent)' }}>
              edit
            </span>
          ) : isConfirmDelete ? (
            <div style={{ display: 'flex', gap: 2 }}>
              <button
                type="button"
                aria-label={`Confirm delete ${node.name}`}
                onClick={() => void handleDelete(node.relativePath)}
                style={{
                  background: 'var(--negative-muted)',
                  color: '#f3a1a4',
                  border: 'none',
                  borderRadius: 3,
                  padding: '2px 4px',
                  fontSize: 10,
                }}
              >
                del
              </button>
              <button
                type="button"
                aria-label="Cancel delete"
                onClick={() => setConfirmDeletePath(null)}
                style={{ background: 'transparent', border: 'none', padding: 2, display: 'inline-flex' }}
              >
                <X size={11} strokeWidth={1.5} />
              </button>
            </div>
          ) : (
            <div className="tree-row-actions" style={{ display: 'flex', gap: 2 }}>
              <button
                type="button"
                aria-label={`Rename ${node.name}`}
                onClick={() => {
                  setRenamingPath(node.relativePath);
                  setRenameTarget(node.relativePath);
                }}
                style={{ background: 'transparent', border: 'none', padding: 2, display: 'inline-flex' }}
              >
                <Pencil size={11} strokeWidth={1.5} />
              </button>
              <button
                type="button"
                aria-label={`Delete ${node.name}`}
                onClick={() => setConfirmDeletePath(node.relativePath)}
                style={{ background: 'transparent', border: 'none', padding: 2, display: 'inline-flex' }}
              >
                <Trash2 size={11} strokeWidth={1.5} />
              </button>
            </div>
          )}
        </div>

        {node.isDir && isOpen && (
          <div className="anim-tree-children">
            {node.children.map((child) => renderNode(child, depth + 1))}
          </div>
        )}
      </div>
    );
  };

  return (
    <aside
      aria-label="Project Explorer"
      className="anim-panel-left"
      style={{
        width,
        minWidth: 160,
        height: '100%',
        background: 'var(--bg-deepest)',
        borderRight: '1px solid var(--hairline)',
        display: 'flex',
        flexDirection: 'column',
        flexShrink: 0,
        overflow: 'hidden',
      }}
    >
      <div
        style={{
          height: 40,
          padding: '0 10px',
          borderBottom: '1px solid var(--hairline)',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 6,
          minWidth: 0,
        }}
      >
        <span
          className="zeor-display"
          style={{
            fontSize: 13,
            fontWeight: 600,
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            whiteSpace: 'nowrap',
            minWidth: 0,
          }}
        >
          {workspaceName}
        </span>
        <div style={{ display: 'flex', alignItems: 'center', gap: 2, flexShrink: 0 }}>
          <button
            type="button"
            className={`icon-btn${creating && !creating.isDir ? ' is-active' : ''}`}
            aria-label="New file"
            title="New file"
            onClick={() => setCreating({ isDir: false })}
          >
            <FilePlus size={14} strokeWidth={1.5} />
          </button>
          <button
            type="button"
            className={`icon-btn${creating?.isDir ? ' is-active' : ''}`}
            aria-label="New folder"
            title="New folder"
            onClick={() => setCreating({ isDir: true })}
          >
            <FolderPlus size={14} strokeWidth={1.5} />
          </button>
          <button
            type="button"
            className={`icon-btn${searchMode ? ' is-active' : ''}`}
            aria-label="Search files"
            title="Search in project"
            onClick={() => setSearchMode((v) => !v)}
          >
            <Search size={14} strokeWidth={1.5} />
          </button>
          <button
            type="button"
            className="icon-btn"
            aria-label="Collapse all folders"
            title="Collapse all folders"
            onClick={() => setExpanded({})}
          >
            <ChevronsDownUp size={14} strokeWidth={1.5} />
          </button>
          <button
            type="button"
            className="icon-btn"
            aria-label="Refresh tree"
            title="Refresh explorer"
            onClick={() => void onRefreshTree()}
          >
            <RefreshCw size={14} strokeWidth={1.5} />
          </button>
        </div>
      </div>

      {errorMsg && (
        <div
          style={{
            padding: '6px 10px',
            background: 'var(--negative-muted)',
            color: '#f3a1a4',
            fontSize: 11,
            borderBottom: '1px solid var(--hairline)',
          }}
        >
          {errorMsg}
        </div>
      )}

      {creating && (
        <div className="anim-block" style={{ padding: 8, borderBottom: '1px solid var(--hairline)', display: 'flex', gap: 6 }}>
          <input
            className="input mono"
            style={{ height: 28, fontSize: 12 }}
            value={newPath}
            autoFocus
            onChange={(e) => setNewPath(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void handleCreate();
              if (e.key === 'Escape') setCreating(null);
            }}
            placeholder={creating.isDir ? 'src/module' : 'src/file.ts'}
          />
          <button type="button" className="btn btn-sm btn-accent" onClick={() => void handleCreate()}>
            Add
          </button>
        </div>
      )}

      {searchMode && (
        <div className="anim-block" style={{ padding: 8, borderBottom: '1px solid var(--hairline)', display: 'flex', flexDirection: 'column', gap: 8 }}>
          <div style={{ display: 'flex', gap: 6 }}>
            <input
              ref={searchInputRef}
              className="input"
              style={{ height: 28, fontSize: 12 }}
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void handleSearch();
              }}
              placeholder="Search text"
            />
            <button type="button" className="btn btn-sm" onClick={() => void handleSearch()}>
              Find
            </button>
          </div>
          {matches.length > 0 && (
            <div style={{ maxHeight: 160, overflowY: 'auto', display: 'flex', flexDirection: 'column', gap: 2 }}>
              {matches.map((m, idx) => (
                <button
                  key={`${m.path}:${m.line}:${idx}`}
                  type="button"
                  onClick={() => onOpenFile(m.path)}
                  style={{
                    background: 'transparent',
                    border: 'none',
                    textAlign: 'left',
                    padding: '4px 6px',
                    borderRadius: 'var(--radius-sm)',
                    fontSize: 11,
                    color: 'var(--text-secondary)',
                  }}
                >
                  <div className="mono" style={{ color: 'var(--text-primary)' }}>
                    {m.path}:{m.line}
                  </div>
                  <div style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                    {m.text}
                  </div>
                </button>
              ))}
            </div>
          )}
        </div>
      )}

      <div style={{ flex: 1, overflowY: 'auto', padding: 6 }}>
        {tree.length === 0 ? (
          <div style={{ padding: 12, fontSize: 12, color: 'var(--text-muted)' }}>
            Empty directory
          </div>
        ) : (
          tree.map((node) => renderNode(node, 0))
        )}
      </div>
    </aside>
  );
}
