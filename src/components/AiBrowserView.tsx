import { useEffect, useState } from 'react';
import {
  Activity,
  AlertTriangle,
  ArrowRight,
  Code2,
  Cpu,
  ExternalLink,
  Eye,
  FileText,
  Globe,
  RefreshCw,
} from 'lucide-react';
import { MarkdownMessage } from './MarkdownMessage';
import type { AiBrowserState } from '../lib/fileKinds';

interface AiBrowserViewProps {
  state: AiBrowserState;
  onNavigate?: (url: string) => Promise<void>;
  onRefresh?: () => Promise<void>;
  onChangeSubView?: (subView: AiBrowserState['activeSubView']) => void;
}

function normalizeDisplayUrl(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) return 'https://cactuscompute.com/needle';
  if (/^(https?:\/\/|search:\/\/)/i.test(trimmed)) return trimmed;
  return `https://${trimmed}`;
}

export function AiBrowserView({
  state,
  onNavigate,
  onRefresh,
  onChangeSubView,
}: AiBrowserViewProps) {
  const [urlInput, setUrlInput] = useState(state.url || 'https://cactuscompute.com/needle');
  const [navBusy, setNavBusy] = useState(false);

  useEffect(() => {
    if (state.url) {
      setUrlInput(state.url);
    }
  }, [state.url]);

  const submitUrl = async () => {
    if (!onNavigate || navBusy) return;
    const nextUrl = normalizeDisplayUrl(urlInput);
    setUrlInput(nextUrl);
    setNavBusy(true);
    try {
      await onNavigate(nextUrl);
    } finally {
      setNavBusy(false);
    }
  };

  const handleRefresh = async () => {
    if (!onRefresh || navBusy) return;
    setNavBusy(true);
    try {
      await onRefresh();
    } finally {
      setNavBusy(false);
    }
  };

  const canIframe =
    state.url.startsWith('http://') || state.url.startsWith('https://');
  const activeSubView = state.activeSubView;

  return (
    <div
      aria-label="Live AI Browser View"
      style={{
        flex: 1,
        minWidth: 0,
        minHeight: 0,
        height: '100%',
        display: 'flex',
        flexDirection: 'column',
        background: 'var(--bg-page)',
      }}
    >
      {/* Browser Address Bar & Mode Switcher inside Code Editor */}
      <div
        style={{
          padding: '8px 12px',
          borderBottom: '1px solid var(--hairline)',
          background: 'var(--bg-card)',
          display: 'flex',
          alignItems: 'center',
          gap: 8,
          flexWrap: 'wrap',
        }}
      >
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 6,
            padding: '0 8px',
            height: 28,
            borderRadius: 'var(--radius-sm)',
            border: '1px solid var(--hairline)',
            background: state.isBrowsing ? 'var(--accent-muted)' : 'var(--bg-raised)',
            color: state.isBrowsing ? 'var(--accent)' : 'var(--text-secondary)',
            fontSize: 11.5,
            fontWeight: 500,
            flexShrink: 0,
          }}
        >
          <Activity size={12} strokeWidth={1.7} />
          <span>{state.isBrowsing ? 'AI Browsing' : 'Live Browser'}</span>
        </div>

        <form
          onSubmit={(e) => {
            e.preventDefault();
            void submitUrl();
          }}
          style={{ flex: '1 1 240px', display: 'flex', alignItems: 'center', gap: 6, minWidth: 0 }}
        >
          <div
            style={{
              flex: 1,
              minWidth: 0,
              display: 'flex',
              alignItems: 'center',
              gap: 6,
              height: 28,
              padding: '0 8px',
              borderRadius: 'var(--radius-sm)',
              border: '1px solid var(--hairline)',
              background: 'var(--bg-deepest)',
            }}
          >
            <Globe size={12} strokeWidth={1.5} color="var(--text-muted)" />
            <input
              aria-label="AI Browser URL"
              className="mono"
              value={urlInput}
              onChange={(e) => setUrlInput(e.target.value)}
              placeholder="https://cactuscompute.com/needle or http://localhost:5173"
              style={{
                flex: 1,
                minWidth: 0,
                background: 'transparent',
                border: 'none',
                outline: 'none',
                color: 'var(--text-primary)',
                fontSize: 12,
              }}
            />
          </div>
          <button
            type="submit"
            className="btn btn-sm"
            disabled={navBusy || !onNavigate}
            title="Open URL in AI Browser"
            style={{ height: 28 }}
          >
            <ArrowRight size={12} />
            Go
          </button>
          <button
            type="button"
            className="icon-btn"
            disabled={navBusy || !onRefresh}
            title="Refresh Live Snapshot"
            aria-label="Refresh AI Browser Snapshot"
            onClick={() => void handleRefresh()}
          >
            <RefreshCw size={12} className={navBusy ? 'anim-spin' : undefined} />
          </button>
        </form>

        <div style={{ display: 'flex', alignItems: 'center', gap: 3, flexShrink: 0 }}>
          {(
            [
              { id: 'viewport', label: 'Viewport', icon: Eye },
              { id: 'dom', label: 'DOM', icon: Code2 },
              { id: 'markdown', label: 'Text', icon: FileText },
              { id: 'iframe', label: 'Iframe', icon: ExternalLink },
            ] as const
          ).map((item) => {
            const Icon = item.icon;
            const selected = activeSubView === item.id;
            return (
              <button
                key={item.id}
                type="button"
                className={`bar-btn${selected ? ' is-active' : ''}`}
                onClick={() => onChangeSubView?.(item.id)}
                style={
                  selected
                    ? { background: 'var(--accent-muted)', color: 'var(--accent)', height: 26 }
                    : { height: 26 }
                }
              >
                <Icon size={12} strokeWidth={1.6} />
                <span>{item.label}</span>
              </button>
            );
          })}
        </div>
      </div>

      {/* Active AI Action & Page Metadata Strip */}
      <div
        style={{
          padding: '6px 12px',
          borderBottom: '1px solid var(--hairline)',
          background: '#121214',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: 10,
          flexWrap: 'wrap',
          fontSize: 11.5,
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, minWidth: 0, flex: 1 }}>
          <span
            className="mono"
            style={{
              padding: '1px 6px',
              borderRadius: 4,
              background: 'var(--bg-raised)',
              border: '1px solid var(--hairline)',
              color: 'var(--text-primary)',
              textTransform: 'uppercase',
              fontSize: 10.5,
            }}
          >
            {state.action || 'idle'}
          </span>
          <span
            style={{
              color: state.statusDetail.startsWith('ERROR')
                ? 'var(--negative)'
                : 'var(--text-secondary)',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
            }}
          >
            {state.statusDetail || 'Waiting for AI browsing action or enter a URL above.'}
          </span>
          {state.selector && (
            <span className="mono" style={{ color: 'var(--accent)', fontSize: 11 }}>
              selector: {state.selector}
            </span>
          )}
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8, flexShrink: 0, color: 'var(--text-muted)' }}>
          {state.title && (
            <span style={{ maxWidth: 240, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
              {state.title}
            </span>
          )}
          <span
            className="mono"
            style={{
              display: 'inline-flex',
              alignItems: 'center',
              gap: 4,
              fontSize: 11,
              color: 'var(--text-secondary)',
            }}
          >
            <Cpu size={11} />
            {state.modelLabel || 'Zeor Browser'}
          </span>
        </div>
      </div>

      {/* Main Content Stage */}
      <div style={{ flex: 1, minHeight: 0, overflow: 'auto', position: 'relative' }}>
        {activeSubView === 'viewport' && (
          state.screenshotBase64 ? (
            <div
              style={{
                width: '100%',
                minHeight: '100%',
                padding: 16,
                display: 'flex',
                flexDirection: 'column',
                alignItems: 'center',
                gap: 10,
                background: '#0e0e10',
              }}
            >
              <img
                src={`data:image/png;base64,${state.screenshotBase64}`}
                alt={state.title || state.url || 'AI Browser viewport'}
                style={{
                  maxWidth: '100%',
                  height: 'auto',
                  borderRadius: 'var(--radius-md)',
                  border: '1px solid var(--hairline-strong)',
                  boxShadow: '0 8px 30px rgba(0, 0, 0, 0.45)',
                  background: '#ffffff',
                }}
              />
            </div>
          ) : state.contentMarkdown ? (
            <div style={{ padding: '18px 24px', maxWidth: 880, margin: '0 auto' }}>
              <MarkdownMessage content={state.contentMarkdown} />
            </div>
          ) : (
            <div
              style={{
                height: '100%',
                padding: 24,
                display: 'flex',
                flexDirection: 'column',
                alignItems: 'center',
                justifyContent: 'center',
                gap: 10,
                textAlign: 'center',
                color: 'var(--text-muted)',
              }}
            >
              <Globe size={30} strokeWidth={1.25} color="var(--accent)" />
              <div className="zeor-display" style={{ fontSize: 14, color: 'var(--text-secondary)' }}>
                Live AI Browser Preview
              </div>
              <p style={{ margin: 0, maxWidth: 460, fontSize: 12.5, lineHeight: 1.5 }}>
                Whenever Zeor Agent or Needle 3 Web Browser opens a site, clicks an element, fills an input, or searches the web, the live webpage renders right here inside the Code Editor.
              </p>
            </div>
          )
        )}

        {activeSubView === 'iframe' && (
          canIframe ? (
            <iframe
              title={`AI Browser Live Frame: ${state.url}`}
              src={state.url}
              sandbox="allow-scripts allow-forms allow-popups allow-same-origin"
              style={{ width: '100%', height: '100%', border: 'none', background: '#ffffff' }}
            />
          ) : (
            <div style={{ padding: 24, color: 'var(--text-muted)', fontSize: 12.5 }}>
              Enter an <span className="mono">http://</span> or <span className="mono">https://</span> URL to preview inside an interactive iframe (some public sites block iframe embedding via X-Frame-Options — switch to Viewport for CDP rendering).
            </div>
          )
        )}

        {activeSubView === 'dom' && (
          <div style={{ padding: 18, display: 'flex', flexDirection: 'column', gap: 14 }}>
            {state.domReport ? (
              <>
                <div
                  style={{
                    display: 'grid',
                    gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))',
                    gap: 10,
                  }}
                >
                  <div className="zeor-card" style={{ padding: 12 }}>
                    <div style={{ fontSize: 11, color: 'var(--text-muted)' }}>Interactive Elements</div>
                    <div className="mono" style={{ fontSize: 18, fontWeight: 600, marginTop: 4 }}>
                      {state.domReport.interactiveCount ?? 0}
                    </div>
                  </div>
                  <div className="zeor-card" style={{ padding: 12 }}>
                    <div style={{ fontSize: 11, color: 'var(--text-muted)' }}>Broken Images</div>
                    <div
                      className="mono"
                      style={{
                        fontSize: 18,
                        fontWeight: 600,
                        marginTop: 4,
                        color: (state.domReport.brokenImages ?? 0) > 0 ? 'var(--negative)' : 'var(--positive)',
                      }}
                    >
                      {state.domReport.brokenImages ?? 0}
                    </div>
                  </div>
                  <div className="zeor-card" style={{ padding: 12 }}>
                    <div style={{ fontSize: 11, color: 'var(--text-muted)' }}>Horizontal Overflow</div>
                    <div
                      className="mono"
                      style={{
                        fontSize: 18,
                        fontWeight: 600,
                        marginTop: 4,
                        color:
                          (state.domReport.horizontalOverflowPx ?? 0) > 4
                            ? 'var(--negative)'
                            : 'var(--positive)',
                      }}
                    >
                      {state.domReport.horizontalOverflowPx ?? 0}px
                    </div>
                  </div>
                  <div className="zeor-card" style={{ padding: 12 }}>
                    <div style={{ fontSize: 11, color: 'var(--text-muted)' }}>Console Errors</div>
                    <div
                      className="mono"
                      style={{
                        fontSize: 18,
                        fontWeight: 600,
                        marginTop: 4,
                        color:
                          (state.domReport.consoleErrors?.length ?? 0) > 0
                            ? 'var(--negative)'
                            : 'var(--positive)',
                      }}
                    >
                      {state.domReport.consoleErrors?.length ?? 0}
                    </div>
                  </div>
                </div>

                {state.domReport.consoleErrors && state.domReport.consoleErrors.length > 0 && (
                  <div className="zeor-card" style={{ padding: 12 }}>
                    <div
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        gap: 6,
                        fontSize: 12,
                        fontWeight: 600,
                        color: 'var(--negative)',
                        marginBottom: 8,
                      }}
                    >
                      <AlertTriangle size={13} />
                      Console Errors
                    </div>
                    {state.domReport.consoleErrors.map((err, i) => (
                      <div key={`${err}-${i}`} className="mono" style={{ fontSize: 11.5, color: 'var(--text-secondary)', marginBottom: 4 }}>
                        {err}
                      </div>
                    ))}
                  </div>
                )}

                <div className="zeor-card" style={{ padding: 12 }}>
                  <div style={{ fontSize: 12, fontWeight: 500, color: 'var(--text-secondary)', marginBottom: 6 }}>
                    Live DOM Text Excerpt
                  </div>
                  <pre
                    className="mono"
                    style={{
                      margin: 0,
                      whiteSpace: 'pre-wrap',
                      fontSize: 11.5,
                      color: 'var(--text-primary)',
                      lineHeight: 1.5,
                    }}
                  >
                    {state.domReport.textExcerpt || '(no visible body text)'}
                  </pre>
                </div>
              </>
            ) : (
              <div style={{ color: 'var(--text-muted)', fontSize: 12.5 }}>
                No DOM telemetry captured yet for this session. Navigate to a URL or click Refresh above.
              </div>
            )}
          </div>
        )}

        {activeSubView === 'markdown' && (
          <div style={{ padding: '18px 24px', maxWidth: 880, margin: '0 auto' }}>
            <MarkdownMessage
              content={
                state.contentMarkdown ||
                state.domReport?.textExcerpt ||
                'No extracted Markdown or web search results yet.'
              }
            />
          </div>
        )}
      </div>

      {/* Bottom Action Timeline Strip */}
      {state.steps.length > 0 && (
        <div
          aria-label="AI Browsing Timeline"
          style={{
            borderTop: '1px solid var(--hairline)',
            background: 'var(--bg-deepest)',
            padding: '6px 10px',
            display: 'flex',
            alignItems: 'center',
            gap: 6,
            overflowX: 'auto',
            flexShrink: 0,
          }}
        >
          <span style={{ fontSize: 11, color: 'var(--text-muted)', flexShrink: 0 }}>
            Actions:
          </span>
          {state.steps.slice(-10).map((step, idx) => (
            <div
              key={step.id}
              title={step.statusDetail}
              style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 5,
                padding: '2px 8px',
                borderRadius: 4,
                border: '1px solid var(--hairline)',
                background: 'var(--bg-raised)',
                fontSize: 11,
                flexShrink: 0,
              }}
            >
              <span
                style={{
                  width: 6,
                  height: 6,
                  borderRadius: '50%',
                  background:
                    step.status === 'running'
                      ? 'var(--accent)'
                      : step.status === 'error'
                        ? 'var(--negative)'
                        : 'var(--positive)',
                }}
              />
              <span className="mono" style={{ color: 'var(--text-primary)' }}>
                {idx + 1}. {step.action}
              </span>
              {step.selector && (
                <span className="mono" style={{ color: 'var(--text-muted)', maxWidth: 120, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  {step.selector}
                </span>
              )}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
