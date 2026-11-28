import { useState } from 'react';
import { FolderOpen, FolderPlus, Layers, Settings, Settings2 } from 'lucide-react';
import {
  ipc,
  pickFolderDialog,
  type ProjectTemplate,
  type RecentProject,
} from '../lib/ipc';

interface ProjectHubProps {
  recentProjects: RecentProject[];
  activeProviderLabel: string;
  onOpenProject: (path: string) => Promise<void>;
  onConfigureProviders: () => void;
  onOpenSettings?: () => void;
}

const TEMPLATES: Array<{ id: ProjectTemplate; label: string; desc: string }> = [
  { id: 'empty', label: 'Empty Workspace', desc: 'Clean folder with README.md' },
  { id: 'rust_cargo', label: 'Rust Cargo', desc: 'Cargo.toml and src/main.rs' },
  { id: 'node_ts', label: 'Node + TypeScript', desc: 'package.json and src/index.ts' },
  { id: 'web_static', label: 'Web HTML/CSS/JS', desc: 'index.html, styles.css, app.js' },
];

export function ProjectHub({
  recentProjects,
  activeProviderLabel,
  onOpenProject,
  onConfigureProviders,
  onOpenSettings,
}: ProjectHubProps) {
  const [showNewModal, setShowNewModal] = useState(false);
  const [parentDir, setParentDir] = useState('');
  const [projectName, setProjectName] = useState('');
  const [template, setTemplate] = useState<ProjectTemplate>('rust_cargo');
  const [manualPath, setManualPath] = useState('');
  const [busy, setBusy] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const handleBrowseOpen = async () => {
    setErrorMsg(null);
    const chosen = await pickFolderDialog('Open Project Folder');
    if (chosen) {
      setBusy(true);
      try {
        await onOpenProject(chosen);
      } catch (err) {
        setErrorMsg(String(err));
      } finally {
        setBusy(false);
      }
    }
  };

  const handleManualOpen = async () => {
    if (!manualPath.trim()) return;
    setBusy(true);
    setErrorMsg(null);
    try {
      await onOpenProject(manualPath.trim());
    } catch (err) {
      const msg =
        typeof err === 'object' && err !== null && 'message' in err
          ? String((err as { message: string }).message)
          : String(err);
      setErrorMsg(msg);
    } finally {
      setBusy(false);
    }
  };

  const handleBrowseParent = async () => {
    const chosen = await pickFolderDialog('Select Parent Directory for New Project');
    if (chosen) setParentDir(chosen);
  };

  const handleCreateProject = async () => {
    if (!parentDir.trim() || !projectName.trim()) {
      setErrorMsg('Parent folder and project name are required');
      return;
    }
    setBusy(true);
    setErrorMsg(null);
    try {
      const createdPath = await ipc.createProject(parentDir.trim(), projectName.trim(), template);
      await onOpenProject(createdPath);
    } catch (err) {
      const msg =
        typeof err === 'object' && err !== null && 'message' in err
          ? String((err as { message: string }).message)
          : String(err);
      setErrorMsg(msg);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="zeor-page-shell">
      <div
        className="anim-enter"
        style={{
          maxWidth: 960,
          margin: '0 auto',
          display: 'flex',
          flexDirection: 'column',
          gap: 22,
        }}
      >
        <header className="zeor-header-wrap">
          <div style={{ minWidth: 0, flex: '1 1 260px' }}>
            <h1 className="zeor-h1">Projects</h1>
            <p
              style={{
                margin: '6px 0 0',
                fontSize: 13,
                color: 'var(--text-secondary)',
                overflow: 'hidden',
                textOverflow: 'ellipsis',
                whiteSpace: 'nowrap',
              }}
            >
              Active AI model: <span className="mono">{activeProviderLabel}</span>
            </p>
          </div>
          <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8 }}>
            <button type="button" className="btn" onClick={onConfigureProviders}>
              <Settings2 size={15} strokeWidth={1.5} />
              AI Providers
            </button>
            {onOpenSettings && (
              <button type="button" className="btn" onClick={onOpenSettings}>
                <Settings size={15} strokeWidth={1.5} />
                Settings
              </button>
            )}
            <button type="button" className="btn" onClick={handleBrowseOpen} disabled={busy}>
              <FolderOpen size={15} strokeWidth={1.5} />
              Open Folder
            </button>
            <button
              type="button"
              className="btn btn-primary"
              onClick={() => {
                setErrorMsg(null);
                setShowNewModal(true);
              }}
            >
              <FolderPlus size={15} strokeWidth={1.5} />
              New Project
            </button>
          </div>
        </header>

        <div style={{ display: 'flex', flexWrap: 'wrap', gap: 8 }}>
          <input
            className="input mono"
            style={{ flex: '1 1 240px', minWidth: 0 }}
            value={manualPath}
            onChange={(e) => setManualPath(e.target.value)}
            placeholder="Or paste folder path to open directly"
          />
          <button type="button" className="btn" onClick={handleManualOpen} disabled={busy}>
            Open Path
          </button>
        </div>

        {errorMsg && (
          <div
            style={{
              padding: 12,
              borderRadius: 'var(--radius-md)',
              background: 'var(--negative-muted)',
              border: '1px solid rgba(229, 72, 77, 0.28)',
              color: '#f3a1a4',
              fontSize: 13,
            }}
          >
            {errorMsg}
          </div>
        )}

        <section style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <div style={{ fontSize: 13, color: 'var(--text-secondary)', fontWeight: 500 }}>
            Recent workspaces
          </div>
          {recentProjects.length === 0 ? (
            <div
              style={{
                padding: 28,
                background: 'var(--bg-card)',
                border: '1px solid var(--hairline)',
                borderRadius: 'var(--radius-lg)',
                color: 'var(--text-secondary)',
                fontSize: 13,
              }}
            >
              No recent projects yet. Open an existing folder or create a new project to start coding.
            </div>
          ) : (
            <div
              style={{
                display: 'grid',
                gridTemplateColumns: 'repeat(auto-fill, minmax(280px, 1fr))',
                gap: 12,
              }}
            >
              {recentProjects.map((proj) => (
                <button
                  key={proj.path}
                  type="button"
                  className="zeor-card zeor-hover-row"
                  onClick={() => onOpenProject(proj.path)}
                  style={{
                    padding: 16,
                    textAlign: 'left',
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 8,
                    minWidth: 0,
                  }}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                    <Layers size={15} strokeWidth={1.5} color="var(--accent)" />
                    <span style={{ fontWeight: 500, fontSize: 14 }}>{proj.name}</span>
                  </div>
                  <div
                    className="mono"
                    style={{
                      fontSize: 12,
                      color: 'var(--text-muted)',
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                    }}
                  >
                    {proj.path.replace(/^\\\\\?\\UNC\\/, '\\\\').replace(/^\\\\\?\\/, '')}
                  </div>
                </button>
              ))}
            </div>
          )}
        </section>

        {showNewModal && (
          <div
            role="dialog"
            aria-label="Create New Project"
            style={{
              position: 'fixed',
              inset: 0,
              background: 'rgba(0, 0, 0, 0.65)',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              padding: 24,
              zIndex: 40,
            }}
          >
            <div
              className="anim-enter"
              style={{
                width: '100%',
                maxWidth: 480,
                background: 'var(--bg-card)',
                border: '1px solid var(--hairline-strong)',
                borderRadius: 'var(--radius-xl)',
                padding: 24,
                display: 'flex',
                flexDirection: 'column',
                gap: 16,
              }}
            >
              <h2 style={{ margin: 0, fontSize: 18, fontWeight: 500 }}>Create New Project</h2>

              <label style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                <span style={{ fontSize: 12, color: 'var(--text-secondary)' }}>Project name</span>
                <input
                  className="input"
                  value={projectName}
                  onChange={(e) => setProjectName(e.target.value)}
                  placeholder="my-zeor-app"
                />
              </label>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                <span style={{ fontSize: 12, color: 'var(--text-secondary)' }}>Location</span>
                <div style={{ display: 'flex', gap: 8 }}>
                  <input
                    className="input mono"
                    value={parentDir}
                    onChange={(e) => setParentDir(e.target.value)}
                    placeholder="C:\Users\..."
                  />
                  <button type="button" className="btn" onClick={handleBrowseParent}>
                    Browse
                  </button>
                </div>
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                <span style={{ fontSize: 12, color: 'var(--text-secondary)' }}>Template</span>
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
                  {TEMPLATES.map((t) => (
                    <button
                      key={t.id}
                      type="button"
                      onClick={() => setTemplate(t.id)}
                      style={{
                        padding: 10,
                        borderRadius: 'var(--radius-md)',
                        border: '1px solid',
                        borderColor: template === t.id ? 'var(--accent)' : 'var(--hairline)',
                        background: template === t.id ? 'var(--accent-muted)' : 'var(--bg-raised)',
                        textAlign: 'left',
                      }}
                    >
                      <div style={{ fontSize: 13, fontWeight: 500 }}>{t.label}</div>
                      <div style={{ fontSize: 11, color: 'var(--text-muted)' }}>{t.desc}</div>
                    </button>
                  ))}
                </div>
              </div>

              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 8, marginTop: 4 }}>
                <button type="button" className="btn" onClick={() => setShowNewModal(false)}>
                  Cancel
                </button>
                <button
                  type="button"
                  className="btn btn-accent"
                  onClick={handleCreateProject}
                  disabled={busy}
                >
                  {busy ? 'Creating...' : 'Create & Open'}
                </button>
              </div>
            </div>
          </div>
        )}
      </div>
    </div>
  );
}
