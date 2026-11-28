import { useEffect, useState } from 'react';
import {
  Check,
  FolderGit2,
  GitBranch,
  GitCommit,
  GitFork,
  History,
  Loader2,
  Plus,
  RefreshCw,
  RotateCcw,
  Trash2,
  Upload,
  X,
} from 'lucide-react';
import type {
  CheckpointDiffDetail,
  CheckpointRecord,
  GitStatusSnapshot,
} from '../lib/ipc';

interface GitWorkbenchModalProps {
  workspacePath: string;
  gitStatus: GitStatusSnapshot | null;
  checkpoints: CheckpointRecord[];
  initialDiff: CheckpointDiffDetail | null;
  onRefresh: () => Promise<void>;
  onInitGit: () => Promise<void>;
  onCheckoutBranch: (branch: string, create: boolean) => Promise<void>;
  onCommitAndPush: (message: string, push: boolean) => Promise<void>;
  onCreateWorktree: (branch: string) => Promise<string>;
  onRemoveWorktree: (path: string) => Promise<void>;
  onOpenWorktree: (path: string) => Promise<void>;
  onInspectCheckpoint: (checkpointId: string) => Promise<CheckpointDiffDetail>;
  onRollbackCheckpoint: (checkpointId: string) => Promise<void>;
  onClose: () => void;
}

type WorkbenchTab = 'checkpoints' | 'git' | 'worktrees';

