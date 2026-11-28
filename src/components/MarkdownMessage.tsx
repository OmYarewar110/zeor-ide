import { Fragment, useEffect, useId, useState, type ReactNode } from 'react';
import { Check, Code2, Copy, Eye, Maximize2, Minimize2, Table2 } from 'lucide-react';

interface MarkdownMessageProps {
  content: string;
  streaming?: boolean;
}

type MdBlock =
  | { kind: 'code'; lang: string; code: string }
  | { kind: 'heading'; level: 1 | 2 | 3 | 4; text: string }
  | { kind: 'ol'; items: string[] }
  | { kind: 'ul'; items: string[] }
  | { kind: 'quote'; lines: string[] }
  | { kind: 'table'; headers: string[]; rows: string[][] }
  | { kind: 'hr' }
  | { kind: 'paragraph'; lines: string[] };

let mermaidInitPromise: Promise<typeof import('mermaid').default> | null = null;

async function getMermaid() {
  if (!mermaidInitPromise) {
    mermaidInitPromise = import('mermaid').then((mod) => {
      const m = mod.default;
      m.initialize({
        startOnLoad: false,
        suppressErrorRendering: true,
        theme: 'base',
        securityLevel: 'strict',
        fontFamily: "Inter, 'Segoe UI', system-ui, sans-serif",
        themeVariables: {
          darkMode: true,
          background: '#0b0b0c',
          primaryColor: '#1e2636',
          primaryTextColor: '#ededed',
          primaryBorderColor: '#4f8ff7',
          lineColor: '#8fa3bf',
          secondaryColor: '#19191b',
          tertiaryColor: '#232325',
          edgeLabelBackground: '#141415',
          clusterBkg: '#141415',
          clusterBorder: '#32353d',
          titleColor: '#ededed',
          nodeTextColor: '#ededed',
          fontSize: '12px',
        },
        flowchart: {
          htmlLabels: false,
          curve: 'basis',
          nodeSpacing: 26,
          rankSpacing: 34,
        },
        sequence: {
          diagramMarginX: 10,
          diagramMarginY: 10,
          actorMargin: 28,
          boxMargin: 6,
        },
      });
      return m;
    });
  }
  return mermaidInitPromise;
}

export function sanitizeSvg(rawSvg: string): string {
  return rawSvg
    .replace(/<script[\s\S]*?<\/script>/gi, '')
    .replace(/<foreignObject[\s\S]*?<\/foreignObject>/gi, '')
    .replace(/\son[a-z]+\s*=\s*(?:"[^"]*"|'[^']*'|[^\s>]+)/gi, '')
    .replace(/javascript:/gi, '');
}

/** Auto-quote unquoted Mermaid flowchart node labels containing special syntax chars like `()`, `:`, `/`. */
export function sanitizeMermaidFlowchartLabels(raw: string): string {
  const lines = raw.replace(/\r\n/g, '\n').split('\n');
  const firstNonEmpty = lines.find((l) => l.trim().length > 0)?.trim() ?? '';
  if (!/^(?:flowchart|graph)\b/i.test(firstNonEmpty)) {
    return raw;
  }

  return lines
    .map((line) => {
      const trimmed = line.trim();
      if (!trimmed || trimmed.startsWith('%%')) return line;
      let updated = line.replace(
        /(\b[A-Za-z0-9_.-]+)\[([^\]\n]+)\]/g,
        (full, nodeId: string, label: string) => {
          const inner = label.trim();
          if (
            !inner ||
            inner.startsWith('"') ||
            inner.startsWith('`') ||
            inner.startsWith('[') ||
            inner.startsWith('(') ||
            inner.startsWith('/') ||
            inner.startsWith('\\')
          ) {
            return full;
          }
          if (/[():/<>&,;{}]/.test(inner)) {
            return `${nodeId}["${inner.replace(/"/g, "'")}"]`;
          }
          return full;
        },
      );
      updated = updated.replace(
        /(\b[A-Za-z0-9_.-]+)\{([^}\n]+)\}/g,
        (full, nodeId: string, label: string) => {
          const inner = label.trim();
          if (!inner || inner.startsWith('"') || inner.startsWith('{') || inner.startsWith('`')) {
            return full;
          }
          if (/[():/<>&,;]/.test(inner)) {
            return `${nodeId}{"${inner.replace(/"/g, "'")}"}`;
          }
          return full;
        },
      );
      return updated;
    })
    .join('\n');
}

