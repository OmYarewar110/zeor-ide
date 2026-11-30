import { useEffect, useRef, useState } from 'react';
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import '@xterm/xterm/css/xterm.css';
import { Eraser, Plus, TerminalSquare, X } from 'lucide-react';
import { ipc, isTauriRuntime, type ShellProfile } from '../lib/ipc';

interface TerminalTab {
  sessionId: string;
  label: string;
  kind: string;
}

interface TerminalEntry {
  term: Terminal;
  fit: FitAddon;
  wrapperEl: HTMLDivElement;
  opened: boolean;
  exited: boolean;
  lastCols: number;
  lastRows: number;
}

interface TerminalDockProps {
  profiles: ShellProfile[];
  workspacePath: string;
  height: number;
  visible?: boolean;
}

export function TerminalDock({
  profiles,
  workspacePath,
  height,
  visible = true,
}: TerminalDockProps) {
  const [tabs, setTabs] = useState<TerminalTab[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [selectedProfileId, setSelectedProfileId] = useState<string>(
    profiles[0]?.id ?? 'powershell',
  );
  const containerRef = useRef<HTMLDivElement | null>(null);
  const termsRef = useRef<Map<string, TerminalEntry>>(new Map());
  const pendingOutputRef = useRef<Map<string, string[]>>(new Map());
  const writeQueuesRef = useRef<Map<string, Promise<void>>>(new Map());
  const mountedRef = useRef(true);

  useEffect(() => {
    if (profiles.length > 0 && !profiles.some((p) => p.id === selectedProfileId)) {
      setSelectedProfileId(profiles[0].id);
    }
  }, [profiles, selectedProfileId]);

  const enqueueWrite = (sid: string, data: string) => {
    const entry = termsRef.current.get(sid);
    if (!entry || entry.exited) return;
    const prev = writeQueuesRef.current.get(sid) ?? Promise.resolve();
    const next = prev
      .then(() => ipc.writeTerminal(sid, data))
      .catch(() => {});
    writeQueuesRef.current.set(sid, next);
  };

  const disposeAllSessions = () => {
    for (const [sid, entry] of termsRef.current.entries()) {
      if (isTauriRuntime()) {
        void ipc.closeTerminal(sid);
      }
      entry.term.dispose();
      entry.wrapperEl.remove();
    }
    termsRef.current.clear();
    pendingOutputRef.current.clear();
    writeQueuesRef.current.clear();
  };

  const spawnAndAttach = async (profileId: string, isCancelled?: () => boolean) => {
    if (!isTauriRuntime()) return;
    const host = containerRef.current;
    const estCols =
      host && host.clientWidth > 60 ? Math.max(40, Math.floor(host.clientWidth / 7.5)) : 100;
    const estRows =
      host && host.clientHeight > 30 ? Math.max(6, Math.floor(host.clientHeight / 17)) : 14;

    const profile = profiles.find((p) => p.id === profileId) ?? profiles[0];
    const sid = await ipc.spawnTerminal(profile?.id ?? profileId, estCols, estRows);

    if (isCancelled?.() || !mountedRef.current) {
      void ipc.closeTerminal(sid);
      return;
    }

    const wrapperEl = document.createElement('div');
    wrapperEl.style.width = '100%';
    wrapperEl.style.height = '100%';
    wrapperEl.style.display = 'none';

    const isWindows =
      typeof navigator !== 'undefined' && navigator.userAgent.includes('Windows');

    const term = new Terminal({
      cursorBlink: true,
      convertEol: false,
      windowsPty: isWindows ? { backend: 'conpty', buildNumber: 22621 } : undefined,
      fontFamily: "'JetBrains Mono', 'Cascadia Code', 'Consolas', monospace",
      fontSize: 12,
      lineHeight: 1.35,
      theme: {
        background: '#0f0f10',
        foreground: '#ededed',
        cursor: '#4f8ff7',
        selectionBackground: 'rgba(79, 143, 247, 0.25)',
      },
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.onData((data) => {
      enqueueWrite(sid, data);
    });

    termsRef.current.set(sid, {
      term,
      fit,
      wrapperEl,
      opened: false,
      exited: false,
      lastCols: estCols,
      lastRows: estRows,
    });

    setTabs((prev) => [
      ...prev,
      { sessionId: sid, label: profile?.label ?? profileId, kind: profile?.kind ?? 'powershell' },
    ]);
    setActiveId(sid);
  };

  const spawnAndAttachRef = useRef(spawnAndAttach);
  spawnAndAttachRef.current = spawnAndAttach;
  const selectedProfileIdRef = useRef(selectedProfileId);
  selectedProfileIdRef.current = selectedProfileId;

  // Reset shells cleanly whenever workspace changes or component unmounts (StrictMode-safe)
  useEffect(() => {
    mountedRef.current = true;
    if (!isTauriRuntime()) return;
    let cancelled = false;

    disposeAllSessions();
    setTabs([]);
    setActiveId(null);
    void spawnAndAttachRef.current(selectedProfileIdRef.current, () => cancelled);

    return () => {
      cancelled = true;
      mountedRef.current = false;
      disposeAllSessions();
    };
  }, [workspacePath]);

  // Listen to terminal PTY output & exit events cleanly (StrictMode-safe)
  useEffect(() => {
    if (!isTauriRuntime()) return;
    let disposed = false;
    let unlistenOut: (() => void) | undefined;
    let unlistenExit: (() => void) | undefined;

    void ipc
      .onTerminalOutput(({ sessionId, data }) => {
        if (disposed) return;
        let entry = termsRef.current.get(sessionId);
        if (!entry && sessionId === 'zeor-harness') {
          const host = containerRef.current;
          const wrapperEl = document.createElement('div');
          wrapperEl.style.width = '100%';
          wrapperEl.style.height = '100%';
          wrapperEl.style.display = 'none';
          const isWindows =
            typeof navigator !== 'undefined' && navigator.userAgent.includes('Windows');
          const term = new Terminal({
            cursorBlink: false,
            convertEol: true,
            disableStdin: true,
            scrollback: 5000,
            windowsPty: isWindows ? { backend: 'conpty', buildNumber: 22621 } : undefined,
            fontFamily: "'JetBrains Mono', 'Cascadia Code', 'Consolas', monospace",
            fontSize: 12,
            lineHeight: 1.35,
            theme: {
              background: '#0f0f10',
              foreground: '#ededed',
              cursor: '#4f8ff7',
              selectionBackground: 'rgba(79, 143, 247, 0.25)',
            },
          });
          const fit = new FitAddon();
          term.loadAddon(fit);
          if (host) {
            host.appendChild(wrapperEl);
          }
          entry = {
            term,
            fit,
            wrapperEl,
            opened: false,
            exited: false,
            lastCols: 120,
            lastRows: 14,
          };
          termsRef.current.set('zeor-harness', entry);
          setTabs((prev) =>
            prev.some((t) => t.sessionId === 'zeor-harness')
              ? prev
              : [...prev, { sessionId: 'zeor-harness', label: 'Agent Harness', kind: 'harness' }],
          );
          setActiveId('zeor-harness');
        } else if (entry && sessionId === 'zeor-harness') {
          setActiveId((prev) => (prev === 'zeor-harness' ? prev : 'zeor-harness'));
        }
        if (entry && entry.opened) {
          entry.term.write(data);
          entry.term.scrollToBottom();
        } else {
          const buf = pendingOutputRef.current.get(sessionId) ?? [];
          buf.push(data);
          pendingOutputRef.current.set(sessionId, buf);
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlistenOut = fn;
      });

    void ipc
      .onTerminalExit(({ sessionId }) => {
        if (disposed) return;
        const entry = termsRef.current.get(sessionId);
        if (entry) {
          entry.exited = true;
          if (entry.opened) {
            entry.term.writeln('\r\n[process exited]');
          }
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlistenExit = fn;
      });

    return () => {
      disposed = true;
      unlistenOut?.();
      unlistenExit?.();
    };
  }, []);

  // Open terminal ONLY when visible in the DOM with non-zero dimensions, flush buffered output, and sync ConPTY size
  useEffect(() => {
    const host = containerRef.current;
    if (!host || !visible) return;

    for (const [sid, entry] of termsRef.current.entries()) {
      entry.wrapperEl.style.display = sid === activeId ? 'block' : 'none';
    }

    if (!activeId) return;
    const entry = termsRef.current.get(activeId);
    if (!entry) return;

    const ensureOpenedAndFit = () => {
      if (!host.isConnected || host.clientWidth < 40 || host.clientHeight < 24) return;
      if (!entry.opened) {
        if (entry.wrapperEl.parentElement !== host) {
          host.appendChild(entry.wrapperEl);
        }
        entry.wrapperEl.style.display = 'block';
        entry.term.open(entry.wrapperEl);
        entry.opened = true;

        const buffered = pendingOutputRef.current.get(activeId);
        if (buffered && buffered.length > 0) {
          for (const chunk of buffered) {
            entry.term.write(chunk);
          }
          pendingOutputRef.current.delete(activeId);
          entry.term.scrollToBottom();
        }
      }
      entry.fit.fit();
      const cols = Math.max(20, entry.term.cols);
      const rows = Math.max(4, entry.term.rows);
      if (cols !== entry.lastCols || rows !== entry.lastRows) {
        entry.lastCols = cols;
        entry.lastRows = rows;
        if (activeId !== 'zeor-harness') {
          void ipc.resizeTerminal(activeId, cols, rows);
        }
      }
    };

    let rafId: number | null = window.requestAnimationFrame(() => {
      rafId = null;
      ensureOpenedAndFit();
      if (activeId !== 'zeor-harness') {
        entry.term.focus();
      }
    });

    const observer = new ResizeObserver(() => {
      if (rafId !== null) window.cancelAnimationFrame(rafId);
      rafId = window.requestAnimationFrame(() => {
        rafId = null;
        ensureOpenedAndFit();
      });
    });
    observer.observe(host);

    return () => {
      if (rafId !== null) window.cancelAnimationFrame(rafId);
      observer.disconnect();
    };
  }, [activeId, height, visible]);

  const closeTab = async (sid: string) => {
    if (isTauriRuntime()) {
      await ipc.closeTerminal(sid);
    }
    const entry = termsRef.current.get(sid);
    entry?.term.dispose();
    entry?.wrapperEl.remove();
    termsRef.current.delete(sid);
    pendingOutputRef.current.delete(sid);
    writeQueuesRef.current.delete(sid);
    setTabs((prev) => {
      const next = prev.filter((t) => t.sessionId !== sid);
      if (activeId === sid) {
        setActiveId(next[0]?.sessionId ?? null);
      }
      return next;
    });
  };

  return (
    <section
      aria-label="Integrated Terminal"
      aria-hidden={!visible}
      className="anim-panel-bottom"
      style={{
        height,
        minHeight: 120,
        background: 'var(--bg-deepest)',
        borderTop: '1px solid var(--hairline)',
        display: visible ? 'flex' : 'none',
        flexDirection: 'column',
        flexShrink: 0,
      }}
    >
      <div
        style={{
          height: 36,
          padding: '0 10px',
          borderBottom: '1px solid var(--hairline)',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 8,
          flexShrink: 0,
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 2, height: '100%', overflowX: 'auto', minWidth: 0 }}>
          <TerminalSquare size={14} strokeWidth={1.5} color="var(--text-muted)" style={{ marginRight: 6, flexShrink: 0 }} />
          {tabs.map((tab) => {
            const active = tab.sessionId === activeId;
            return (
              <div
                key={tab.sessionId}
                className="anim-block zeor-hover-row"
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: 6,
                  height: '100%',
                  padding: '0 10px',
                  background: active ? 'rgba(237, 237, 237, 0.04)' : 'transparent',
                  borderBottom: active ? '2px solid var(--accent)' : '2px solid transparent',
                  borderRight: '1px solid var(--hairline)',
                  flexShrink: 0,
                }}
              >
                <button
                  type="button"
                  onClick={() => setActiveId(tab.sessionId)}
                  style={{
                    background: 'transparent',
                    border: 'none',
                    padding: 0,
                    fontSize: 12,
                    fontWeight: active ? 500 : 400,
                    color: active ? 'var(--text-primary)' : 'var(--text-secondary)',
                    whiteSpace: 'nowrap',
                  }}
                >
                  {tab.label}
                </button>
                <button
                  type="button"
                  aria-label={`Close ${tab.label}`}
                  onClick={() => void closeTab(tab.sessionId)}
                  style={{
                    background: 'transparent',
                    border: 'none',
                    padding: 2,
                    display: 'inline-flex',
                    color: 'var(--text-muted)',
                  }}
                >
                  <X size={11} strokeWidth={1.5} />
                </button>
              </div>
            );
          })}
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 4, flexShrink: 0 }}>
          {activeId && (
            <button
              type="button"
              className="icon-btn"
              title="Clear terminal"
              aria-label="Clear terminal"
              onClick={() => {
                pendingOutputRef.current.delete(activeId);
                const entry = termsRef.current.get(activeId);
                entry?.term.clear();
                entry?.term.focus();
              }}
            >
              <Eraser size={14} strokeWidth={1.5} />
            </button>
          )}
          <span className="bar-sep" aria-hidden="true" />
          <select
            aria-label="Shell profile"
            className="bar-select"
            value={selectedProfileId}
            onChange={(e) => setSelectedProfileId(e.target.value)}
          >
            {profiles.map((p) => (
              <option key={p.id} value={p.id}>
                {p.label}
              </option>
            ))}
          </select>
          <button
            type="button"
            className="bar-btn"
            aria-label="New Shell"
            title="New Shell"
            onClick={() => void spawnAndAttach(selectedProfileId)}
          >
            <Plus size={14} strokeWidth={1.5} />
            <span className="zeor-compact-label">New Shell</span>
          </button>
        </div>
      </div>

      <div
        style={{
          flex: 1,
          minHeight: 0,
          overflow: 'hidden',
          padding: '6px 8px',
          background: '#0f0f10',
        }}
        onMouseDown={() => {
          if (activeId) {
            termsRef.current.get(activeId)?.term.focus();
          }
        }}
      >
        <div
          ref={containerRef}
          style={{
            width: '100%',
            height: '100%',
            position: 'relative',
          }}
        >
          {!isTauriRuntime() && (
            <div className="mono" style={{ fontSize: 12, color: 'var(--text-muted)', padding: 4 }}>
              Terminal PTY host attaches inside Zeor IDE desktop runtime ({workspacePath}).
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
