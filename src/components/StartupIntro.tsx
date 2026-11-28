import { useEffect, useRef, useState } from 'react';
import { Check, Cpu, FolderGit2, TerminalSquare } from 'lucide-react';

interface StartupIntroProps {
  onComplete: () => void;
}

const BOOT_CHECKS = [
  { id: 'core', label: 'Rust core runtime initialized', icon: Cpu },
  { id: 'providers', label: 'Cloud & local model gateway ready', icon: FolderGit2 },
  { id: 'pty', label: 'Native PowerShell ConPTY host attached', icon: TerminalSquare },
];

export function StartupIntro({ onComplete }: StartupIntroProps) {
  const [zoomStarted, setZoomStarted] = useState(false);
  const [step, setStep] = useState(0);
  const [exiting, setExiting] = useState(false);
  const onCompleteRef = useRef(onComplete);
  onCompleteRef.current = onComplete;

  useEffect(() => {
    let cancelled = false;
    let raf1 = 0;
    let raf2 = 0;
    let tZoom = 0;

    // Wait for WebView first paint + Monaco bundle settle so frame 0 of the zoom is always visible
    raf1 = window.requestAnimationFrame(() => {
      raf2 = window.requestAnimationFrame(() => {
        tZoom = window.setTimeout(() => {
          if (!cancelled) setZoomStarted(true);
        }, 120);
      });
    });

    const t1 = window.setTimeout(() => setStep(1), 520);
    const t2 = window.setTimeout(() => setStep(2), 900);
    const t3 = window.setTimeout(() => setStep(3), 1280);
    const t4 = window.setTimeout(() => {
      setExiting(true);
      window.setTimeout(() => {
        if (!cancelled) onCompleteRef.current();
      }, 320);
    }, 2250);

    return () => {
      cancelled = true;
      window.cancelAnimationFrame(raf1);
      window.cancelAnimationFrame(raf2);
      window.clearTimeout(tZoom);
      window.clearTimeout(t1);
      window.clearTimeout(t2);
      window.clearTimeout(t3);
      window.clearTimeout(t4);
    };
  }, []);

  return (
    <div
      style={{
        height: '100%',
        width: '100%',
        background: 'var(--bg-deepest)',
        display: 'flex',
        alignItems: 'center',
        justifyContent: 'center',
        padding: 32,
        opacity: exiting ? 0 : 1,
        transform: exiting ? 'translateY(-6px)' : 'translateY(0)',
        transition: 'opacity 300ms var(--ease-zeor), transform 300ms var(--ease-zeor)',
      }}
    >
      <div
        className="zeor-card"
        style={{
          width: '100%',
          maxWidth: 440,
          borderRadius: 'var(--radius-xl)',
          padding: 'clamp(22px, 4vw, 34px)',
          display: 'flex',
          flexDirection: 'column',
          gap: 20,
        }}
      >
        <div
          style={{
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            textAlign: 'center',
            gap: 14,
          }}
        >
          <div
            className="anim-logo-zoom"
            data-testid="startup-logo-mark"
            data-zoom-started={zoomStarted ? 'true' : 'false'}
            style={{
              width: 76,
              height: 76,
              flexShrink: 0,
              borderRadius: 'var(--radius-xl)',
              background: 'var(--bg-deepest)',
              border: '1px solid var(--hairline-strong)',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
            }}
          >
            <svg width="42" height="42" viewBox="0 0 24 24" fill="none" aria-hidden="true">
              <path d="M5 6H19" stroke="#EDEDED" strokeWidth="2.2" strokeLinecap="square" />
              <path d="M18 7L6 17" stroke="#4F8FF7" strokeWidth="2.4" strokeLinecap="square" />
              <path d="M5 18H19" stroke="#EDEDED" strokeWidth="2.2" strokeLinecap="square" />
            </svg>
          </div>

          <div className="anim-enter anim-stagger-2" style={{ minWidth: 0 }}>
            <div className="zeor-display" style={{ fontSize: 22, fontWeight: 600 }}>
              Zeor IDE
            </div>
            <div style={{ fontSize: 13, color: 'var(--text-secondary)', marginTop: 2 }}>
              Rust-native agentic workspace
            </div>
          </div>
        </div>

        <div className="coding-rail coding-rail-active" aria-hidden="true" />

        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          {BOOT_CHECKS.map((item, idx) => {
            const Icon = item.icon;
            const ready = step > idx;
            return (
              <div
                key={item.id}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  height: 32,
                  padding: '0 12px',
                  borderRadius: 'var(--radius-md)',
                  background: ready ? 'var(--bg-raised)' : 'transparent',
                  border: '1px solid',
                  borderColor: ready ? 'var(--hairline)' : 'transparent',
                  opacity: ready ? 1 : 0.45,
                  transform: ready ? 'translateY(0)' : 'translateY(4px)',
                  transition: 'opacity 220ms var(--ease-zeor), transform 220ms var(--ease-zeor), background 220ms var(--ease-zeor)',
                }}
              >
                <div style={{ display: 'flex', alignItems: 'center', gap: 10 }}>
                  <Icon size={15} strokeWidth={1.5} color="var(--text-secondary)" />
                  <span style={{ fontSize: 13 }}>{item.label}</span>
                </div>
                {ready ? (
                  <Check size={14} strokeWidth={1.75} color="var(--positive)" />
                ) : (
                  <span className="mono" style={{ fontSize: 11, color: 'var(--text-muted)' }}>
                    wait
                  </span>
                )}
              </div>
            );
          })}
        </div>

        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
          <span className="mono" style={{ fontSize: 12, color: 'var(--text-muted)' }}>
            v0.1.3
          </span>
          <button
            type="button"
            className="btn btn-sm"
            onClick={() => {
              setExiting(true);
              window.setTimeout(() => onCompleteRef.current(), 180);
            }}
          >
            Continue
          </button>
        </div>
      </div>
    </div>
  );
}