export function MarkdownMessage({ content, streaming = false }: MarkdownMessageProps) {
  const blocks = parseMarkdownBlocks(content);

  return (
    <div className="zeor-md">
      {blocks.map((block, idx) => {
        const isLast = idx === blocks.length - 1;
        const caret = streaming && isLast && block.kind !== 'code' && block.kind !== 'hr';
        return (
          <div key={idx} className="anim-block" style={{ animationDelay: `${Math.min(idx, 6) * 20}ms`, minWidth: 0 }}>
            {renderBlock(block, caret, streaming && isLast)}
          </div>
        );
      })}
      {streaming && blocks.length === 0 && <span className="zeor-stream-caret" aria-hidden="true" />}
    </div>
  );
}

function renderBlock(block: MdBlock, showCaret: boolean, isStreamingLastBlock: boolean): ReactNode {
  switch (block.kind) {
    case 'code': {
      const lang = block.lang.toLowerCase();
      if (lang === 'mermaid') {
        return <MermaidDiagramBlock code={block.code} streaming={isStreamingLastBlock} />;
      }
      if (lang === 'svg' || (lang === 'xml' && block.code.trim().startsWith('<svg'))) {
        return <SvgDiagramBlock code={block.code} />;
      }
      return <CodeBlock lang={block.lang} code={block.code} />;
    }
    case 'heading': {
      const Tag = (`h${block.level}` as 'h1' | 'h2' | 'h3' | 'h4');
      return (
        <Tag>
          {renderInline(block.text)}
          {showCaret && <span className="zeor-stream-caret" aria-hidden="true" />}
        </Tag>
      );
    }
    case 'ul':
      return (
        <ul>
          {block.items.map((item, i) => (
            <li key={i}>
              {renderInline(item)}
              {showCaret && i === block.items.length - 1 && (
                <span className="zeor-stream-caret" aria-hidden="true" />
              )}
            </li>
          ))}
        </ul>
      );
    case 'ol':
      return (
        <ol>
          {block.items.map((item, i) => (
            <li key={i}>
              {renderInline(item)}
              {showCaret && i === block.items.length - 1 && (
                <span className="zeor-stream-caret" aria-hidden="true" />
              )}
            </li>
          ))}
        </ol>
      );
    case 'quote':
      return (
        <blockquote>
          {block.lines.map((line, i) => (
            <div key={i}>{renderInline(line)}</div>
          ))}
          {showCaret && <span className="zeor-stream-caret" aria-hidden="true" />}
        </blockquote>
      );
    case 'table':
      return <MarkdownTable headers={block.headers} rows={block.rows} />;
    case 'hr':
      return <hr />;
    case 'paragraph':
      return (
        <p>
          {block.lines.map((line, i) => (
            <Fragment key={i}>
              {i > 0 && <br />}
              {renderInline(line)}
            </Fragment>
          ))}
          {showCaret && <span className="zeor-stream-caret" aria-hidden="true" />}
        </p>
      );
  }
}