export function GitWorkbenchModal({
  workspacePath,
  gitStatus,
  checkpoints,
  initialDiff,
  onRefresh,
  onInitGit,
  onCheckoutBranch,
  onCommitAndPush,
  onCreateWorktree,
  onRemoveWorktree,
  onOpenWorktree,
  onInspectCheckpoint,
  onRollbackCheckpoint,
  onClose,
}: GitWorkbenchModalProps) {
  const [tab, setTab] = useState<WorkbenchTab>(initialDiff ? 'checkpoints' : 'checkpoints');
  const [activeDiff, setActiveDiff] = useState<CheckpointDiffDetail | null>(initialDiff);
  const [branchInput, setBranchInput] = useState('');
  const [commitMsg, setCommitMsg] = useState('');
  const [worktreeBranch, setWorktreeBranch] = useState('');
  const [busy, setBusy] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ text: string; error?: boolean } | null>(null);

  useEffect(() => {
    setActiveDiff(initialDiff);
    if (initialDiff) setTab('checkpoints');
  }, [initialDiff]);

  const runBusy = async (key: string, fn: () => Promise<void>, okText?: string) => {
    setBusy(key);
    setNotice(null);
    try {
      await fn();
      if (okText) setNotice({ text: okText });
    } catch (err) {
      const msg =
        typeof err === 'object' && err !== null && 'message' in err
          ? String((err as { message: string }).message)
          : String(err);
      setNotice({ text: msg, error: true });
    } finally {
      setBusy(null);
    }
  };

  return (
    <div
      role="dialog"
      aria-label="Checkpoints, Git and Worktrees"
      className="anim-modal-backdrop"
      style={{
        position: 'fixed',
        inset: 0,
        background: 'rgba(0, 0, 0, 0.72)',
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        padding: 16,
        zIndex: 60,
      }}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        className="zeor-card anim-modal-panel"
        style={{
          width: '100%',
          maxWidth: 820,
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
          <div style={{ display: 'flex', alignItems: 'center', gap: 10, minWidth: 0 }}>
            <GitBranch size={16} strokeWidth={1.6} color="var(--accent)" />
            <div style={{ minWidth: 0 }}>
              <div className="zeor-display" style={{ fontSize: 15, fontWeight: 500 }}>
                Checkpoints & Git Workflow
              </div>
              <div className="mono" style={{ fontSize: 11.5, color: 'var(--text-muted)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                {gitStatus?.isRepo
                  ? `${gitStatus.branch || 'main'} · ${gitStatus.changedFiles.length} changed · ${checkpoints.length} checkpoints`
                  : `${checkpoints.length} workspace checkpoints · ${workspacePath}`}
              </div>
            </div>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <button
              type="button"
              className="btn btn-sm"
              disabled={busy === 'refresh'}
              onClick={() => void runBusy('refresh', onRefresh)}
            >
              <RefreshCw size={12} className={busy === 'refresh' ? 'anim-spin' : undefined} />
              Refresh
            </button>
            <button
              type="button"
              className="icon-btn"
              aria-label="Close Checkpoints and Git"
              onClick={onClose}
            >
              <X size={15} strokeWidth={1.5} />
            </button>
          </div>
        </div>

        <div
          style={{
            padding: '10px 16px',
            borderBottom: '1px solid var(--hairline)',
            background: 'var(--bg-card)',
            display: 'flex',
            gap: 6,
            flexWrap: 'wrap',
          }}
        >
          <button
            type="button"
            className="bar-btn"
            onClick={() => setTab('checkpoints')}
            style={tab === 'checkpoints' ? { background: 'var(--accent-muted)', color: 'var(--accent)' } : undefined}
          >
            <History size={13} strokeWidth={1.5} />
            Turn Checkpoints ({checkpoints.length})
          </button>
          <button
            type="button"
            className="bar-btn"
            onClick={() => setTab('git')}
            style={tab === 'git' ? { background: 'var(--accent-muted)', color: 'var(--accent)' } : undefined}
          >
            <GitCommit size={13} strokeWidth={1.5} />
            Source Control ({gitStatus?.changedFiles.length ?? 0})
          </button>
          <button
            type="button"
            className="bar-btn"
            onClick={() => setTab('worktrees')}
            style={tab === 'worktrees' ? { background: 'var(--accent-muted)', color: 'var(--accent)' } : undefined}
          >
            <GitFork size={13} strokeWidth={1.5} />
            Worktrees ({gitStatus?.worktrees.length ?? 0})
          </button>
        </div>

        {notice && (
          <div
            style={{
              padding: '8px 16px',
              borderBottom: '1px solid var(--hairline)',
              background: notice.error ? 'rgba(243, 161, 164, 0.08)' : 'var(--bg-deepest)',
              color: notice.error ? '#f3a1a4' : 'var(--positive)',
              fontSize: 12,
              display: 'flex',
              justifyContent: 'space-between',
              alignItems: 'center',
            }}
          >
            <span>{notice.text}</span>
            <button type="button" className="icon-btn" onClick={() => setNotice(null)}>
              <X size={12} />
            </button>
          </div>
        )}

        <div style={{ flex: 1, overflowY: 'auto', padding: 16, display: 'flex', flexDirection: 'column', gap: 12 }}>
          {tab === 'checkpoints' && (
            <>
              {checkpoints.length === 0 ? (
                <div style={{ padding: 24, textAlign: 'center', fontSize: 12.5, color: 'var(--text-muted)' }}>
                  No file-changing checkpoints yet. When Zeor Agent edits files on a turn, an instant pre/post checkpoint appears here with diff & rollback.
                </div>
              ) : (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                  {checkpoints.map((cp) => (
                    <div
                      key={cp.id}
                      style={{
                        padding: 12,
                        borderRadius: 'var(--radius-md)',
                        border: '1px solid',
                        borderColor: activeDiff?.checkpoint.id === cp.id ? 'var(--accent)' : 'var(--hairline)',
                        background: 'var(--bg-deepest)',
                        display: 'flex',
                        flexDirection: 'column',
                        gap: 8,
                      }}
                    >
                      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                        <div style={{ minWidth: 0 }}>
                          <div style={{ fontSize: 13, fontWeight: 500, color: 'var(--text-primary)' }}>
                            {cp.label}
                          </div>
                          <div className="mono" style={{ fontSize: 11, color: 'var(--text-muted)', display: 'flex', gap: 10, flexWrap: 'wrap' }}>
                            <span>{cp.filesChanged.length} files</span>
                            <span style={{ color: '#4ade80' }}>+{cp.totalAdditions}</span>
                            <span style={{ color: '#f3a1a4' }}>-{cp.totalDeletions}</span>
                            {cp.postGitRef && <span>ref attached</span>}
                          </div>
                        </div>
                        <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                          <button
                            type="button"
                            className="btn btn-sm"
                            disabled={busy === cp.id}
                            onClick={() =>
                              void runBusy(cp.id, async () => {
                                const detail = await onInspectCheckpoint(cp.id);
                                setActiveDiff(detail);
                              })
                            }
                          >
                            View Diff
                          </button>
                          <button
                            type="button"
                            className="btn btn-sm"
                            disabled={busy === `rb-${cp.id}`}
                            onClick={() =>
                              void runBusy(
                                `rb-${cp.id}`,
                                async () => {
                                  await onRollbackCheckpoint(cp.id);
                                  setActiveDiff(null);
                                },
                                `Restored workspace to before "${cp.label}"`,
                              )
                            }
                            style={{ color: '#f3a1a4' }}
                          >
                            {busy === `rb-${cp.id}` ? (
                              <Loader2 size={12} className="anim-spin" />
                            ) : (
                              <RotateCcw size={12} strokeWidth={1.6} />
                            )}
                            Restore
                          </button>
                        </div>
                      </div>
                      <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
                        {cp.filesChanged.map((f) => (
                          <span key={f} className="keycap">{f}</span>
                        ))}
                      </div>
                    </div>
                  ))}
                </div>
              )}

              {activeDiff && (
                <div
                  style={{
                    borderRadius: 'var(--radius-md)',
                    border: '1px solid var(--hairline-strong)',
                    background: 'var(--bg-deepest)',
                    overflow: 'hidden',
                  }}
                >
                  <div
                    style={{
                      padding: '8px 12px',
                      borderBottom: '1px solid var(--hairline)',
                      display: 'flex',
                      justifyContent: 'space-between',
                      alignItems: 'center',
                      fontSize: 12,
                    }}
                  >
                    <span className="mono">
                      Checkpoint Diff · {activeDiff.files.length} files
                    </span>
                    <button type="button" className="icon-btn" onClick={() => setActiveDiff(null)}>
                      <X size={12} />
                    </button>
                  </div>
                  <div style={{ maxHeight: 280, overflow: 'auto', padding: 10 }}>
                    {activeDiff.unifiedDiff.split('\n').map((line, i) => {
                      const color = line.startsWith('+') && !line.startsWith('+++')
                        ? '#4ade80'
                        : line.startsWith('-') && !line.startsWith('---')
                          ? '#f3a1a4'
                          : line.startsWith('@@')
                            ? 'var(--accent)'
                            : 'var(--text-secondary)';
                      const bg = line.startsWith('+') && !line.startsWith('+++')
                        ? 'rgba(74, 222, 128, 0.08)'
                        : line.startsWith('-') && !line.startsWith('---')
                          ? 'rgba(243, 161, 164, 0.08)'
                          : 'transparent';
                      return (
                        <div
                          key={i}
                          className="mono"
                          style={{ fontSize: 11, lineHeight: '16px', color, background: bg, whiteSpace: 'pre-wrap', padding: '0 4px' }}
                        >
                          {line || ' '}
                        </div>
                      );
                    })}
                  </div>
                </div>
              )}
            </>
          )}

          {tab === 'git' && (
            <>
              {!gitStatus?.gitAvailable ? (
                <div style={{ padding: 20, borderRadius: 'var(--radius-md)', border: '1px solid var(--hairline)', background: 'var(--bg-deepest)', fontSize: 12.5, color: 'var(--text-secondary)' }}>
                  Git CLI was not detected on this system. Turn Checkpoints & Rollback above run natively without Git, and if you install Git for Windows, branch switching, commits, pushes, and isolated worktrees activate automatically here.
                </div>
              ) : !gitStatus.isRepo ? (
                <div style={{ padding: 20, borderRadius: 'var(--radius-md)', border: '1px solid var(--hairline)', background: 'var(--bg-deepest)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12 }}>
                  <span style={{ fontSize: 12.5, color: 'var(--text-secondary)' }}>
                    This folder is not a Git repository yet.
                  </span>
                  <button
                    type="button"
                    className="btn btn-sm btn-accent"
                    onClick={() => void runBusy('init', onInitGit, 'Initialized Git repository')}
                  >
                    <Plus size={12} />
                    Initialize Git
                  </button>
                </div>
              ) : (
                <>
                  <div className="zeor-form-grid">
                    <div style={{ display: 'flex', gap: 6 }}>
                      <select
                        className="bar-select"
                        aria-label="Active git branch"
                        value={gitStatus.branch}
                        onChange={(e) =>
                          void runBusy('checkout', () => onCheckoutBranch(e.target.value, false), `Switched to ${e.target.value}`)
                        }
                        style={{ flex: 1, height: 32 }}
                      >
                        {gitStatus.branches.map((b) => (
                          <option key={b} value={b}>{b}</option>
                        ))}
                      </select>
                    </div>
                    <div style={{ display: 'flex', gap: 6 }}>
                      <input
                        className="input mono"
                        value={branchInput}
                        onChange={(e) => setBranchInput(e.target.value)}
                        placeholder="New branch name..."
                        style={{ height: 32, fontSize: 12 }}
                      />
                      <button
                        type="button"
                        className="btn btn-sm"
                        disabled={!branchInput.trim()}
                        onClick={() =>
                          void runBusy('new-br', async () => {
                            await onCheckoutBranch(branchInput.trim(), true);
                            setBranchInput('');
                          }, `Created branch ${branchInput.trim()}`)
                        }
                      >
                        <Plus size={12} />
                        Branch
                      </button>
                    </div>
                  </div>

                  <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
                    <input
                      className="input"
                      value={commitMsg}
                      onChange={(e) => setCommitMsg(e.target.value)}
                      placeholder="Commit message (stages all workspace changes)"
                      style={{ height: 32, fontSize: 12, flex: 1 }}
                    />
                    <button
                      type="button"
                      className="btn btn-sm"
                      disabled={!commitMsg.trim() || busy === 'commit'}
                      onClick={() =>
                        void runBusy('commit', async () => {
                          await onCommitAndPush(commitMsg.trim(), false);
                          setCommitMsg('');
                        }, 'Committed changes')
                      }
                    >
                      <Check size={12} />
                      Commit
                    </button>
                    <button
                      type="button"
                      className="btn btn-sm btn-accent"
                      disabled={!commitMsg.trim() || busy === 'push'}
                      onClick={() =>
                        void runBusy('push', async () => {
                          await onCommitAndPush(commitMsg.trim(), true);
                          setCommitMsg('');
                        }, 'Committed and pushed')
                      }
                    >
                      <Upload size={12} />
                      Commit & Push
                    </button>
                  </div>

                  {gitStatus.changedFiles.length > 0 && (
                    <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                      {gitStatus.changedFiles.map((f) => (
                        <span key={f.path} className="keycap">
                          {f.status || 'M'} · {f.path}
                        </span>
                      ))}
                    </div>
                  )}
                </>
              )}
            </>
          )}

          {tab === 'worktrees' && (
            <>
              <div style={{ display: 'flex', gap: 8, alignItems: 'center' }}>
                <input
                  className="input mono"
                  value={worktreeBranch}
                  onChange={(e) => setWorktreeBranch(e.target.value)}
                  placeholder="Isolated branch for new worktree (e.g. feat/auth-flow)"
                  style={{ height: 32, fontSize: 12, flex: 1 }}
                />
                <button
                  type="button"
                  className="btn btn-sm btn-accent"
                  disabled={!gitStatus?.gitAvailable || !gitStatus?.isRepo || !worktreeBranch.trim() || busy === 'wt-add'}
                  onClick={() =>
                    void runBusy('wt-add', async () => {
                      const path = await onCreateWorktree(worktreeBranch.trim());
                      setWorktreeBranch('');
                      await onRefresh();
                      setNotice({ text: `Created worktree at ${path}` });
                    })
                  }
                >
                  <GitFork size={12} />
                  Create Worktree
                </button>
              </div>
              {!gitStatus?.gitAvailable || !gitStatus?.isRepo ? (
                <div style={{ fontSize: 12, color: 'var(--text-muted)' }}>
                  Requires Git CLI inside a Git repository to isolate branches into sibling worktrees.
                </div>
              ) : gitStatus.worktrees.length === 0 ? (
                <div style={{ fontSize: 12, color: 'var(--text-muted)' }}>
                  No additional worktrees active.
                </div>
              ) : (
                gitStatus.worktrees.map((wt) => (
                  <div
                    key={wt.path}
                    style={{
                      padding: 12,
                      borderRadius: 'var(--radius-md)',
                      border: '1px solid var(--hairline)',
                      background: 'var(--bg-deepest)',
                      display: 'flex',
                      justifyContent: 'space-between',
                      alignItems: 'center',
                      gap: 10,
                    }}
                  >
                    <div style={{ minWidth: 0 }}>
                      <div style={{ fontSize: 13, fontWeight: 500, display: 'flex', alignItems: 'center', gap: 6 }}>
                        <span>{wt.branch || 'detached'}</span>
                        {wt.isMain && <span className="keycap">main</span>}
                        {wt.head && <span className="mono" style={{ fontSize: 11, color: 'var(--text-muted)' }}>{wt.head}</span>}
                      </div>
                      <div className="mono" style={{ fontSize: 11, color: 'var(--text-muted)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                        {wt.path}
                      </div>
                    </div>
                    <div style={{ display: 'flex', gap: 6, flexShrink: 0 }}>
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={() => {
                          void onOpenWorktree(wt.path);
                          onClose();
                        }}
                      >
                        <FolderGit2 size={12} />
                        Open
                      </button>
                      {!wt.isMain && (
                        <button
                          type="button"
                          className="icon-btn"
                          aria-label={`Remove worktree ${wt.branch}`}
                          onClick={() =>
                            void runBusy(`rm-${wt.path}`, () => onRemoveWorktree(wt.path), 'Removed worktree')
                          }
                        >
                          <Trash2 size={13} strokeWidth={1.5} />
                        </button>
                      )}
                    </div>
                  </div>
                ))
              )}
            </>
          )}
        </div>
      </div>
    </div>
  );
}
