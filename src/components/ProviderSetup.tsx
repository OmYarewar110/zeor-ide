import { useMemo, useState } from 'react';
import {
  CheckCircle2,
  Cpu,
  Globe,
  KeyRound,
  Pencil,
  Plus,
  RefreshCw,
  Server,
  Trash2,
  Zap,
} from 'lucide-react';
import {
  ipc,
  type ConnectionCheckResult,
  type ProviderConfigInput,
  type ProviderKind,
  type ProviderPreset,
  type ProviderSummary,
} from '../lib/ipc';

interface ProviderSetupProps {
  presets: ProviderPreset[];
  providers: ProviderSummary[];
  activeProviderId: string | null;
  onRefresh: () => Promise<void>;
  onContinue: () => void;
  continueLabel?: string;
}

export function ProviderSetup({
  presets,
  providers,
  activeProviderId,
  onRefresh,
  onContinue,
  continueLabel = 'Continue to Projects',
}: ProviderSetupProps) {
  const firstPreset = presets[0];
  const [editingId, setEditingId] = useState<string | null>(null);
  const [selectedKind, setSelectedKind] = useState<ProviderKind>(
    firstPreset?.kind ?? 'openai',
  );
  const [displayName, setDisplayName] = useState(firstPreset?.displayName ?? 'OpenAI');
  const [baseUrl, setBaseUrl] = useState(
    firstPreset?.defaultBaseUrl ?? 'https://api.openai.com/v1',
  );
  const [modelId, setModelId] = useState(firstPreset?.defaultModelId ?? 'gpt-4.1');
  const [apiKey, setApiKey] = useState('');
  const [testing, setTesting] = useState(false);
  const [fetchingModels, setFetchingModels] = useState(false);
  const [modelFilter, setModelFilter] = useState('');
  const [saving, setSaving] = useState(false);
  const [testResult, setTestResult] = useState<ConnectionCheckResult | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const activePreset = useMemo(
    () => presets.find((p) => p.kind === selectedKind) ?? firstPreset,
    [presets, selectedKind, firstPreset],
  );

  const filteredFetchedModels = useMemo(() => {
    const list = testResult?.availableModels ?? [];
    const q = modelFilter.trim().toLowerCase();
    if (!q) return list;
    return list.filter((m) => m.toLowerCase().includes(q));
  }, [testResult, modelFilter]);

  const selectPreset = (preset: ProviderPreset) => {
    setEditingId(null);
    setSelectedKind(preset.kind);
    setDisplayName(preset.displayName);
    setBaseUrl(preset.defaultBaseUrl);
    setModelId(preset.defaultModelId);
    setApiKey('');
    setModelFilter('');
    setTestResult(null);
    setErrorMsg(null);
  };

  const startEditing = (p: ProviderSummary) => {
    setEditingId(p.id);
    setSelectedKind(p.kind);
    setDisplayName(p.displayName);
    setBaseUrl(p.baseUrl);
    setModelId(p.modelId);
    setApiKey('');
    setModelFilter('');
    setTestResult(null);
    setErrorMsg(null);
  };

  const buildPayload = (): ProviderConfigInput => ({
    id: editingId ?? '',
    kind: selectedKind,
    displayName: displayName.trim(),
    baseUrl: baseUrl.trim(),
    apiKey: apiKey.trim() || null,
    modelId: modelId.trim(),
    enabled: true,
  });

  const runModelDiscovery = async (autoSelectWorking: boolean) => {
    setErrorMsg(null);
    setTestResult(null);
    try {
      const res = await ipc.testProviderConnection(buildPayload());
      if (autoSelectWorking && res.availableModels.length > 0) {
        const current = modelId.trim();
        if (!current || !res.availableModels.includes(current)) {
          setModelId(res.availableModels[0]);
        }
      }
      setTestResult(res);
    } catch (err) {
      const message =
        typeof err === 'object' && err !== null && 'message' in err
          ? String((err as { message: string }).message)
          : String(err);
      setErrorMsg(message);
    }
  };

  const handleTest = async () => {
    setTesting(true);
    try {
      await runModelDiscovery(false);
    } finally {
      setTesting(false);
    }
  };

  const handleFetchModels = async () => {
    setFetchingModels(true);
    try {
      await runModelDiscovery(true);
    } finally {
      setFetchingModels(false);
    }
  };

  const handleSave = async () => {
    setSaving(true);
    setErrorMsg(null);
    try {
      await ipc.saveProvider(buildPayload(), true);
      setEditingId(null);
      setApiKey('');
      setTestResult(null);
      await onRefresh();
    } catch (err) {
      const message =
        typeof err === 'object' && err !== null && 'message' in err
          ? String((err as { message: string }).message)
          : String(err);
      setErrorMsg(message);
    } finally {
      setSaving(false);
    }
  };

  const handleActivate = async (id: string) => {
    await ipc.setActiveProvider(id);
    await onRefresh();
  };

  const handleDelete = async (id: string) => {
    await ipc.deleteProvider(id);
    await onRefresh();
  };

  return (
    <div className="zeor-page-shell">
      <div
        className="anim-enter"
        style={{
          maxWidth: 1080,
          margin: '0 auto',
          display: 'flex',
          flexDirection: 'column',
          gap: 22,
        }}
      >
        <header className="zeor-header-wrap">
          <div style={{ minWidth: 0, flex: '1 1 280px' }}>
            <h1 className="zeor-h1">
              Connect AI Providers & Local Models
            </h1>
            <p style={{ margin: '8px 0 0', color: 'var(--text-secondary)', fontSize: 13.5 }}>
              Add one or more cloud APIs or connect a local runtime by endpoint URL and model ID.
            </p>
          </div>
          <button type="button" className="btn btn-primary" onClick={onContinue}>
            {continueLabel}
          </button>
        </header>

        <div className="zeor-split-grid">
          {/* Left: Provider Form */}
          <section
            className="zeor-card"
            style={{
              padding: 'clamp(14px, 2.5vw, 20px)',
              display: 'flex',
              flexDirection: 'column',
              gap: 18,
              minWidth: 0,
            }}
          >
            <div>
              <div style={{ fontSize: 13, fontWeight: 500, marginBottom: 10, color: 'var(--text-secondary)' }}>
                Provider catalog
              </div>
              <div
                style={{
                  display: 'grid',
                  gridTemplateColumns: 'repeat(auto-fill, minmax(152px, 1fr))',
                  gap: 8,
                }}
              >
                {presets.map((preset) => {
                  const selected = preset.kind === selectedKind;
                  return (
                    <button
                      key={preset.kind}
                      type="button"
                      onClick={() => selectPreset(preset)}
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        gap: 8,
                        height: 36,
                        padding: '0 10px',
                        borderRadius: 'var(--radius-md)',
                        border: '1px solid',
                        borderColor: selected ? 'var(--accent)' : 'var(--hairline)',
                        background: selected ? 'var(--accent-muted)' : 'var(--bg-raised)',
                        color: 'var(--text-primary)',
                        fontSize: 12,
                        fontWeight: 500,
                        textAlign: 'left',
                      }}
                    >
                      {preset.isLocal ? (
                        <Server size={14} strokeWidth={1.5} color="var(--text-secondary)" />
                      ) : (
                        <Globe size={14} strokeWidth={1.5} color="var(--text-secondary)" />
                      )}
                      <span
                        style={{
                          overflow: 'hidden',
                          textOverflow: 'ellipsis',
                          whiteSpace: 'nowrap',
                        }}
                      >
                        {preset.displayName}
                      </span>
                    </button>
                  );
                })}
              </div>
            </div>

            <div className="zeor-form-grid">
              <label style={{ display: 'flex', flexDirection: 'column', gap: 6, minWidth: 0 }}>
                <span style={{ fontSize: 12, color: 'var(--text-secondary)' }}>Connection name</span>
                <input
                  className="input"
                  value={displayName}
                  onChange={(e) => setDisplayName(e.target.value)}
                  placeholder="NVIDIA NIM"
                />
              </label>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 6, minWidth: 0 }}>
                <label htmlFor="provider-model-id" style={{ fontSize: 12, color: 'var(--text-secondary)' }}>
                  Model ID (cloud or local)
                </label>
                <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap' }}>
                  <input
                    id="provider-model-id"
                    className="input mono"
                    value={modelId}
                    onChange={(e) => setModelId(e.target.value)}
                    placeholder="qwen2.5-coder:14b"
                    style={{ flex: '1 1 130px', minWidth: 0 }}
                  />
                  <button
                    type="button"
                    className="btn"
                    title="Fetch live working models from this provider and auto-select one"
                    onClick={() => void handleFetchModels()}
                    disabled={fetchingModels || testing || saving}
                    style={{ padding: '0 10px', flexShrink: 0, height: 36 }}
                  >
                    <RefreshCw
                      size={13}
                      strokeWidth={1.6}
                      className={fetchingModels ? 'anim-spin' : undefined}
                    />
                    <span>{fetchingModels ? 'Fetching...' : 'Fetch Models'}</span>
                  </button>
                </div>
              </div>
            </div>

            <label style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              <span style={{ fontSize: 12, color: 'var(--text-secondary)' }}>
                {selectedKind === 'cactus_needle' ? 'Local .cact runtime URI / path' : 'Base URL'}
              </span>
              <input
                className="input mono"
                value={baseUrl}
                onChange={(e) => setBaseUrl(e.target.value)}
                placeholder={
                  selectedKind === 'cactus_needle'
                    ? 'local://cactus-needle'
                    : 'https://integrate.api.nvidia.com/v1'
                }
              />
              {selectedKind === 'cactus_needle' && (
                <span style={{ fontSize: 11.5, color: 'var(--text-muted)' }}>
                  Uses local fine-tuned <span className="mono">needle3-browser.cact</span> /{' '}
                  <span className="mono">needle3.cact</span> from <span className="mono">~/Music</span> or{' '}
                  <span className="mono">~/.zeor/models</span> — click Fetch Models to detect weights.
                </span>
              )}
            </label>

            <label style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              <span style={{ fontSize: 12, color: 'var(--text-secondary)', display: 'flex', alignItems: 'center', gap: 6 }}>
                <KeyRound size={13} strokeWidth={1.5} />
                API Key {activePreset?.requiresApiKey ? '(required)' : '(optional for local AI)'}
              </span>
              <input
                className="input mono"
                type="password"
                value={apiKey}
                onChange={(e) => setApiKey(e.target.value)}
                placeholder={activePreset?.requiresApiKey ? 'Paste API key' : 'Optional for local server'}
              />
            </label>

            {activePreset && activePreset.placeholderModelIds.length > 0 && (
              <div style={{ display: 'flex', flexWrap: 'wrap', gap: 6, alignItems: 'center' }}>
                <span style={{ fontSize: 12, color: 'var(--text-muted)' }}>Quick model IDs:</span>
                {activePreset.placeholderModelIds.map((m) => (
                  <button
                    key={m}
                    type="button"
                    className="btn btn-sm mono"
                    onClick={() => setModelId(m)}
                  >
                    {m}
                  </button>
                ))}
              </div>
            )}

            {testResult && (
              <div
                style={{
                  padding: 12,
                  borderRadius: 'var(--radius-md)',
                  background: 'var(--positive-muted)',
                  border: '1px solid rgba(76, 195, 138, 0.25)',
                  fontSize: 13,
                  display: 'flex',
                  flexDirection: 'column',
                  gap: 8,
                }}
              >
                <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                  <CheckCircle2 size={15} strokeWidth={1.5} color="var(--positive)" />
                  <span>
                    {testResult.message} ({testResult.latencyMs}ms)
                  </span>
                </div>
                {testResult.availableModels.length > 0 && (
                  <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                    {testResult.availableModels.length > 8 && (
                      <input
                        className="input mono"
                        value={modelFilter}
                        onChange={(e) => setModelFilter(e.target.value)}
                        placeholder="Filter models"
                        style={{ height: 30, fontSize: 12 }}
                      />
                    )}
                    <div
                      style={{
                        display: 'flex',
                        flexWrap: 'wrap',
                        gap: 6,
                        maxHeight: 150,
                        overflowY: 'auto',
                      }}
                    >
                      {filteredFetchedModels.slice(0, 60).map((id) => {
                        const isSelected = id === modelId.trim();
                        return (
                          <button
                            key={id}
                            type="button"
                            className="btn btn-sm mono"
                            onClick={() => setModelId(id)}
                            style={{
                              borderColor: isSelected ? 'var(--accent)' : undefined,
                              background: isSelected ? 'var(--accent-muted)' : undefined,
                            }}
                          >
                            {id}
                          </button>
                        );
                      })}
                    </div>
                  </div>
                )}
              </div>
            )}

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

            <div style={{ display: 'flex', justifyContent: 'flex-end', flexWrap: 'wrap', gap: 8 }}>
              {editingId && (
                <button
                  type="button"
                  className="btn"
                  onClick={() => {
                    setEditingId(null);
                    setApiKey('');
                  }}
                >
                  Cancel edit
                </button>
              )}
              <button
                type="button"
                className="btn"
                onClick={handleTest}
                disabled={testing || fetchingModels || saving}
              >
                <Zap size={15} strokeWidth={1.5} />
                {testing ? 'Testing...' : 'Test & Discover Models'}
              </button>
              <button
                type="button"
                className="btn btn-accent"
                onClick={handleSave}
                disabled={saving || testing || fetchingModels}
              >
                <Plus size={15} strokeWidth={1.75} />
                {saving ? 'Saving...' : editingId ? 'Update Connection' : 'Add Connection'}
              </button>
            </div>
          </section>

          {/* Right: Connected Providers */}
          <aside
            className="zeor-card"
            style={{
              padding: 'clamp(14px, 2.5vw, 20px)',
              display: 'flex',
              flexDirection: 'column',
              gap: 12,
              minWidth: 0,
            }}
          >
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <span style={{ fontSize: 14, fontWeight: 500 }}>Connected endpoints</span>
              <span className="keycap">{providers.length}</span>
            </div>

            {providers.length === 0 ? (
              <div
                style={{
                  padding: 20,
                  borderRadius: 'var(--radius-md)',
                  border: '1px dashed var(--hairline-strong)',
                  color: 'var(--text-secondary)',
                  fontSize: 13,
                }}
              >
                No providers added yet. Add OpenAI, Anthropic, NVIDIA NIM, Gemini, or a local model ID on the left.
              </div>
            ) : (
              <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
                {providers.map((p) => {
                  const isActive = p.id === activeProviderId;
                  return (
                    <div
                      key={p.id}
                      style={{
                        padding: 12,
                        borderRadius: 'var(--radius-md)',
                        background: isActive ? 'var(--bg-raised)' : 'var(--bg-deepest)',
                        border: '1px solid',
                        borderColor: isActive ? 'var(--accent)' : 'var(--hairline)',
                        display: 'flex',
                        flexDirection: 'column',
                        gap: 8,
                      }}
                    >
                      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 8, minWidth: 0 }}>
                        <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                          <Cpu size={14} strokeWidth={1.5} color={isActive ? 'var(--accent)' : 'var(--text-secondary)'} style={{ flexShrink: 0 }} />
                          <span style={{ fontWeight: 500, fontSize: 13, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{p.displayName}</span>
                        </div>
                        <div style={{ display: 'flex', gap: 6, flexShrink: 0 }}>
                          {!isActive && (
                            <button
                              type="button"
                              className="btn btn-sm"
                              onClick={() => handleActivate(p.id)}
                            >
                              Set active
                            </button>
                          )}
                          <button
                            type="button"
                            className="btn btn-sm"
                            aria-label={`Edit ${p.displayName}`}
                            onClick={() => startEditing(p)}
                          >
                            <Pencil size={13} strokeWidth={1.5} />
                          </button>
                          <button
                            type="button"
                            className="btn btn-sm"
                            aria-label={`Delete ${p.displayName}`}
                            onClick={() => handleDelete(p.id)}
                          >
                            <Trash2 size={13} strokeWidth={1.5} />
                          </button>
                        </div>
                      </div>

                      <div className="mono" style={{ fontSize: 12, color: 'var(--text-secondary)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                        {p.modelId}
                      </div>
                      <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11, color: 'var(--text-muted)' }}>
                        <span>{p.isLocal ? 'Local model' : p.maskedKey ?? 'API key set'}</span>
                        {isActive && <span style={{ color: 'var(--accent)' }}>Active</span>}
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </aside>
        </div>
      </div>
    </div>
  );
}