function classifyColumn(header: string, colIdx: number, rows: string[][]): 'zeor-col-compact' | 'zeor-col-regular' | 'zeor-col-wide' {
  const h = header.trim().toLowerCase();
  const isIndexHeader = h === '#' || h === 'no' || h === 'no.' || h === 'id' || h === 'rank';
  const colValues = rows.map((r) => (r[colIdx] ?? '').trim());
  const maxLen = colValues.reduce((m, v) => Math.max(m, v.replace(/\[([^\]]+)\]\([^)]+\)/g, '$1').length), 0);

  if (isIndexHeader || (colValues.length > 0 && maxLen <= 6 && h.length <= 8 && !colValues.some((v) => v.includes(' ')))) {
    return 'zeor-col-compact';
  }
  if (
    maxLen > 42 ||
    h.includes('detail') ||
    h.includes('summary') ||
    h.includes('description') ||
    h.includes('notes') ||
    h.includes('impact')
  ) {
    return 'zeor-col-wide';
  }
  return 'zeor-col-regular';
}

function MarkdownTable({ headers, rows }: { headers: string[]; rows: string[][] }) {
  const [copied, setCopied] = useState(false);

  const normalizedRows = rows.map((row) =>
    headers.map((_, colIdx) => row[colIdx] ?? ''),
  );
  const colClasses = headers.map((h, i) => classifyColumn(h, i, normalizedRows));

  const copyMarkdownTable = async () => {
    const md = [
      `| ${headers.join(' | ')} |`,
      `| ${headers.map(() => '---').join(' | ')} |`,
      ...normalizedRows.map((r) => `| ${r.join(' | ')} |`),
    ].join('\n');
    try {
      await navigator.clipboard.writeText(md);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1200);
    } catch {
      // Clipboard unavailable in test environment
    }
  };

  return (
    <div className="zeor-table-card" role="region" aria-label="Markdown table">
      <div className="zeor-table-bar">
        <span className="mono" style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
          <Table2 size={11} strokeWidth={1.6} color="var(--accent)" />
          <span>
            {normalizedRows.length} {normalizedRows.length === 1 ? 'row' : 'rows'} · {headers.length} cols
          </span>
        </span>
        <button
          type="button"
          onClick={() => void copyMarkdownTable()}
          aria-label="Copy markdown table"
          style={{
            background: 'transparent',
            border: 'none',
            padding: 0,
            display: 'inline-flex',
            alignItems: 'center',
            gap: 4,
            fontSize: 11,
            color: copied ? 'var(--positive)' : 'var(--text-muted)',
          }}
        >
          {copied ? <Check size={11} strokeWidth={1.7} /> : <Copy size={11} strokeWidth={1.5} />}
          <span>{copied ? 'copied' : 'copy'}</span>
        </button>
      </div>
      <div className="zeor-table-scroll">
        <table>
          <thead>
            <tr>
              {headers.map((h, i) => (
                <th key={i} className={colClasses[i]}>
                  {renderInline(h)}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {normalizedRows.map((row, rIdx) => (
              <tr key={rIdx}>
                {row.map((cell, cIdx) => (
                  <td key={cIdx} className={colClasses[cIdx]}>
                    {renderInline(cell)}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}

function MermaidDiagramBlock({ code, streaming }: { code: string; streaming: boolean }) {
  const rawId = useId();
  const safeId = `zeor_mmd_${rawId.replace(/[^a-zA-Z0-9_]/g, '')}`;
  const [svgHtml, setSvgHtml] = useState<string | null>(null);
  const [renderFailed, setRenderFailed] = useState(false);
  const [showSource, setShowSource] = useState(false);
  const [fitToWidth, setFitToWidth] = useState(true);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    const trimmed = code.trim();
    if (!trimmed || streaming) return;

    let cancelled = false;
    const renderDiagram = async () => {
      const mermaid = await getMermaid();
      const sanitized = sanitizeMermaidFlowchartLabels(trimmed);
      const candidates = sanitized !== trimmed ? [trimmed, sanitized] : [trimmed];

      for (let i = 0; i < candidates.length; i++) {
        const candidate = candidates[i];
        const renderId = `${safeId}_${Date.now()}_${i}`;
        try {
          await mermaid.parse(candidate);
          const { svg } = await mermaid.render(renderId, candidate);
          if (
            svg.includes('Syntax error in text') ||
            svg.includes('aria-roledescription="error"')
          ) {
            continue;
          }
          if (!cancelled) {
            setSvgHtml(sanitizeSvg(svg));
            setRenderFailed(false);
          }
          return;
        } catch {
          // Try next sanitized candidate or fall back cleanly to source preview
        } finally {
          const orphan = typeof document !== 'undefined' ? document.getElementById(`d${renderId}`) : null;
          orphan?.remove();
        }
      }

      if (!cancelled) {
        setSvgHtml(null);
        setRenderFailed(true);
      }
    };
    void renderDiagram();

    return () => {
      cancelled = true;
    };
  }, [code, safeId, streaming]);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1200);
    } catch {
      // Clipboard unavailable in restricted browser tests
    }
  };

  const showingDiagram = Boolean(svgHtml) && !showSource && !streaming;

  return (
    <div className="zeor-diagram-card" role="region" aria-label="Mermaid diagram">
      <div className="zeor-table-bar">
        <span className="mono" style={{ color: 'var(--text-secondary)' }}>
          diagram · mermaid
        </span>
        <div style={{ display: 'inline-flex', alignItems: 'center', gap: 10 }}>
          {svgHtml && (
            <>
              <button
                type="button"
                onClick={() => setFitToWidth((v) => !v)}
                aria-label={fitToWidth ? 'Actual size diagram' : 'Fit diagram to panel'}
                style={{
                  background: 'transparent',
                  border: 'none',
                  padding: 0,
                  display: 'inline-flex',
                  alignItems: 'center',
                  gap: 4,
                  fontSize: 11,
                  color: 'var(--text-muted)',
                }}
              >
                {fitToWidth ? <Maximize2 size={11} /> : <Minimize2 size={11} />}
                <span>{fitToWidth ? '100%' : 'fit'}</span>
              </button>
              <button
                type="button"
                onClick={() => setShowSource((v) => !v)}
                aria-label={showSource ? 'Show rendered diagram' : 'Show diagram source'}
                style={{
                  background: 'transparent',
                  border: 'none',
                  padding: 0,
                  display: 'inline-flex',
                  alignItems: 'center',
                  gap: 4,
                  fontSize: 11,
                  color: showSource ? 'var(--accent)' : 'var(--text-muted)',
                }}
              >
                {showSource ? <Eye size={11} /> : <Code2 size={11} />}
                <span>{showSource ? 'diagram' : 'source'}</span>
              </button>
            </>
          )}
          <button
            type="button"
            onClick={() => void handleCopy()}
            aria-label="Copy diagram source"
            style={{
              background: 'transparent',
              border: 'none',
              padding: 0,
              display: 'inline-flex',
              alignItems: 'center',
              gap: 4,
              fontSize: 11,
              color: copied ? 'var(--positive)' : 'var(--text-muted)',
            }}
          >
            {copied ? <Check size={11} strokeWidth={1.7} /> : <Copy size={11} strokeWidth={1.5} />}
            <span>{copied ? 'copied' : 'copy'}</span>
          </button>
        </div>
      </div>

      {showingDiagram && svgHtml ? (
        <div className={`zeor-diagram-stage ${fitToWidth ? 'zeor-diagram-fit' : ''}`}>
          <div style={{ width: '100%', display: 'flex', justifyContent: 'center' }} dangerouslySetInnerHTML={{ __html: svgHtml }} />
        </div>
      ) : (
        <pre
          className="mono"
          style={{
            margin: 0,
            padding: '8px 10px',
            fontSize: 11.5,
            lineHeight: '17px',
            overflowX: 'auto',
            color: 'var(--text-secondary)',
            whiteSpace: 'pre',
          }}
        >
          <code>{code}</code>
          {renderFailed && !streaming && (
            <div style={{ marginTop: 6, fontSize: 10.5, color: 'var(--text-muted)', whiteSpace: 'normal' }}>
              Showing source preview.
            </div>
          )}
        </pre>
      )}
    </div>
  );
}

function SvgDiagramBlock({ code }: { code: string }) {
  const [showSource, setShowSource] = useState(false);
  const [copied, setCopied] = useState(false);
  const cleaned = sanitizeSvg(code.trim());
  const looksLikeSvg = cleaned.startsWith('<svg') && cleaned.includes('</svg>');

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1200);
    } catch {
      // Clipboard unavailable in restricted browser tests
    }
  };

  return (
    <div className="zeor-diagram-card" role="region" aria-label="SVG diagram">
      <div className="zeor-table-bar">
        <span className="mono" style={{ color: 'var(--text-secondary)' }}>
          diagram · svg
        </span>
        <div style={{ display: 'inline-flex', alignItems: 'center', gap: 10 }}>
          {looksLikeSvg && (
            <button
              type="button"
              onClick={() => setShowSource((v) => !v)}
              aria-label={showSource ? 'Show SVG graphic' : 'Show SVG source'}
              style={{
                background: 'transparent',
                border: 'none',
                padding: 0,
                display: 'inline-flex',
                alignItems: 'center',
                gap: 4,
                fontSize: 11,
                color: showSource ? 'var(--accent)' : 'var(--text-muted)',
              }}
            >
              {showSource ? <Eye size={11} /> : <Code2 size={11} />}
              <span>{showSource ? 'diagram' : 'source'}</span>
            </button>
          )}
          <button
            type="button"
            onClick={() => void handleCopy()}
            aria-label="Copy SVG source"
            style={{
              background: 'transparent',
              border: 'none',
              padding: 0,
              display: 'inline-flex',
              alignItems: 'center',
              gap: 4,
              fontSize: 11,
              color: copied ? 'var(--positive)' : 'var(--text-muted)',
            }}
          >
            {copied ? <Check size={11} strokeWidth={1.7} /> : <Copy size={11} strokeWidth={1.5} />}
            <span>{copied ? 'copied' : 'copy'}</span>
          </button>
        </div>
      </div>

      {looksLikeSvg && !showSource ? (
        <div className="zeor-diagram-stage zeor-diagram-fit">
          <div style={{ width: '100%', display: 'flex', justifyContent: 'center' }} dangerouslySetInnerHTML={{ __html: cleaned }} />
        </div>
      ) : (
        <pre
          className="mono"
          style={{
            margin: 0,
            padding: '8px 10px',
            fontSize: 11.5,
            lineHeight: '17px',
            overflowX: 'auto',
            color: 'var(--text-primary)',
            whiteSpace: 'pre-wrap',
          }}
        >
          <code>{code}</code>
        </pre>
      )}
    </div>
  );
}

function CodeBlock({ lang, code }: { lang: string; code: string }) {
  const [copied, setCopied] = useState(false);

  const lowerLang = lang.toLowerCase();
  const isDiagramAscii =
    ['ascii', 'diagram', 'box', 'tree', 'art', 'flow'].includes(lowerLang) ||
    /[┌┐└┘├┤┬┴┼─│═║╔╗╚╝▼►◄▲]/.test(code);

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1200);
    } catch {
      // Clipboard unavailable in restricted browser tests
    }
  };

  return (
    <div
      style={{
        borderRadius: 'var(--radius-sm)',
        border: '1px solid var(--hairline)',
        background: '#0b0b0c',
        overflow: 'hidden',
        maxWidth: '100%',
      }}
    >
      <div
        style={{
          display: 'flex',
          justifyContent: 'space-between',
          alignItems: 'center',
          padding: '4px 8px',
          background: 'var(--bg-deepest)',
          borderBottom: '1px solid var(--hairline)',
          fontSize: 11,
          color: 'var(--text-muted)',
        }}
      >
        <span className="mono">{lang || (isDiagramAscii ? 'diagram' : 'text')}</span>
        <button
          type="button"
          onClick={() => void handleCopy()}
          aria-label="Copy code block"
          style={{
            background: 'transparent',
            border: 'none',
            padding: 0,
            display: 'inline-flex',
            alignItems: 'center',
            gap: 4,
            fontSize: 11,
            color: copied ? 'var(--positive)' : 'var(--text-muted)',
          }}
        >
          {copied ? <Check size={11} strokeWidth={1.7} /> : <Copy size={11} strokeWidth={1.5} />}
          <span>{copied ? 'copied' : 'copy'}</span>
        </button>
      </div>
      <pre
        className="mono"
        style={{
          margin: 0,
          padding: '8px 10px',
          fontSize: isDiagramAscii ? 11 : 11.5,
          lineHeight: isDiagramAscii ? '15px' : '17px',
          overflowX: 'auto',
          color: 'var(--text-primary)',
          whiteSpace: isDiagramAscii ? 'pre' : 'pre-wrap',
        }}
      >
        <code>{code}</code>
      </pre>
    </div>
  );
}

