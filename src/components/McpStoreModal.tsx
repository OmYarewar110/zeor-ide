import { useMemo, useState } from 'react';
import {
  Blocks,
  Camera,
  Check,
  ChevronDown,
  ChevronRight,
  Cpu,
  Download,
  ExternalLink,
  Eye,
  Globe,
  Loader2,
  Pencil,
  Plug,
  Plus,
  RefreshCw,
  Search,
  Server,
  Sparkles,
  Star,
  Trash2,
  Wrench,
  X,
} from 'lucide-react';
import type {
  AgentPluginRecord,
  EvolveSnapshot,
  InstalledDiskSkill,
  McpRegistrySnapshot,
  McpServerRecord,
  McpTransport,
  VisionConfig,
  VisionSnapshot,
} from '../lib/ipc';

interface McpStoreModalProps {
  registry: McpRegistrySnapshot;
  diskSkills?: InstalledDiskSkill[];
  evolveSnapshot?: EvolveSnapshot | null;
  visionSnapshot?: VisionSnapshot | null;
  onClose: () => void;
  onRefreshGithub?: (query?: string) => Promise<void>;
  onRefreshDiskSkills?: () => Promise<void>;
  onRefreshEvolve?: () => Promise<void>;
  onRefreshVision?: () => Promise<void>;
  onUpdateVisionConfig?: (cfg: VisionConfig) => Promise<void>;
  onPrepareVisionModel?: () => Promise<void>;
  onCaptureScreenVision?: (target: string, note?: string) => Promise<void>;
  onCaptureWebsiteVision?: (url: string, note?: string) => Promise<void>;
  onAnalyzeScreenshot?: (ssIdOrPath: string, mode?: string) => Promise<void>;
  onCompareLatestScreenshots?: () => Promise<void>;
  onDeleteScreenshotEntry?: (id: string) => Promise<void>;
  onInstallCatalogItem: (catalogId: string) => Promise<void>;
  onSaveServer: (server: McpServerRecord) => Promise<void>;
  onToggleServer: (id: string, enabled: boolean) => Promise<void>;
  onDeleteServer: (id: string) => Promise<void>;
  onConnectServer: (id: string) => Promise<void>;
  onSavePlugin: (plugin: AgentPluginRecord) => Promise<void>;
  onSaveWorkspaceSkill?: (name: string, description: string, body: string) => Promise<void>;
  onTogglePlugin: (id: string, enabled: boolean) => Promise<void>;
  onDeletePlugin: (id: string) => Promise<void>;
  onToggleDiskSkill?: (path: string, enabled: boolean) => Promise<void>;
  onDeleteDiskSkill?: (path: string) => Promise<void>;
  onToggleEvolveSkill?: (idOrName: string, enabled: boolean) => Promise<void>;
  onDeleteEvolveSkill?: (idOrName: string) => Promise<void>;
  onDeleteCustomTool?: (name: string) => Promise<void>;
  onDeleteHarnessPattern?: (id: string) => Promise<void>;
}

type ModalTab = 'skills' | 'vectors' | 'vision' | 'store' | 'mcp';
type StoreKindFilter = 'all' | 'mcp' | 'plugin';

