import { Activity, Eraser, RefreshCw, X } from 'lucide-react';
import type { UsageDashboardSnapshot } from '../lib/ipc';

interface UsageMetricsModalProps {
  usage: UsageDashboardSnapshot;
  onRefresh: () => Promise<void>;
  onClear: () => Promise<void>;
  onClose: () => void;
}

function formatNum(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
}

export function UsageMetricsModal({
  usage,
  onRefresh,
  onClear,
  onClose,
}: UsageMetricsModalProps) {
  const totalTokens = usage.totalInputTokens + usage.totalOutputTokens;

  return (
    <div
      role="dialog"
      aria-label="Usage Metrics and Token Telemetry"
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
          maxWidth: 740,
          maxHeight: '84vh',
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
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
            <Activity size={16} strokeWidth={1.6} color="var(--accent)" />
            <div>
              <div className="zeor-display" style={{ fontSize: 15, fontWeight: 500 }}>
                Usage & Run Telemetry
              </div>
              <div style={{ fontSize: 12, color: 'var(--text-muted)' }}>
                Per-turn token volume, latency, and tool throughput across providers
              </div>
            </div>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: 6 }}>
            <button type="button" className="btn btn-sm" onClick={() => void onRefresh()}>
              <RefreshCw size={12} />
              Refresh
            </button>
            {usage.totalTurns > 0 && (
              <button type="button" className="btn btn-sm" onClick={() => void onClear()}>
                <Eraser size={12} />
                Clear
              </button>
            )}
            <button type="button" className="icon-btn" aria-label="Close Usage Telemetry" onClick={onClose}>
              <X size={15} strokeWidth={1.5} />
            </button>
          </div>
        </div>

        <div style={{ flex: 1, overflowY: 'auto', padding: 16, display: 'flex', flexDirection: 'column', gap: 16 }}>
          <div
            style={{
              display: 'grid',
              gridTemplateColumns: 'repeat(auto-fit, minmax(140px, 1fr))',
              gap: 10,
            }}
          >
            {[
              { label: 'Total Turns', val: formatNum(usage.totalTurns) },
              { label: 'Est. Tokens', val: formatNum(totalTokens) },
              { label: 'Tool Calls', val: formatNum(usage.totalToolCalls) },
              { label: 'Files Changed', val: formatNum(usage.totalFilesChanged) },
              { label: 'Avg Turn Time', val: `${(usage.avgDurationMs / 1000).toFixed(1)}s` },
            ].map((kpi) => (
              <div
                key={kpi.label}
                style={{
                  padding: '12px 14px',
                  borderRadius: 'var(--radius-md)',
                  border: '1px solid var(--hairline)',
                  background: 'var(--bg-deepest)',
                  display: 'flex',
                  flexDirection: 'column',
                  gap: 4,
                }}
              >
                <span style={{ fontSize: 11.5, color: 'var(--text-muted)' }}>{kpi.label}</span>
                <span className="zeor-display" style={{ fontSize: 18, fontWeight: 500 }}>
                  {kpi.val}
                </span>
              </div>
            ))}
          </div>

          {usage.byModel.length > 0 && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
              <div style={{ fontSize: 12.5, fontWeight: 500, color: 'var(--text-secondary)' }}>
                Models Breakdown
              </div>
              {usage.byModel.map((m) => (
                <div
                  key={`${m.providerName}-${m.modelId}`}
                  style={{
                    padding: '10px 12px',
                    borderRadius: 'var(--radius-md)',
                    border: '1px solid var(--hairline)',
                    background: 'var(--bg-deepest)',
                    display: 'flex',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    gap: 10,
                    flexWrap: 'wrap',
                  }}
                >
                  <div>
                    <div style={{ fontSize: 12.5, fontWeight: 500 }}>{m.modelId}</div>
                    <div style={{ fontSize: 11, color: 'var(--text-muted)' }}>{m.providerName}</div>
                  </div>
                  <div className="mono" style={{ fontSize: 11, color: 'var(--text-secondary)', display: 'flex', gap: 12 }}>
                    <span>{m.turns} turns</span>
                    <span>in {formatNum(m.inputTokens)}</span>
                    <span>out {formatNum(m.outputTokens)}</span>
                    <span>{(m.avgDurationMs / 1000).toFixed(1)}s avg</span>
                  </div>
                </div>
              ))}
            </div>
          )}

          {usage.recentTurns.length === 0 ? (
            <div style={{ padding: 20, textAlign: 'center', fontSize: 12.5, color: 'var(--text-muted)' }}>
              Run an agent turn to record live latency, token throughput, and file change metrics here.
            </div>
          ) : (
            <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
              <div style={{ fontSize: 12.5, fontWeight: 500, color: 'var(--text-secondary)' }}>
                Recent Runs
              </div>
              {usage.recentTurns.slice(0, 12).map((r) => (
                <div
                  key={r.id}
                  style={{
                    padding: '8px 12px',
                    borderRadius: 'var(--radius-sm)',
                    border: '1px solid var(--hairline)',
                    background: 'var(--bg-deepest)',
                    display: 'flex',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    gap: 8,
                    fontSize: 11.5,
                  }}
                >
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0 }}>
                    <span className="keycap">{r.mode}</span>
                    <span className="mono" style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      {r.modelId}
                    </span>
                  </div>
                  <div className="mono" style={{ fontSize: 11, color: 'var(--text-muted)', display: 'flex', gap: 10, flexShrink: 0 }}>
                    <span>{r.toolCalls} tools</span>
                    <span>{r.filesChanged} files</span>
                    <span>{formatNum(r.estimatedInputTokens + r.estimatedOutputTokens)} tok</span>
                    <span>{(r.durationMs / 1000).toFixed(1)}s</span>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
