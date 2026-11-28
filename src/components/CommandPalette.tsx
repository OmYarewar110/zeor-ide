import { useEffect, useMemo, useState } from 'react';
import { Command, FileCode2, Hash, Keyboard, Search } from 'lucide-react';
import type { FileNode } from '../lib/ipc';

export type PaletteMode = 'commands' | 'files' | 'goto' | 'shortcuts';

export interface PaletteCommand {
  id: string;
  label: string;
  category: string;
  shortcut?: string;
  run: () => void;
}

interface CommandPaletteProps {
  mode: PaletteMode;
  tree: FileNode[];
  commands: PaletteCommand[];
  onSwitchMode: (mode: PaletteMode) => void;
  onOpenFile: (relativePath: string) => void;
  onGoToLine: (line: number) => void;
  onClose: () => void;
}

function flattenFiles(nodes: FileNode[]): FileNode[] {
  const out: FileNode[] = [];
  const walk = (list: FileNode[]) => {
    for (const n of list) {
      if (n.isDir) {
        if (n.children) walk(n.children);
      } else {
        out.push(n);
      }
    }
  };
  walk(nodes);
  return out;
}

export function CommandPalette({
  mode,
  tree,
  commands,
  onSwitchMode,
  onOpenFile,
  onGoToLine,
  onClose,
}: CommandPaletteProps) {
  const [query, setQuery] = useState('');
  const [selectedIdx, setSelectedIdx] = useState(0);

  const allFiles = useMemo(() => flattenFiles(tree), [tree]);

  const effectiveMode: PaletteMode = useMemo(() => {
    if (query.startsWith('>')) return 'commands';
    if (query.startsWith(':')) return 'goto';
    return mode;
  }, [mode, query]);

  const cleanQuery = useMemo(() => {
    if (query.startsWith('>') || query.startsWith(':')) {
      return query.slice(1).trim().toLowerCase();
    }
    return query.trim().toLowerCase();
  }, [query]);

  const filteredFiles = useMemo(() => {
    if (effectiveMode !== 'files') return [];
    const list = !cleanQuery
      ? allFiles
      : allFiles.filter(
          (f) =>
            f.relativePath.toLowerCase().includes(cleanQuery) ||
            f.name.toLowerCase().includes(cleanQuery),
        );
    return list.slice(0, 60);
  }, [allFiles, cleanQuery, effectiveMode]);

  const filteredCommands = useMemo(() => {
    if (effectiveMode !== 'commands' && effectiveMode !== 'shortcuts') return [];
    if (!cleanQuery) return commands;
    return commands.filter(
      (c) =>
        c.label.toLowerCase().includes(cleanQuery) ||
        c.category.toLowerCase().includes(cleanQuery) ||
        (c.shortcut?.toLowerCase().includes(cleanQuery) ?? false),
    );
  }, [commands, cleanQuery, effectiveMode]);

  const itemCount =
    effectiveMode === 'files'
      ? filteredFiles.length
      : effectiveMode === 'goto'
        ? 1
        : filteredCommands.length;

  useEffect(() => {
    setSelectedIdx(0);
  }, [query, effectiveMode]);

  const executeSelection = (idx: number) => {
    if (effectiveMode === 'files') {
      const target = filteredFiles[idx];
      if (target) {
        onOpenFile(target.relativePath);
        onClose();
      }
      return;
    }
    if (effectiveMode === 'goto') {
      const lineNum = Number.parseInt(cleanQuery, 10);
      if (Number.isFinite(lineNum) && lineNum > 0) {
        onGoToLine(lineNum);
        onClose();
      }
      return;
    }
    const cmd = filteredCommands[idx];
    if (cmd) {
      onClose();
      cmd.run();
    }
  };

  const placeholder =
    effectiveMode === 'files'
      ? 'Quick Open file by name (type > for commands, : for line number)...'
      : effectiveMode === 'goto'
        ? 'Enter line number to jump to...'
        : effectiveMode === 'shortcuts'
          ? 'Filter all IDE & editor keyboard shortcuts...'
          : 'Type a command or action...';

  return (
    <div
      role="dialog"
      aria-label="Command Palette"
      className="anim-modal-backdrop"
      style={{
        position: 'fixed',
        inset: 0,
        background: 'rgba(0, 0, 0, 0.55)',
        display: 'flex',
        alignItems: 'flex-start',
        justifyContent: 'center',
        paddingTop: 56,
        paddingLeft: 16,
        paddingRight: 16,
        zIndex: 80,
      }}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        className="zeor-card anim-modal-panel"
        style={{
          width: '100%',
          maxWidth: 620,
          borderRadius: 'var(--radius-lg)',
          overflow: 'hidden',
          boxShadow: '0 16px 40px rgba(0, 0, 0, 0.55)',
        }}
      >
        <div
          style={{
            padding: '10px 12px',
            borderBottom: '1px solid var(--hairline)',
            background: 'var(--bg-deepest)',
            display: 'flex',
            alignItems: 'center',
            gap: 8,
          }}
        >
          {effectiveMode === 'files' ? (
            <Search size={14} strokeWidth={1.5} color="var(--accent)" />
          ) : effectiveMode === 'goto' ? (
            <Hash size={14} strokeWidth={1.5} color="var(--accent)" />
          ) : effectiveMode === 'shortcuts' ? (
            <Keyboard size={14} strokeWidth={1.5} color="var(--accent)" />
          ) : (
            <Command size={14} strokeWidth={1.5} color="var(--accent)" />
          )}
          <input
            autoFocus
            type="text"
            className="input mono"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                onClose();
              } else if (e.key === 'ArrowDown') {
                e.preventDefault();
                if (itemCount > 0) setSelectedIdx((i) => (i + 1) % itemCount);
              } else if (e.key === 'ArrowUp') {
                e.preventDefault();
                if (itemCount > 0) setSelectedIdx((i) => (i - 1 + itemCount) % itemCount);
              } else if (e.key === 'Enter') {
                e.preventDefault();
                executeSelection(selectedIdx);
              }
            }}
            placeholder={placeholder}
            style={{
              height: 30,
              fontSize: 12.5,
              border: 'none',
              background: 'transparent',
              padding: 0,
              flex: 1,
              outline: 'none',
            }}
          />
          <div style={{ display: 'flex', gap: 4 }}>
            {(
              [
                ['commands', 'Commands'],
                ['files', 'Files'],
                ['goto', 'Line'],
                ['shortcuts', 'Keys'],
              ] as const
            ).map(([k, label]) => (
              <button
                key={k}
                type="button"
                className="bar-btn"
                onClick={() => onSwitchMode(k)}
                style={{
                  height: 24,
                  padding: '0 7px',
                  fontSize: 11,
                  ...(effectiveMode === k
                    ? { background: 'var(--accent-muted)', color: 'var(--accent)' }
                    : {}),
                }}
              >
                {label}
              </button>
            ))}
          </div>
        </div>

        <div style={{ maxHeight: 340, overflowY: 'auto', padding: 6 }}>
          {effectiveMode === 'goto' ? (
            <div style={{ padding: '10px 12px', fontSize: 12, color: 'var(--text-secondary)' }}>
              {cleanQuery && Number.parseInt(cleanQuery, 10) > 0
                ? `Press Enter to jump to line ${Number.parseInt(cleanQuery, 10)}`
                : 'Type a positive line number (for example 42) and press Enter.'}
            </div>
          ) : effectiveMode === 'files' ? (
            filteredFiles.length === 0 ? (
              <div style={{ padding: 14, fontSize: 12, color: 'var(--text-muted)', textAlign: 'center' }}>
                No matching workspace files
              </div>
            ) : (
              filteredFiles.map((file, idx) => {
                const selected = idx === selectedIdx;
                return (
                  <button
                    key={file.relativePath}
                    type="button"
                    onClick={() => executeSelection(idx)}
                    style={{
                      width: '100%',
                      padding: '7px 10px',
                      borderRadius: 'var(--radius-sm)',
                      border: 'none',
                      background: selected ? 'var(--bg-raised)' : 'transparent',
                      display: 'flex',
                      justifyContent: 'space-between',
                      alignItems: 'center',
                      gap: 10,
                      textAlign: 'left',
                    }}
                  >
                    <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                      <FileCode2 size={13} strokeWidth={1.5} color="var(--text-muted)" />
                      <span style={{ fontSize: 12.5, fontWeight: 500, color: 'var(--text-primary)' }}>
                        {file.name}
                      </span>
                      <span className="mono" style={{ fontSize: 11, color: 'var(--text-muted)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                        {file.relativePath}
                      </span>
                    </div>
                  </button>
                );
              })
            )
          ) : filteredCommands.length === 0 ? (
            <div style={{ padding: 14, fontSize: 12, color: 'var(--text-muted)', textAlign: 'center' }}>
              No matching commands
            </div>
          ) : (
            filteredCommands.map((cmd, idx) => {
              const selected = idx === selectedIdx;
              return (
                <button
                  key={cmd.id}
                  type="button"
                  onClick={() => executeSelection(idx)}
                  style={{
                    width: '100%',
                    padding: '7px 10px',
                    borderRadius: 'var(--radius-sm)',
                    border: 'none',
                    background: selected ? 'var(--bg-raised)' : 'transparent',
                    display: 'flex',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    gap: 10,
                    textAlign: 'left',
                  }}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                    <span className="keycap" style={{ fontSize: 10.5 }}>
                      {cmd.category}
                    </span>
                    <span style={{ fontSize: 12.5, color: 'var(--text-primary)' }}>{cmd.label}</span>
                  </div>
                  {cmd.shortcut && (
                    <span className="keycap mono" style={{ fontSize: 11 }}>
                      {cmd.shortcut}
                    </span>
                  )}
                </button>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
}