export function McpStoreModal({
  registry,
  diskSkills = [],
  evolveSnapshot = null,
  visionSnapshot = null,
  onClose,
  onRefreshGithub,
  onRefreshDiskSkills,
  onRefreshEvolve,
  onRefreshVision,
  onUpdateVisionConfig,
  onPrepareVisionModel,
  onCaptureScreenVision,
  onCaptureWebsiteVision,
  onAnalyzeScreenshot,
  onCompareLatestScreenshots,
  onDeleteScreenshotEntry,
  onInstallCatalogItem,
  onSaveServer,
  onToggleServer,
  onDeleteServer,
  onConnectServer,
  onSavePlugin,
  onSaveWorkspaceSkill,
  onTogglePlugin,
  onDeletePlugin,
  onToggleDiskSkill,
  onDeleteDiskSkill,
  onToggleEvolveSkill,
  onDeleteEvolveSkill,
  onDeleteCustomTool,
  onDeleteHarnessPattern,
}: McpStoreModalProps) {
  const [tab, setTab] = useState<ModalTab>('skills');
  const [query, setQuery] = useState('');
  const [skillFilter, setSkillFilter] = useState('');
  const [ssRoleFilter, setSsRoleFilter] = useState<'all' | 'new' | 'old' | 'combined' | 'user_ss'>('all');
  const [webSsUrl, setWebSsUrl] = useState('http://localhost:5173');
  const [draftVisionCfg, setDraftVisionCfg] = useState<VisionConfig | null>(null);
  const [kindFilter, setKindFilter] = useState<StoreKindFilter>('all');
  const [busyId, setBusyId] = useState<string | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [statusIsError, setStatusIsError] = useState(false);
  const [expandedSkills, setExpandedSkills] = useState<Record<string, boolean>>({});

  // Custom / edit MCP Server form state
  const [showServerForm, setShowServerForm] = useState(false);
  const [srvId, setSrvId] = useState('');
  const [srvName, setSrvName] = useState('');
  const [srvDesc, setSrvDesc] = useState('');
  const [srvTransport, setSrvTransport] = useState<McpTransport>('stdio');
  const [srvCommand, setSrvCommand] = useState('npx');
  const [srvArgs, setSrvArgs] = useState('-y @upstash/context7-mcp');
  const [srvUrl, setSrvUrl] = useState('');
  const [srvEnvText, setSrvEnvText] = useState('');

  // Create Skill form state
  const [showSkillForm, setShowSkillForm] = useState(false);
  const [skName, setSkName] = useState('');
  const [skCategory, setSkCategory] = useState('Engineering');
  const [skDesc, setSkDesc] = useState('');
  const [skInstructions, setSkInstructions] = useState('');

  const filteredCatalog = useMemo(() => {
    const q = query.trim().toLowerCase();
    return registry.catalog.filter((item) => {
      if (kindFilter !== 'all' && item.kind !== kindFilter) return false;
      return (
        !q ||
        item.name.toLowerCase().includes(q) ||
        item.category.toLowerCase().includes(q) ||
        item.author.toLowerCase().includes(q) ||
        item.description.toLowerCase().includes(q)
      );
    });
  }, [registry.catalog, query, kindFilter]);

  const filteredDiskSkills = useMemo(() => {
    const q = skillFilter.trim().toLowerCase();
    return diskSkills.filter(
      (s) =>
        !q ||
        s.name.toLowerCase().includes(q) ||
        s.description.toLowerCase().includes(q) ||
        s.source.toLowerCase().includes(q),
    );
  }, [diskSkills, skillFilter]);

  const filteredRegistrySkills = useMemo(() => {
    const q = skillFilter.trim().toLowerCase();
    return registry.plugins.filter(
      (p) =>
        !q ||
        p.name.toLowerCase().includes(q) ||
        p.description.toLowerCase().includes(q) ||
        p.category.toLowerCase().includes(q),
    );
  }, [registry.plugins, skillFilter]);

  const totalInstalledSkills = diskSkills.length + registry.plugins.length;
  const activeSkillsCount =
    diskSkills.filter((s) => s.enabled).length +
    registry.plugins.filter((p) => p.enabled).length;
  const activeServerCount = registry.servers.filter((s) => s.enabled).length;
  const totalVectorEntries =
    (evolveSnapshot?.skills.length ?? 0) +
    (evolveSnapshot?.custom_tools.length ?? 0) +
    (evolveSnapshot?.harness_patterns.length ?? 0);

  const runAction = async (id: string, fn: () => Promise<void>, okText?: string) => {
    setBusyId(id);
    setStatusMsg(null);
    setStatusIsError(false);
    try {
      await fn();
      if (okText) {
        setStatusMsg(okText);
        setStatusIsError(false);
      }
    } catch (err) {
      const msg =
        typeof err === 'object' && err !== null && 'message' in err
          ? String((err as { message: string }).message)
          : String(err);
      setStatusMsg(msg);
      setStatusIsError(true);
    } finally {
      setBusyId(null);
    }
  };

  const openEditServer = (srv: McpServerRecord) => {
    setSrvId(srv.id);
    setSrvName(srv.name);
    setSrvDesc(srv.description);
    setSrvTransport(srv.transport);
    setSrvCommand(srv.command);
    setSrvArgs(srv.args.join(' '));
    setSrvUrl(srv.url);
    setSrvEnvText(
      Object.entries(srv.env)
        .map(([k, v]) => `${k}=${v}`)
        .join('\n'),
    );
    setShowServerForm(true);
    setTab('mcp');
  };

  const handleSaveServerForm = async () => {
    if (!srvName.trim()) return;
    const env: Record<string, string> = {};
    for (const line of srvEnvText.split('\n')) {
      const idx = line.indexOf('=');
      if (idx > 0) {
        const k = line.slice(0, idx).trim();
        const v = line.slice(idx + 1).trim();
        if (k) env[k] = v;
      }
    }
    const existing = registry.servers.find((s) => s.id === srvId);
    await runAction(
      'save-server',
      () =>
        onSaveServer({
          id: srvId,
          name: srvName.trim(),
          description: srvDesc.trim() || 'Custom MCP server',
          transport: srvTransport,
          command: srvCommand.trim(),
          args: srvArgs.trim() ? srvArgs.trim().split(/\s+/) : [],
          env,
          url: srvUrl.trim(),
          enabled: existing ? existing.enabled : true,
          tools: existing?.tools ?? [],
          lastError: null,
        }),
      `Saved MCP server ${srvName.trim()}`,
    );
    setShowServerForm(false);
    setSrvId('');
    setSrvName('');
    setSrvDesc('');
  };

  const handleSaveSkillForm = async () => {
    if (!skName.trim() || !skInstructions.trim()) return;
    await runAction(
      'save-skill',
      async () => {
        if (onSaveWorkspaceSkill) {
          await onSaveWorkspaceSkill(
            skName.trim(),
            skDesc.trim() || 'Custom agent skill',
            skInstructions.trim(),
          );
        } else {
          await onSavePlugin({
            id: '',
            name: skName.trim(),
            category: skCategory.trim() || 'Custom',
            description: skDesc.trim() || 'Custom agent skill',
            author: 'User',
            enabled: true,
            instructions: skInstructions.trim(),
          });
        }
      },
      `Saved skill ${skName.trim()}`,
    );
    setShowSkillForm(false);
    setSkName('');
    setSkDesc('');
    setSkInstructions('');
  };

  return (
    <div
      role="dialog"
      aria-label="Skill and MCP Manager"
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
        {/* Modal Header */}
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
            <Blocks size={16} strokeWidth={1.5} color="var(--accent)" />
            <div style={{ minWidth: 0 }}>
              <div className="zeor-display" style={{ fontSize: 15, fontWeight: 500 }}>
                Skill & MCP Manager
              </div>
              <div style={{ fontSize: 12, color: 'var(--text-muted)' }}>
                {activeSkillsCount} active skills ({totalInstalledSkills} installed) · {activeServerCount} active MCP
              </div>
            </div>
          </div>
          <button
            type="button"
            className="icon-btn"
            aria-label="Close Skill and MCP Manager"
            onClick={onClose}
          >
            <X size={15} strokeWidth={1.5} />
          </button>
        </div>

        {/* Navigation Tabs + Search */}
        <div
          style={{
            padding: '10px 16px',
            borderBottom: '1px solid var(--hairline)',
            display: 'flex',
            justifyContent: 'space-between',
            alignItems: 'center',
            flexWrap: 'wrap',
            gap: 8,
            background: 'var(--bg-card)',
          }}
        >
          <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap' }}>
            <button
              type="button"
              className="bar-btn"
              onClick={() => setTab('skills')}
              style={tab === 'skills' ? { background: 'var(--accent-muted)', color: 'var(--accent)' } : undefined}
            >
              <Sparkles size={13} strokeWidth={1.5} />
              Installed Skills ({totalInstalledSkills})
            </button>
            <button
              type="button"
              className="bar-btn"
              onClick={() => setTab('vectors')}
              style={tab === 'vectors' ? { background: 'var(--accent-muted)', color: 'var(--accent)' } : undefined}
            >
              <Cpu size={13} strokeWidth={1.5} />
              AI Vectors & Tools ({totalVectorEntries})
            </button>
            <button
              type="button"
              className="bar-btn"
              onClick={() => {
                setTab('vision');
                if (visionSnapshot && !draftVisionCfg) {
                  setDraftVisionCfg(visionSnapshot.config);
                }
              }}
              style={tab === 'vision' ? { background: 'var(--accent-muted)', color: 'var(--accent)' } : undefined}
            >
              <Eye size={13} strokeWidth={1.5} />
              Vision & SS RAG ({visionSnapshot?.counts.total ?? 0})
            </button>
            <button
              type="button"
              className="bar-btn"
              onClick={() => setTab('store')}
              style={tab === 'store' ? { background: 'var(--accent-muted)', color: 'var(--accent)' } : undefined}
            >
              <Download size={13} strokeWidth={1.5} />
              Marketplace ({registry.catalog.length})
            </button>
            <button
              type="button"
              className="bar-btn"
              onClick={() => setTab('mcp')}
              style={tab === 'mcp' ? { background: 'var(--accent-muted)', color: 'var(--accent)' } : undefined}
            >
              <Plug size={13} strokeWidth={1.5} />
              MCP Servers ({registry.servers.length})
            </button>
          </div>

          {tab === 'skills' && (
            <div style={{ display: 'flex', alignItems: 'center', gap: 6, flex: '1 1 200px', justifyContent: 'flex-end' }}>
              <div style={{ position: 'relative', flex: '1 1 150px', maxWidth: 210 }}>
                <Search
                  size={12}
                  strokeWidth={1.5}
                  color="var(--text-muted)"
                  style={{ position: 'absolute', left: 9, top: 9 }}
                />
                <input
                  type="text"
                  className="input"
                  value={skillFilter}
                  onChange={(e) => setSkillFilter(e.target.value)}
                  placeholder="Filter installed skills..."
                  style={{ height: 30, fontSize: 12, paddingLeft: 28 }}
                />
              </div>
              {onRefreshDiskSkills && (
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={busyId === 'refresh-skills'}
                  onClick={() => void runAction('refresh-skills', onRefreshDiskSkills)}
                >
                  <RefreshCw size={12} className={busyId === 'refresh-skills' ? 'anim-spin' : undefined} />
                  Scan
                </button>
              )}
            </div>
          )}

          {tab === 'store' && (
            <div style={{ display: 'flex', alignItems: 'center', gap: 6, flex: '1 1 260px', justifyContent: 'flex-end', flexWrap: 'wrap' }}>
              <div style={{ display: 'flex', gap: 2 }}>
                {(['all', 'plugin', 'mcp'] as const).map((kind) => (
                  <button
                    key={kind}
                    type="button"
                    className="bar-btn"
                    onClick={() => setKindFilter(kind)}
                    style={{
                      height: 28,
                      padding: '0 8px',
                      fontSize: 11.5,
                      ...(kindFilter === kind
                        ? { background: 'var(--accent-muted)', color: 'var(--accent)' }
                        : {}),
                    }}
                  >
                    {kind === 'all' ? 'All' : kind === 'mcp' ? 'MCP' : 'Skills'}
                  </button>
                ))}
              </div>
              <div style={{ position: 'relative', flex: '1 1 150px', maxWidth: 210 }}>
                <Search
                  size={12}
                  strokeWidth={1.5}
                  color="var(--text-muted)"
                  style={{ position: 'absolute', left: 9, top: 9 }}
                />
                <input
                  type="text"
                  className="input"
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter' && onRefreshGithub) {
                      void runAction(
                        'github-sync',
                        () => onRefreshGithub(query),
                        'Synced Skill & MCP Marketplace registries',
                      );
                    }
                  }}
                  placeholder="Search registries..."
                  style={{ height: 30, fontSize: 12, paddingLeft: 28 }}
                />
              </div>
              {onRefreshGithub && (
                <button
                  type="button"
                  className="btn btn-sm"
                  disabled={busyId === 'github-sync'}
                  onClick={() =>
                    void runAction(
                      'github-sync',
                      () => onRefreshGithub(query),
                      'Synced MCP Registry, Open Skills & GitHub Trending',
                    )
                  }
                >
                  <RefreshCw size={12} className={busyId === 'github-sync' ? 'anim-spin' : undefined} />
                  {busyId === 'github-sync'
                    ? 'Syncing...'
                    : query.trim()
                      ? 'Search Online'
                      : 'Sync Marketplaces'}
                </button>
              )}
            </div>
          )}
        </div>

        {statusMsg && (
          <div
            style={{
              padding: '8px 16px',
              borderBottom: '1px solid var(--hairline)',
              background: statusIsError ? 'rgba(243, 161, 164, 0.08)' : 'var(--bg-deepest)',
              fontSize: 12,
              lineHeight: '17px',
              color: statusIsError ? '#f3a1a4' : 'var(--text-secondary)',
              display: 'flex',
              alignItems: 'flex-start',
              justifyContent: 'space-between',
              gap: 10,
              flexShrink: 0,
            }}
          >
            <span style={{ maxHeight: 68, overflowY: 'auto', wordBreak: 'break-word' }}>
              {statusMsg}
            </span>
            <button
              type="button"
              className="icon-btn"
              aria-label="Dismiss status message"
              onClick={() => setStatusMsg(null)}
              style={{ width: 22, height: 22, flexShrink: 0 }}
            >
              <X size={12} strokeWidth={1.5} />
            </button>
          </div>
        )}

        {/* Modal Body */}
        <div style={{ flex: 1, overflowY: 'auto', padding: 16, display: 'flex', flexDirection: 'column', gap: 12 }}>
          {tab === 'skills' && (
            <>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                <span style={{ fontSize: 12.5, color: 'var(--text-secondary)' }}>
                  All AI-installed workspace skills (`.agents/skills`, `.claude/skills`, `.zeor/rules`), global skills, and marketplace skills
                </span>
                <button
                  type="button"
                  className="btn btn-sm btn-accent"
                  onClick={() => {
                    setSkName('');
                    setSkCategory('Engineering');
                    setSkDesc('');
                    setSkInstructions('');
                    setShowSkillForm((v) => !v);
                  }}
                >
                  <Plus size={12} strokeWidth={1.6} />
                  Create Skill
                </button>
              </div>

              {showSkillForm && (
                <div
                  style={{
                    padding: 12,
                    borderRadius: 'var(--radius-md)',
                    border: '1px solid var(--hairline-strong)',
                    background: 'var(--bg-deepest)',
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 10,
                  }}
                >
                  <div className="zeor-form-grid">
                    <input
                      className="input"
                      value={skName}
                      onChange={(e) => setSkName(e.target.value)}
                      placeholder="Skill name (e.g. React Perf Audit)"
                      style={{ height: 32, fontSize: 12 }}
                    />
                    <input
                      className="input"
                      value={skCategory}
                      onChange={(e) => setSkCategory(e.target.value)}
                      placeholder="Category"
                      style={{ height: 32, fontSize: 12 }}
                    />
                  </div>
                  <input
                    className="input"
                    value={skDesc}
                    onChange={(e) => setSkDesc(e.target.value)}
                    placeholder="Short description / trigger"
                    style={{ height: 32, fontSize: 12 }}
                  />
                  <textarea
                    className="input"
                    rows={4}
                    value={skInstructions}
                    onChange={(e) => setSkInstructions(e.target.value)}
                    placeholder="SKILL.md rules & instructions for Zeor Agent"
                    style={{ height: 'auto', padding: '8px 10px', fontSize: 12 }}
                  />
                  <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 6 }}>
                    <button type="button" className="btn btn-sm" onClick={() => setShowSkillForm(false)}>
                      Cancel
                    </button>
                    <button
                      type="button"
                      className="btn btn-sm btn-accent"
                      onClick={() => void handleSaveSkillForm()}
                    >
                      Save Skill
                    </button>
                  </div>
                </div>
              )}

              {filteredDiskSkills.length === 0 && filteredRegistrySkills.length === 0 ? (
                <div style={{ padding: 24, textAlign: 'center', fontSize: 12.5, color: 'var(--text-muted)' }}>
                  No skills installed yet. Install community skills from the Marketplace tab or create a workspace skill.
                </div>
              ) : (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                  {filteredDiskSkills.map((sk) => {
                    const expanded = !!expandedSkills[sk.id];
                    return (
                      <div
                        key={sk.id}
                        style={{
                          padding: 12,
                          borderRadius: 'var(--radius-md)',
                          border: '1px solid var(--hairline)',
                          background: 'var(--bg-deepest)',
                          display: 'flex',
                          flexDirection: 'column',
                          gap: 6,
                        }}
                      >
                        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                          <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                            <span style={{ fontWeight: 500, fontSize: 13 }}>{sk.name}</span>
                            <span className="keycap">{sk.source}</span>
                          </div>
                          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                            <button
                              type="button"
                              className="btn btn-sm"
                              onClick={() =>
                                setExpandedSkills((prev) => ({ ...prev, [sk.id]: !prev[sk.id] }))
                              }
                            >
                              {expanded ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
                              SKILL.md
                            </button>
                            {onToggleDiskSkill && (
                              <button
                                type="button"
                                className="btn btn-sm"
                                disabled={busyId === sk.id}
                                onClick={() =>
                                  void runAction(sk.id, () => onToggleDiskSkill(sk.path, !sk.enabled))
                                }
                                style={{ color: sk.enabled ? 'var(--positive)' : 'var(--text-muted)' }}
                              >
                                {sk.enabled ? 'Enabled' : 'Disabled'}
                              </button>
                            )}
                            {onDeleteDiskSkill && (
                              <button
                                type="button"
                                className="icon-btn"
                                title={`Delete ${sk.name}`}
                                aria-label={`Delete skill ${sk.name}`}
                                disabled={busyId === `del-${sk.id}`}
                                onClick={() =>
                                  void runAction(
                                    `del-${sk.id}`,
                                    () => onDeleteDiskSkill(sk.path),
                                    `Deleted skill ${sk.name}`,
                                  )
                                }
                              >
                                <Trash2 size={13} strokeWidth={1.5} color="#f3a1a4" />
                              </button>
                            )}
                          </div>
                        </div>
                        <div style={{ fontSize: 12, color: 'var(--text-secondary)' }}>{sk.description}</div>
                        <div className="mono" style={{ fontSize: 10.5, color: 'var(--text-muted)', wordBreak: 'break-all' }}>
                          {sk.path}
                        </div>
                        {expanded && (
                          <pre
                            className="mono"
                            style={{
                              margin: '4px 0 0',
                              padding: 10,
                              borderRadius: 'var(--radius-sm)',
                              background: 'var(--bg-card)',
                              border: '1px solid var(--hairline)',
                              fontSize: 11,
                              lineHeight: '16px',
                              maxHeight: 200,
                              overflow: 'auto',
                              whiteSpace: 'pre-wrap',
                              color: 'var(--text-secondary)',
                            }}
                          >
                            {sk.body}
                          </pre>
                        )}
                      </div>
                    );
                  })}

                  {filteredRegistrySkills.map((plg) => {
                    const expanded = !!expandedSkills[plg.id];
                    return (
                      <div
                        key={plg.id}
                        style={{
                          padding: 12,
                          borderRadius: 'var(--radius-md)',
                          border: '1px solid var(--hairline)',
                          background: 'var(--bg-deepest)',
                          display: 'flex',
                          flexDirection: 'column',
                          gap: 6,
                        }}
                      >
                        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                          <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                            <span style={{ fontWeight: 500, fontSize: 13 }}>{plg.name}</span>
                            <span className="keycap">{plg.category}</span>
                            <span className="keycap">{plg.author}</span>
                          </div>
                          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                            <button
                              type="button"
                              className="btn btn-sm"
                              onClick={() =>
                                setExpandedSkills((prev) => ({ ...prev, [plg.id]: !prev[plg.id] }))
                              }
                            >
                              {expanded ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
                              Rules
                            </button>
                            <button
                              type="button"
                              className="btn btn-sm"
                              onClick={() => void onTogglePlugin(plg.id, !plg.enabled)}
                              style={{ color: plg.enabled ? 'var(--positive)' : 'var(--text-muted)' }}
                            >
                              {plg.enabled ? 'Enabled' : 'Disabled'}
                            </button>
                            <button
                              type="button"
                              className="icon-btn"
                              title={`Delete ${plg.name}`}
                              aria-label={`Delete ${plg.name}`}
                              onClick={() =>
                                void runAction(
                                  `del-${plg.id}`,
                                  () => onDeletePlugin(plg.id),
                                  `Removed skill ${plg.name}`,
                                )
                              }
                            >
                              <Trash2 size={13} strokeWidth={1.5} color="#f3a1a4" />
                            </button>
                          </div>
                        </div>
                        <div style={{ fontSize: 12, color: 'var(--text-secondary)' }}>{plg.description}</div>
                        {expanded && (
                          <div className="mono" style={{ fontSize: 11, color: 'var(--text-muted)', whiteSpace: 'pre-wrap' }}>
                            {plg.instructions}
                          </div>
                        )}
                      </div>
                    );
                  })}
                </div>
              )}
            </>
          )}

          {tab === 'vectors' && (
            <>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
                <div style={{ fontSize: 12.5, color: 'var(--text-secondary)' }}>
                  Separated RAG stores (`skills_vector.json`, `tools_vector.json`, `harness_vector.json`) keeping context lean while evolving over time.
                </div>
                {onRefreshEvolve && (
                  <button
                    type="button"
                    className="btn btn-sm"
                    disabled={busyId === 'refresh-evolve'}
                    onClick={() => void runAction('refresh-evolve', onRefreshEvolve)}
                  >
                    <RefreshCw size={12} className={busyId === 'refresh-evolve' ? 'anim-spin' : undefined} />
                    Refresh Vectors
                  </button>
                )}
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                <div style={{ fontSize: 12, fontWeight: 500, color: 'var(--text-primary)', display: 'flex', alignItems: 'center', gap: 6 }}>
                  <Sparkles size={13} strokeWidth={1.5} color="var(--accent)" />
                  1. Skill Memory Vector ({evolveSnapshot?.skills.length ?? 0})
                </div>
                {!evolveSnapshot || evolveSnapshot.skills.length === 0 ? (
                  <div style={{ padding: 12, fontSize: 12, color: 'var(--text-muted)', border: '1px solid var(--hairline)', borderRadius: 'var(--radius-md)' }}>
                    No skills indexed yet. Open a project or complete multi-step tasks so Zeor Agent evolves reusable workflow skills here.
                  </div>
                ) : (
                  evolveSnapshot.skills.map((sk) => (
                    <div
                      key={sk.id}
                      style={{
                        padding: 12,
                        borderRadius: 'var(--radius-md)',
                        border: '1px solid var(--hairline)',
                        background: 'var(--bg-deepest)',
                        display: 'flex',
                        flexDirection: 'column',
                        gap: 6,
                      }}
                    >
                      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                        <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                          <span style={{ fontWeight: 500, fontSize: 13 }}>{sk.name}</span>
                          <span className="keycap">{sk.origin}</span>
                          <span className="mono" style={{ fontSize: 11, color: 'var(--text-muted)' }}>
                            {sk.usage_count} uses · {sk.success_count} ok
                          </span>
                        </div>
                        <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                          {onToggleEvolveSkill && (
                            <button
                              type="button"
                              className="btn btn-sm"
                              onClick={() => void runAction(`vec-sk-${sk.id}`, () => onToggleEvolveSkill(sk.id, !sk.enabled))}
                              style={{ color: sk.enabled ? 'var(--positive)' : 'var(--text-muted)' }}
                            >
                              {sk.enabled ? 'Enabled' : 'Disabled'}
                            </button>
                          )}
                          {onDeleteEvolveSkill && (
                            <button
                              type="button"
                              className="icon-btn"
                              aria-label={`Delete vector skill ${sk.name}`}
                              onClick={() => void runAction(`del-vec-sk-${sk.id}`, () => onDeleteEvolveSkill(sk.id))}
                            >
                              <Trash2 size={13} strokeWidth={1.5} />
                            </button>
                          )}
                        </div>
                      </div>
                      <div style={{ fontSize: 12, color: 'var(--text-secondary)' }}>{sk.description}</div>
                    </div>
                  ))
                )}
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                <div style={{ fontSize: 12, fontWeight: 500, color: 'var(--text-primary)', display: 'flex', alignItems: 'center', gap: 6 }}>
                  <Wrench size={13} strokeWidth={1.5} color="var(--accent)" />
                  2. Tool Memory Vector — AI-Forged Custom Tools ({evolveSnapshot?.custom_tools.length ?? 0})
                </div>
                {!evolveSnapshot || evolveSnapshot.custom_tools.length === 0 ? (
                  <div style={{ padding: 12, fontSize: 12, color: 'var(--text-muted)', border: '1px solid var(--hairline)', borderRadius: 'var(--radius-md)' }}>
                    No custom AI-forged tools yet. Zeor Agent can forge reusable `custom__*` PowerShell or Python tools dynamically via `manage_custom_tools`.
                  </div>
                ) : (
                  evolveSnapshot.custom_tools.map((tl) => (
                    <div
                      key={tl.id}
                      style={{
                        padding: 12,
                        borderRadius: 'var(--radius-md)',
                        border: '1px solid var(--hairline)',
                        background: 'var(--bg-deepest)',
                        display: 'flex',
                        flexDirection: 'column',
                        gap: 6,
                      }}
                    >
                      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                          <span className="mono" style={{ fontWeight: 500, fontSize: 12.5 }}>{tl.name}</span>
                          <span className="keycap">{tl.runner_lang}</span>
                          <span className="mono" style={{ fontSize: 11, color: 'var(--text-muted)' }}>
                            {tl.success_count}/{tl.usage_count} ok · {tl.avg_latency_ms}ms
                          </span>
                        </div>
                        {onDeleteCustomTool && (
                          <button
                            type="button"
                            className="icon-btn"
                            aria-label={`Delete custom tool ${tl.name}`}
                            onClick={() => void runAction(`del-tool-${tl.name}`, () => onDeleteCustomTool(tl.name))}
                          >
                            <Trash2 size={13} strokeWidth={1.5} />
                          </button>
                        )}
                      </div>
                      <div style={{ fontSize: 12, color: 'var(--text-secondary)' }}>{tl.description}</div>
                    </div>
                  ))
                )}
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                <div style={{ fontSize: 12, fontWeight: 500, color: 'var(--text-primary)', display: 'flex', alignItems: 'center', gap: 6 }}>
                  <Cpu size={13} strokeWidth={1.5} color="var(--accent)" />
                  3. Harness Evolution Vector ({evolveSnapshot?.harness_patterns.length ?? 0})
                </div>
                {!evolveSnapshot || evolveSnapshot.harness_patterns.length === 0 ? (
                  <div style={{ padding: 12, fontSize: 12, color: 'var(--text-muted)', border: '1px solid var(--hairline)', borderRadius: 'var(--radius-md)' }}>
                    No learned user or verification habits recorded yet.
                  </div>
                ) : (
                  evolveSnapshot.harness_patterns.map((pat) => (
                    <div
                      key={pat.id}
                      style={{
                        padding: 10,
                        borderRadius: 'var(--radius-md)',
                        border: '1px solid var(--hairline)',
                        background: 'var(--bg-deepest)',
                        display: 'flex',
                        justifyContent: 'space-between',
                        alignItems: 'center',
                        gap: 8,
                      }}
                    >
                      <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                        <span className="keycap">{pat.kind}</span>
                        <span style={{ fontSize: 12, color: 'var(--text-secondary)' }}>{pat.summary}</span>
                        <span className="mono" style={{ fontSize: 11, color: 'var(--text-muted)' }}>
                          x{pat.evidence_count}
                        </span>
                      </div>
                      {onDeleteHarnessPattern && (
                        <button
                          type="button"
                          className="icon-btn"
                          aria-label={`Delete harness pattern ${pat.id}`}
                          onClick={() => void runAction(`del-pat-${pat.id}`, () => onDeleteHarnessPattern(pat.id))}
                        >
                          <Trash2 size={13} strokeWidth={1.5} />
                        </button>
                      )}
                    </div>
                  ))
                )}
              </div>
            </>
          )}

          {tab === 'vision' && (
            <>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
                <div style={{ fontSize: 12.5, color: 'var(--text-secondary)' }}>
                  Zeor Local Vision Engine + auto CPU/GPU parameter tuning + workspace-confined Old / New / Combined / User Screenshot RAG.
                </div>
                <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
                  {onCaptureScreenVision && (
                    <button
                      type="button"
                      className="btn btn-sm btn-accent"
                      disabled={busyId === 'cap-screen'}
                      onClick={() =>
                        void runAction('cap-screen', () => onCaptureScreenVision('harness_window', 'Manual Screen SS'), 'Captured harness screen SS')
                      }
                    >
                      <Camera size={12} />
                      Capture Screen SS
                    </button>
                  )}
                  {onCompareLatestScreenshots && (
                    <button
                      type="button"
                      className="btn btn-sm"
                      disabled={busyId === 'cmp-ss'}
                      onClick={() =>
                        void runAction('cmp-ss', onCompareLatestScreenshots, 'Created combined Old vs New comparison node')
                      }
                    >
                      Compare Old vs New
                    </button>
                  )}
                  {onPrepareVisionModel && (
                    <button
                      type="button"
                      className="btn btn-sm"
                      disabled={busyId === 'prep-vision'}
                      onClick={() =>
                        void runAction('prep-vision', onPrepareVisionModel, 'Local vision weights initialized')
                      }
                    >
                      Prepare Local Vision
                    </button>
                  )}
                  {onRefreshVision && (
                    <button
                      type="button"
                      className="btn btn-sm"
                      disabled={busyId === 'ref-vision'}
                      onClick={() => void runAction('ref-vision', onRefreshVision)}
                    >
                      <RefreshCw size={12} className={busyId === 'ref-vision' ? 'anim-spin' : undefined} />
                      Refresh
                    </button>
                  )}
                </div>
              </div>

              {visionSnapshot && (
                <div
                  style={{
                    padding: 12,
                    borderRadius: 'var(--radius-md)',
                    border: '1px solid var(--hairline)',
                    background: 'var(--bg-deepest)',
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 10,
                  }}
                >
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                    <div style={{ fontSize: 12, fontWeight: 500 }}>
                      Hardware Auto-Tuner: <span className="mono">{visionSnapshot.hardware.recommendedTier}</span> · {visionSnapshot.hardware.cpuCores} CPU cores · {visionSnapshot.hardware.totalRamMb} MB RAM · {visionSnapshot.hardware.hasCuda ? `${visionSnapshot.hardware.gpuName} (${visionSnapshot.hardware.gpuVramMb} MB VRAM)` : `${visionSnapshot.hardware.gpuName} (CPU inference)`}
                    </div>
                    <span className="keycap">
                      {visionSnapshot.effectiveParams.device} · {visionSnapshot.effectiveParams.dtype} · max {visionSnapshot.effectiveParams.maxImageDim}px
                    </span>
                  </div>

                  {(() => {
                    const cfg = draftVisionCfg ?? visionSnapshot.config;
                    return (
                      <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))', gap: 8 }}>
                        <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12 }}>
                          <input
                            type="checkbox"
                            checked={cfg.autoTune}
                            onChange={(e) => setDraftVisionCfg({ ...cfg, autoTune: e.target.checked })}
                          />
                          Auto-Tune CPU/GPU
                        </label>
                        <label style={{ display: 'flex', alignItems: 'center', gap: 6, fontSize: 12 }}>
                          <input
                            type="checkbox"
                            checked={cfg.autoDownload}
                            onChange={(e) => setDraftVisionCfg({ ...cfg, autoDownload: e.target.checked })}
                          />
                          Auto-Download Weights
                        </label>
                        <label style={{ display: 'flex', flexDirection: 'column', gap: 2, fontSize: 11, color: 'var(--text-muted)' }}>
                          Device
                          <select
                            className="input"
                            value={cfg.device}
                            onChange={(e) => setDraftVisionCfg({ ...cfg, autoTune: false, device: e.target.value })}
                            style={{ height: 28, fontSize: 12 }}
                          >
                            <option value="auto">auto</option>
                            <option value="cpu">cpu</option>
                            <option value="cuda">cuda</option>
                            <option value="mps">mps</option>
                          </select>
                        </label>
                        <label style={{ display: 'flex', flexDirection: 'column', gap: 2, fontSize: 11, color: 'var(--text-muted)' }}>
                          Dtype
                          <select
                            className="input"
                            value={cfg.dtype}
                            onChange={(e) => setDraftVisionCfg({ ...cfg, autoTune: false, dtype: e.target.value })}
                            style={{ height: 28, fontSize: 12 }}
                          >
                            <option value="auto">auto</option>
                            <option value="float32">float32</option>
                            <option value="bfloat16">bfloat16</option>
                            <option value="float16">float16</option>
                          </select>
                        </label>
                        <label style={{ display: 'flex', flexDirection: 'column', gap: 2, fontSize: 11, color: 'var(--text-muted)' }}>
                          Max Image Dim (px)
                          <input
                            type="number"
                            className="input"
                            value={cfg.maxImageDim}
                            onChange={(e) => setDraftVisionCfg({ ...cfg, autoTune: false, maxImageDim: Number(e.target.value) || 1024 })}
                            style={{ height: 28, fontSize: 12 }}
                          />
                        </label>
                        <label style={{ display: 'flex', flexDirection: 'column', gap: 2, fontSize: 11, color: 'var(--text-muted)' }}>
                          Max New Tokens
                          <input
                            type="number"
                            className="input"
                            value={cfg.maxNewTokens}
                            onChange={(e) => setDraftVisionCfg({ ...cfg, autoTune: false, maxNewTokens: Number(e.target.value) || 768 })}
                            style={{ height: 28, fontSize: 12 }}
                          />
                        </label>
                        <label style={{ display: 'flex', flexDirection: 'column', gap: 2, fontSize: 11, color: 'var(--text-muted)' }}>
                          CPU Threads
                          <input
                            type="number"
                            className="input"
                            value={cfg.cpuThreads}
                            onChange={(e) => setDraftVisionCfg({ ...cfg, autoTune: false, cpuThreads: Number(e.target.value) || 4 })}
                            style={{ height: 28, fontSize: 12 }}
                          />
                        </label>
                        <label style={{ display: 'flex', flexDirection: 'column', gap: 2, fontSize: 11, color: 'var(--text-muted)' }}>
                          Model ID
                          <input
                            type="text"
                            className="input mono"
                            value={cfg.modelId}
                            onChange={(e) => setDraftVisionCfg({ ...cfg, modelId: e.target.value })}
                            style={{ height: 28, fontSize: 11.5 }}
                          />
                        </label>
                      </div>
                    );
                  })()}

                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                    {onCaptureWebsiteVision && (
                      <div style={{ display: 'flex', alignItems: 'center', gap: 6, flex: 1, minWidth: 220 }}>
                        <input
                          type="text"
                          className="input mono"
                          value={webSsUrl}
                          onChange={(e) => setWebSsUrl(e.target.value)}
                          placeholder="http://localhost:5173"
                          style={{ height: 28, fontSize: 11.5 }}
                        />
                        <button
                          type="button"
                          className="btn btn-sm"
                          disabled={busyId === 'cap-web'}
                          onClick={() =>
                            void runAction('cap-web', () => onCaptureWebsiteVision(webSsUrl, `Website SS ${webSsUrl}`), `Captured website SS for ${webSsUrl}`)
                          }
                        >
                          <Globe size={12} />
                          Capture Web SS
                        </button>
                      </div>
                    )}
                    {onUpdateVisionConfig && (
                      <button
                        type="button"
                        className="btn btn-sm btn-accent"
                        disabled={busyId === 'save-vcfg'}
                        onClick={() =>
                          void runAction(
                            'save-vcfg',
                            () => onUpdateVisionConfig(draftVisionCfg ?? visionSnapshot.config),
                            'Saved Local Vision parameters',
                          )
                        }
                      >
                        Save Vision Params
                      </button>
                    )}
                  </div>
                </div>
              )}

              <div style={{ display: 'flex', gap: 4, flexWrap: 'wrap', alignItems: 'center' }}>
                {(
                  [
                    ['all', `All (${visionSnapshot?.counts.total ?? 0})`],
                    ['new', `New (${visionSnapshot?.counts.newCount ?? 0})`],
                    ['old', `Old (${visionSnapshot?.counts.oldCount ?? 0})`],
                    ['combined', `Combined (${visionSnapshot?.counts.combinedCount ?? 0})`],
                    ['user_ss', `User SS (${visionSnapshot?.counts.userCount ?? 0})`],
                  ] as const
                ).map(([roleKey, label]) => (
                  <button
                    key={roleKey}
                    type="button"
                    className="bar-btn"
                    onClick={() => setSsRoleFilter(roleKey)}
                    style={{
                      height: 28,
                      padding: '0 8px',
                      fontSize: 11.5,
                      ...(ssRoleFilter === roleKey
                        ? { background: 'var(--accent-muted)', color: 'var(--accent)' }
                        : {}),
                    }}
                  >
                    {label}
                  </button>
                ))}
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                {!visionSnapshot ||
                visionSnapshot.entries.filter((e) => ssRoleFilter === 'all' || e.timelineRole === ssRoleFilter).length === 0 ? (
                  <div style={{ padding: 14, fontSize: 12, color: 'var(--text-muted)', border: '1px solid var(--hairline)', borderRadius: 'var(--radius-md)' }}>
                    No screenshots in this category yet. Capture a screen, capture a website URL, or attach an image in Agent Chat.
                  </div>
                ) : (
                  visionSnapshot.entries
                    .filter((e) => ssRoleFilter === 'all' || e.timelineRole === ssRoleFilter)
                    .map((ss) => (
                      <div
                        key={ss.id}
                        style={{
                          padding: 12,
                          borderRadius: 'var(--radius-md)',
                          border: '1px solid var(--hairline)',
                          background: 'var(--bg-deepest)',
                          display: 'flex',
                          flexDirection: 'column',
                          gap: 6,
                        }}
                      >
                        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                          <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                            <span className="keycap">{ss.timelineRole.toUpperCase()}</span>
                            <span style={{ fontWeight: 500, fontSize: 12.5 }}>{ss.targetLabel}</span>
                            <span className="mono" style={{ fontSize: 11, color: 'var(--text-muted)' }}>
                              {ss.width}x{ss.height} · {ss.backendUsed}
                            </span>
                            {ss.diffPercent !== null && ss.diffPercent !== undefined && (
                              <span className="keycap">diff {ss.diffPercent.toFixed(1)}%</span>
                            )}
                          </div>
                          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                            {onAnalyzeScreenshot && (
                              <button
                                type="button"
                                className="btn btn-sm"
                                disabled={busyId === `an-${ss.id}`}
                                onClick={() =>
                                  void runAction(`an-${ss.id}`, () => onAnalyzeScreenshot(ss.id, 'vqa'), `Analyzed ${ss.id} with Local Vision`)
                                }
                              >
                                <Eye size={12} />
                                Inspect
                              </button>
                            )}
                            {onDeleteScreenshotEntry && (
                              <button
                                type="button"
                                className="icon-btn"
                                aria-label={`Delete screenshot entry ${ss.id}`}
                                onClick={() => void runAction(`del-ss-${ss.id}`, () => onDeleteScreenshotEntry(ss.id))}
                              >
                                <Trash2 size={13} strokeWidth={1.5} />
                              </button>
                            )}
                          </div>
                        </div>
                        <div style={{ fontSize: 12, color: 'var(--text-secondary)' }}>{ss.aiSummary}</div>
                        <div className="mono" style={{ fontSize: 11, color: 'var(--text-muted)' }}>
                          {ss.imagePath}
                        </div>
                      </div>
                    ))
                )}
              </div>
            </>
          )}

          {tab === 'store' && (
            <div
              style={{
                display: 'grid',
                gridTemplateColumns: 'repeat(auto-fill, minmax(290px, 1fr))',
                gap: 12,
              }}
            >
              {filteredCatalog.map((item) => (
                <div
                  key={item.id}
                  style={{
                    padding: 14,
                    borderRadius: 'var(--radius-md)',
                    border: '1px solid var(--hairline)',
                    background: 'var(--bg-deepest)',
                    display: 'flex',
                    flexDirection: 'column',
                    justifyContent: 'space-between',
                    gap: 10,
                  }}
                >
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 6, minWidth: 0 }}>
                        <span style={{ fontSize: 13.5, fontWeight: 500, color: 'var(--text-primary)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                          {item.name}
                        </span>
                        {item.repoUrl && (
                          <a
                            href={item.repoUrl}
                            target="_blank"
                            rel="noreferrer"
                            title="Open on GitHub"
                            style={{ color: 'var(--text-muted)', display: 'inline-flex', flexShrink: 0 }}
                          >
                            <ExternalLink size={11} strokeWidth={1.5} />
                          </a>
                        )}
                      </div>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 6, flexShrink: 0 }}>
                        {(item.stars ?? 0) > 0 && (
                          <span className="mono" style={{ fontSize: 11, color: 'var(--text-muted)', display: 'inline-flex', alignItems: 'center', gap: 3 }}>
                            <Star size={11} strokeWidth={1.5} />
                            {item.stars! >= 1000 ? `${(item.stars! / 1000).toFixed(1)}k` : item.stars}
                          </span>
                        )}
                        <span className="keycap">
                          {item.kind === 'mcp' ? 'MCP' : 'Skill'}
                        </span>
                      </div>
                    </div>
                    <div style={{ fontSize: 12, color: 'var(--text-secondary)', lineHeight: '18px' }}>
                      {item.description}
                    </div>
                  </div>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                    <span className="mono" style={{ fontSize: 11, color: 'var(--text-muted)' }}>
                      {item.category} · {item.author}
                    </span>
                    {item.installed ? (
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={() => setTab(item.kind === 'mcp' ? 'mcp' : 'skills')}
                        style={{ color: 'var(--positive)' }}
                      >
                        <Check size={12} strokeWidth={1.7} />
                        Manage
                      </button>
                    ) : (
                      <button
                        type="button"
                        className="btn btn-sm btn-accent"
                        disabled={busyId === item.id}
                        onClick={() =>
                          void runAction(
                            item.id,
                            () => onInstallCatalogItem(item.id),
                            `Installed ${item.name}`,
                          )
                        }
                      >
                        {busyId === item.id ? (
                          <Loader2 size={12} className="anim-spin" />
                        ) : (
                          <Plus size={12} strokeWidth={1.7} />
                        )}
                        Install
                      </button>
                    )}
                  </div>
                </div>
              ))}
            </div>
          )}

          {tab === 'mcp' && (
            <>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                <span style={{ fontSize: 12.5, color: 'var(--text-secondary)' }}>
                  Connect MCP stdio commands or HTTP endpoints so Zeor Agent can call external tools directly
                </span>
                <button
                  type="button"
                  className="btn btn-sm btn-accent"
                  onClick={() => {
                    setSrvId('');
                    setSrvName('');
                    setSrvDesc('');
                    setSrvTransport('stdio');
                    setSrvCommand('npx');
                    setSrvArgs('');
                    setSrvUrl('');
                    setSrvEnvText('');
                    setShowServerForm((v) => !v);
                  }}
                >
                  <Plus size={12} strokeWidth={1.6} />
                  Add MCP Server
                </button>
              </div>

              {showServerForm && (
                <div
                  style={{
                    padding: 12,
                    borderRadius: 'var(--radius-md)',
                    border: '1px solid var(--hairline-strong)',
                    background: 'var(--bg-deepest)',
                    display: 'flex',
                    flexDirection: 'column',
                    gap: 10,
                  }}
                >
                  <div className="zeor-form-grid">
                    <input
                      className="input"
                      value={srvName}
                      onChange={(e) => setSrvName(e.target.value)}
                      placeholder="Server name (e.g. SQLite Local)"
                      style={{ height: 32, fontSize: 12 }}
                    />
                    <select
                      className="bar-select"
                      value={srvTransport}
                      onChange={(e) => setSrvTransport(e.target.value as McpTransport)}
                      style={{ height: 32 }}
                    >
                      <option value="stdio">Stdio command</option>
                      <option value="http">HTTP JSON-RPC</option>
                    </select>
                  </div>
                  {srvTransport === 'stdio' ? (
                    <div className="zeor-form-grid">
                      <input
                        className="input mono"
                        value={srvCommand}
                        onChange={(e) => setSrvCommand(e.target.value)}
                        placeholder="Command (e.g. npx or python)"
                        style={{ height: 32, fontSize: 12 }}
                      />
                      <input
                        className="input mono"
                        value={srvArgs}
                        onChange={(e) => setSrvArgs(e.target.value)}
                        placeholder="Args (space separated)"
                        style={{ height: 32, fontSize: 12 }}
                      />
                    </div>
                  ) : (
                    <input
                      className="input mono"
                      value={srvUrl}
                      onChange={(e) => setSrvUrl(e.target.value)}
                      placeholder="http://127.0.0.1:8000/mcp"
                      style={{ height: 32, fontSize: 12 }}
                    />
                  )}
                  <textarea
                    className="input mono"
                    rows={2}
                    value={srvEnvText}
                    onChange={(e) => setSrvEnvText(e.target.value)}
                    placeholder="Optional env vars (KEY=VALUE per line)"
                    style={{ height: 'auto', padding: '6px 10px', fontSize: 11.5 }}
                  />
                  <div style={{ display: 'flex', justifyContent: 'flex-end', gap: 6 }}>
                    <button type="button" className="btn btn-sm" onClick={() => setShowServerForm(false)}>
                      Cancel
                    </button>
                    <button
                      type="button"
                      className="btn btn-sm btn-accent"
                      onClick={() => void handleSaveServerForm()}
                    >
                      Save Server
                    </button>
                  </div>
                </div>
              )}

              {registry.servers.length === 0 ? (
                <div style={{ padding: 20, textAlign: 'center', fontSize: 12.5, color: 'var(--text-muted)' }}>
                  No MCP servers configured yet. Install one from the Marketplace tab or click Add MCP Server.
                </div>
              ) : (
                registry.servers.map((srv) => (
                  <div
                    key={srv.id}
                    style={{
                      padding: 12,
                      borderRadius: 'var(--radius-md)',
                      border: '1px solid var(--hairline)',
                      background: 'var(--bg-deepest)',
                      display: 'flex',
                      flexDirection: 'column',
                      gap: 8,
                    }}
                  >
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                        {srv.transport === 'stdio' ? (
                          <Server size={14} strokeWidth={1.5} color={srv.enabled ? 'var(--accent)' : 'var(--text-muted)'} />
                        ) : (
                          <Globe size={14} strokeWidth={1.5} color={srv.enabled ? 'var(--accent)' : 'var(--text-muted)'} />
                        )}
                        <span style={{ fontWeight: 500, fontSize: 13 }}>{srv.name}</span>
                        <span className="keycap">{srv.transport}</span>
                      </div>
                      <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
                        <button
                          type="button"
                          className="btn btn-sm"
                          disabled={busyId === srv.id}
                          onClick={() =>
                            void runAction(
                              srv.id,
                              () => onConnectServer(srv.id),
                              `Refreshed tools for ${srv.name}`,
                            )
                          }
                        >
                          <RefreshCw size={12} className={busyId === srv.id ? 'anim-spin' : undefined} />
                          Connect & Test
                        </button>
                        <button
                          type="button"
                          className="btn btn-sm"
                          onClick={() => void onToggleServer(srv.id, !srv.enabled)}
                          style={{ color: srv.enabled ? 'var(--positive)' : 'var(--text-muted)' }}
                        >
                          {srv.enabled ? 'Enabled' : 'Disabled'}
                        </button>
                        <button
                          type="button"
                          className="icon-btn"
                          aria-label={`Edit ${srv.name}`}
                          onClick={() => openEditServer(srv)}
                        >
                          <Pencil size={13} strokeWidth={1.5} />
                        </button>
                        <button
                          type="button"
                          className="icon-btn"
                          aria-label={`Delete ${srv.name}`}
                          onClick={() => void onDeleteServer(srv.id)}
                        >
                          <Trash2 size={13} strokeWidth={1.5} />
                        </button>
                      </div>
                    </div>
                    <div className="mono" style={{ fontSize: 11.5, color: 'var(--text-muted)' }}>
                      {srv.transport === 'stdio' ? `${srv.command} ${srv.args.join(' ')}` : srv.url}
                    </div>
                    {srv.tools.length > 0 && (
                      <div style={{ display: 'flex', flexWrap: 'wrap', gap: 4 }}>
                        {srv.tools.map((t) => (
                          <span key={t.name} className="keycap" title={t.description}>
                            {t.name}
                          </span>
                        ))}
                      </div>
                    )}
                    {srv.lastError && (
                      <div style={{ fontSize: 11.5, color: '#f3a1a4' }}>
                        {srv.lastError}
                      </div>
                    )}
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
