const PREVIEW_PANES = {
  editor: {
    tab: 'EditorPane.tsx',
    breadcrumbs: 'src > components > EditorPane.tsx',
    statusLeft: 'main  |  TypeScript React  |  Spaces: 2',
    statusRight: 'Ln 184, Col 22  |  Word Wrap: Off  |  Minimap: Off',
    code: [
      '<span class="code-dim">181</span>  <span class="code-accent">const</span> supportsToggle = activeKind === <span class="code-ok">\'html\'</span> || activeKind === <span class="code-ok">\'markdown\'</span> || activeKind === <span class="code-ok">\'svg\'</span>;',
      '<span class="code-dim">182</span>  <span class="code-accent">const</span> monacoEditorRef = useRef&lt;Parameters&lt;OnMount&gt;[0] | null&gt;(null);',
      '<span class="code-dim">183</span>',
      '<span class="code-dim">184</span>  useEffect(() =&gt; {',
      '<span class="code-dim">185</span>    <span class="code-accent">if</span> (monacoReady) <span class="code-accent">return</span>;',
      '<span class="code-dim">186</span>    <span class="code-accent">void</span> import(<span class="code-ok">\'../lib/monacoSetup\'</span>).then((m) =&gt; {',
      '<span class="code-dim">187</span>      m.initMonacoLocalWorkers();',
      '<span class="code-dim">188</span>      setMonacoReady(<span class="code-accent">true</span>);',
      '<span class="code-dim">189</span>    });',
      '<span class="code-dim">190</span>  }, [monacoReady]);',
    ].join('\n'),
    chatUser: 'Open EditorPane.tsx line 184 and jump cleanly with Ctrl+G.',
    chatAgent: 'Loaded lazy Monaco workers (103 KB entry JS) and scrolled EditorPane.tsx to Ln 184.',
    diffFile: 'src/components/EditorPane.tsx',
    diffStats: { plus: '+17', minus: '-4' },
  },
  previews: {
    tab: 'architecture.md',
    breadcrumbs: 'spec > architecture.md  |  Split Preview',
    statusLeft: 'main  |  Markdown  |  GFM + Mermaid + KaTeX',
    statusRight: 'Split View  |  Sanitized SVG Active',
    code: [
      '<span class="code-dim"># Zeor Core Pipeline</span>',
      '',
      '<span class="code-accent">```mermaid</span>',
      'flowchart LR',
      '  UI[React 19 Shell] --&gt; IPC[Tauri v2 Commands]',
      '  IPC --&gt; CORE[zeor-core Rust Engine]',
      '  CORE --&gt; PTY[ConPTY Terminal]',
      '  CORE --&gt; RAG[Separated Vector RAG]',
      '<span class="code-accent">```</span>',
      '',
      'Supports live HTML web frames, PDF embeds, images, video, and audio.',
    ].join('\n'),
    chatUser: 'Preview HTML, Markdown diagrams, and PDFs without leaving the editor.',
    chatAgent: 'Rendered split Code / Live Preview mode with sanitized SVG and responsive GFM table.',
    diffFile: 'spec/architecture.md',
    diffStats: { plus: '+24', minus: '-2' },
  },
  rag: {
    tab: 'evolve/mod.rs',
    breadcrumbs: 'src-tauri > zeor-core > src > evolve > mod.rs',
    statusLeft: 'main  |  Rust  |  Vector RAG: Isolated',
    statusRight: 'Skills: 14  |  Tools: 6  |  Harness: 9',
    code: [
      '<span class="code-dim">01</span>  <span class="code-accent">pub struct</span> EvolveEngine {',
      '<span class="code-dim">02</span>      skills_path: PathBuf,    <span class="code-dim">// .zeor/vectors/skills_vector.json</span>',
      '<span class="code-dim">03</span>      tools_path: PathBuf,     <span class="code-dim">// .zeor/vectors/tools_vector.json</span>',
      '<span class="code-dim">04</span>      harness_path: PathBuf,   <span class="code-dim">// .zeor/vectors/harness_vector.json</span>',
      '<span class="code-dim">05</span>  }',
      '<span class="code-dim">06</span>',
      '<span class="code-dim">07</span>  <span class="code-accent">pub fn</span> retrieve_budgeted(&amp;self, query: &amp;str, token_budget: usize) -&gt; ContextSlice {',
      '<span class="code-dim">08</span>      <span class="code-ok">// Ranked semantic retrieval prevents context window bloat</span>',
      '<span class="code-dim">09</span>      self.score_separated_vectors(query, token_budget)',
      '<span class="code-dim">10</span>  }',
    ].join('\n'),
    chatUser: 'Show how learned skills and custom tools stay separated from runtime patterns.',
    chatAgent: 'Each vector store is persisted independently and can be reset individually or together in Settings.',
    diffFile: 'src-tauri/zeor-core/src/evolve/mod.rs',
    diffStats: { plus: '+42', minus: '-0' },
  },
  vision: {
    tab: 'vision/browser.rs',
    breadcrumbs: 'src-tauri > zeor-core > src > vision > browser.rs',
    statusLeft: 'main  |  Rust  |  Harness CDP + Local Vision',
    statusRight: 'Old/New/Combined/User Screenshot RAG',
    code: [
      '<span class="code-dim">01</span>  <span class="code-accent">pub fn</span> inspect_harness_page(&amp;mut self, url: &amp;str) -&gt; ZeorResult&lt;VisionCapture&gt; {',
      '<span class="code-dim">02</span>      <span class="code-accent">let</span> frame = self.cdp_browser.navigate_and_capture(url)?;',
      '<span class="code-dim">03</span>      <span class="code-accent">let</span> params = self.adaptive_device_profile(); <span class="code-dim">// CPU/GPU tuned</span>',
      '<span class="code-dim">04</span>      <span class="code-accent">let</span> ocr = self.vision_worker.analyze(&amp;frame.png_path, &amp;params)?;',
      '<span class="code-dim">05</span>      self.rag.index_capture(CaptureBucket::New, &amp;frame, &amp;ocr)?;',
      '<span class="code-dim">06</span>      Ok(ocr)',
      '<span class="code-dim">07</span>  }',
    ].join('\n'),
    chatUser: 'Verify the running app screenshot and compare with the prior state.',
    chatAgent: 'Captured in-harness browser frame, tuned CPU/GPU parameters, and compared Old vs New in Screenshot RAG.',
    diffFile: 'src-tauri/zeor-core/src/vision/browser.rs',
    diffStats: { plus: '+31', minus: '-6' },
  },
};