function parseMarkdownBlocks(raw: string): MdBlock[] {
  const lines = raw.replace(/\r\n/g, '\n').split('\n');
  const blocks: MdBlock[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();

    if (!trimmed) {
      i++;
      continue;
    }

    // Fenced code block (``` or ~~~) — handles open/streaming blocks cleanly
    if (trimmed.startsWith('```') || trimmed.startsWith('~~~')) {
      const fence = trimmed.startsWith('```') ? '```' : '~~~';
      const lang = trimmed.slice(fence.length).trim();
      const codeLines: string[] = [];
      i++;
      while (i < lines.length && !lines[i].trim().startsWith(fence)) {
        codeLines.push(lines[i]);
        i++;
      }
      if (i < lines.length && lines[i].trim().startsWith(fence)) {
        i++;
      }
      blocks.push({ kind: 'code', lang, code: codeLines.join('\n') });
      continue;
    }

    // Bare inline SVG block in Markdown
    if (trimmed.startsWith('<svg')) {
      const svgLines: string[] = [line];
      if (!trimmed.includes('</svg>')) {
        i++;
        while (i < lines.length) {
          svgLines.push(lines[i]);
          if (lines[i].includes('</svg>')) {
            i++;
            break;
          }
          i++;
        }
      } else {
        i++;
      }
      blocks.push({ kind: 'code', lang: 'svg', code: svgLines.join('\n') });
      continue;
    }

    // Horizontal rule
    if (/^(-{3,}|\*{3,}|_{3,})$/.test(trimmed)) {
      blocks.push({ kind: 'hr' });
      i++;
      continue;
    }

    // ATX Headings (# .. ####)
    const headingMatch = trimmed.match(/^(#{1,4})\s+(.*)$/);
    if (headingMatch) {
      const level = Math.min(4, headingMatch[1].length) as 1 | 2 | 3 | 4;
      blocks.push({ kind: 'heading', level, text: headingMatch[2] });
      i++;
      continue;
    }

    // Markdown table
    if (
      trimmed.includes('|') &&
      i + 1 < lines.length &&
      /^\s*\|?[\s:-]+\|[\s|:-]*$/.test(lines[i + 1])
    ) {
      const headers = splitTableRow(trimmed);
      i += 2;
      const rows: string[][] = [];
      while (i < lines.length && lines[i].trim().includes('|')) {
        rows.push(splitTableRow(lines[i]));
        i++;
      }
      blocks.push({ kind: 'table', headers, rows });
      continue;
    }

    // Blockquote
    if (trimmed.startsWith('>')) {
      const quoteLines: string[] = [];
      while (i < lines.length && lines[i].trim().startsWith('>')) {
        quoteLines.push(lines[i].trim().replace(/^>\s?/, ''));
        i++;
      }
      blocks.push({ kind: 'quote', lines: quoteLines });
      continue;
    }

    // Unordered list
    if (/^[-*+]\s+/.test(trimmed)) {
      const items: string[] = [];
      while (i < lines.length && /^\s*[-*+]\s+/.test(lines[i])) {
        items.push(lines[i].trim().replace(/^[-*+]\s+/, ''));
        i++;
      }
      blocks.push({ kind: 'ul', items });
      continue;
    }

    // Ordered list
    if (/^\d+\.\s+/.test(trimmed)) {
      const items: string[] = [];
      while (i < lines.length && /^\s*\d+\.\s+/.test(lines[i])) {
        items.push(lines[i].trim().replace(/^\d+\.\s+/, ''));
        i++;
      }
      blocks.push({ kind: 'ol', items });
      continue;
    }

    // Paragraph (consumes lines until blank line or next block marker)
    const paraLines: string[] = [];
    while (i < lines.length) {
      const cur = lines[i].trim();
      if (
        !cur ||
        cur.startsWith('```') ||
        cur.startsWith('~~~') ||
        cur.startsWith('<svg') ||
        cur.startsWith('>') ||
        /^#{1,4}\s+/.test(cur) ||
        /^[-*+]\s+/.test(cur) ||
        /^\d+\.\s+/.test(cur) ||
        /^(-{3,}|\*{3,}|_{3,})$/.test(cur)
      ) {
        break;
      }
      paraLines.push(lines[i]);
      i++;
    }
    blocks.push({ kind: 'paragraph', lines: paraLines });
  }

  return blocks;
}

function splitTableRow(row: string): string[] {
  return row
    .trim()
    .replace(/^\|/, '')
    .replace(/\|$/, '')
    .split('|')
    .map((cell) => cell.trim());
}

function renderInline(text: string): ReactNode[] {
  const out: ReactNode[] = [];
  const pattern =
    /(`[^`\n]+`|\*\*[^*\n]+\*\*|__[^_\n]+__|~~[^~\n]+~~|\*[^*\n]+\*|\[[^\]\n]+\]\((?:https?:\/\/|file:\/\/\/)[^)\s]+\)|https?:\/\/[^\s)]+|file:\/\/\/[^\s)]+)/g;

  let lastIndex = 0;
  let match: RegExpExecArray | null;
  let key = 0;

  while ((match = pattern.exec(text)) !== null) {
    if (match.index > lastIndex) {
      out.push(<Fragment key={key++}>{text.slice(lastIndex, match.index)}</Fragment>);
    }
    const token = match[0];
    if (token.startsWith('`') && token.endsWith('`')) {
      out.push(
        <code key={key++} className="zeor-inline-code">
          {token.slice(1, -1)}
        </code>,
      );
    } else if (
      (token.startsWith('**') && token.endsWith('**')) ||
      (token.startsWith('__') && token.endsWith('__'))
    ) {
      out.push(
        <strong key={key++} style={{ color: '#ffffff', fontWeight: 600 }}>
          {renderInline(token.slice(2, -2))}
        </strong>,
      );
    } else if (token.startsWith('~~') && token.endsWith('~~')) {
      out.push(<del key={key++}>{renderInline(token.slice(2, -2))}</del>);
    } else if (token.startsWith('*') && token.endsWith('*')) {
      out.push(<em key={key++}>{renderInline(token.slice(1, -1))}</em>);
    } else if (token.startsWith('[')) {
      const m = token.match(/^\[([^\]]+)\]\(([^)]+)\)$/);
      if (m) {
        out.push(
          <a key={key++} href={m[2]} target="_blank" rel="noreferrer">
            {m[1]}
          </a>,
        );
      } else {
        out.push(<Fragment key={key++}>{token}</Fragment>);
      }
    } else if (token.startsWith('http://') || token.startsWith('https://') || token.startsWith('file:///')) {
      out.push(
        <a key={key++} href={token} target="_blank" rel="noreferrer">
          {token}
        </a>,
      );
    }
    lastIndex = pattern.lastIndex;
  }

  if (lastIndex < text.length) {
    out.push(<Fragment key={key++}>{text.slice(lastIndex)}</Fragment>);
  }
  return out;
}