const SHORTCUTS = [
  { keys: ['Ctrl', 'Shift', 'P'], alt: ['F1'], action: 'Open Command Palette (commands and shortcuts)', scope: 'Global' },
  { keys: ['Ctrl', 'P'], action: 'Quick Open any file in workspace', scope: 'Workspace' },
  { keys: ['Ctrl', 'G'], action: 'Go to Line in active editor file', scope: 'Editor' },
  { keys: ['Ctrl', 'Shift', 'F'], action: 'Focus File Explorer search input', scope: 'Explorer' },
  { keys: ['Ctrl', 'B'], action: 'Toggle File Explorer sidebar', scope: 'Layout' },
  { keys: ['Ctrl', '`'], action: 'Toggle integrated ConPTY terminal dock', scope: 'Terminal' },
  { keys: ['Ctrl', 'M'], action: 'Toggle editor minimap', scope: 'Editor' },
  { keys: ['Alt', 'Z'], action: 'Toggle editor word wrap', scope: 'Editor' },
  { keys: ['Ctrl', 'S'], action: 'Save active file', scope: 'Editor' },
  { keys: ['Ctrl', 'W'], action: 'Close active editor tab', scope: 'Editor' },
  { keys: ['Ctrl', ','], action: 'Open Settings & Agent Memory Reset', scope: 'Global' },
  { keys: ['Ctrl', 'Shift', 'M'], action: 'Open Skill, RAG Vector & MCP Manager', scope: 'Agent' },
  { keys: ['Ctrl', 'Shift', 'G'], action: 'Open Git Workbench & Turn Checkpoints', scope: 'Source Control' },
];

function initWorkbenchTabs() {
  const buttons = document.querySelectorAll('.ide-mode-btn');
  const tabEl = document.getElementById('ide-active-tab');
  const crumbsEl = document.getElementById('ide-breadcrumbs');
  const codeEl = document.getElementById('ide-code-content');
  const statusLeftEl = document.getElementById('ide-status-left');
  const statusRightEl = document.getElementById('ide-status-right');
  const chatUserEl = document.getElementById('ide-chat-user');
  const chatAgentEl = document.getElementById('ide-chat-agent');
  const diffFileEl = document.getElementById('ide-diff-file');
  const diffPlusEl = document.getElementById('ide-diff-plus');
  const diffMinusEl = document.getElementById('ide-diff-minus');

  const renderMode = (key) => {
    const data = PREVIEW_PANES[key];
    if (!data) return;
    tabEl.textContent = data.tab;
    crumbsEl.textContent = data.breadcrumbs;
    codeEl.innerHTML = data.code;
    statusLeftEl.textContent = data.statusLeft;
    statusRightEl.textContent = data.statusRight;
    chatUserEl.textContent = data.chatUser;
    chatAgentEl.textContent = data.chatAgent;
    diffFileEl.textContent = data.diffFile;
    diffPlusEl.textContent = data.diffStats.plus;
    diffMinusEl.textContent = data.diffStats.minus;
  };

  buttons.forEach((btn) => {
    btn.addEventListener('click', () => {
      buttons.forEach((b) => b.classList.remove('is-active'));
      btn.classList.add('is-active');
      renderMode(btn.getAttribute('data-pane'));
    });
  });

  renderMode('editor');
}

function initShortcuts() {
  const input = document.getElementById('shortcut-filter');
  const tbody = document.getElementById('shortcut-rows');

  const renderRows = (query) => {
    const q = query.trim().toLowerCase();
    const list = SHORTCUTS.filter((item) => {
      if (!q) return true;
      const joined = `${item.keys.join(' ')} ${(item.alt || []).join(' ')} ${item.action} ${item.scope}`.toLowerCase();
      return joined.includes(q);
    });

    tbody.innerHTML = list
      .map((item) => {
        const keyHtml = item.keys.map((k) => `<kbd class="keycap">${k}</kbd>`).join(' + ');
        const altHtml = item.alt
          ? ` <span class="code-dim">/</span> ${item.alt.map((k) => `<kbd class="keycap">${k}</kbd>`).join('')}`
          : '';
        return `
          <tr>
            <td>${keyHtml}${altHtml}</td>
            <td>${item.action}</td>
            <td class="mono code-dim">${item.scope}</td>
          </tr>
        `;
      })
      .join('');
  };

  input.addEventListener('input', (e) => renderRows(e.target.value));
  renderRows('');
}

function initCopyButtons() {
  document.querySelectorAll('.copy-btn').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const targetId = btn.getAttribute('data-copy-target');
      const code = document.getElementById(targetId)?.textContent?.trim();
      if (!code) return;
      try {
        await navigator.clipboard.writeText(code);
        const orig = btn.textContent;
        btn.textContent = 'Copied';
        setTimeout(() => {
          btn.textContent = orig;
        }, 1600);
      } catch {
        // Clipboard API unavailable in restricted context
      }
    });
  });
}

document.addEventListener('DOMContentLoaded', () => {
  initWorkbenchTabs();
  initShortcuts();
  initCopyButtons();
});
