export type FilePreviewKind =
  | 'text'
  | 'html'
  | 'markdown'
  | 'svg'
  | 'image'
  | 'pdf'
  | 'video'
  | 'audio';

export interface OpenTab {
  path: string;
  content: string;
  savedContent: string;
  binaryBase64?: string;
  mimeType?: string;
  sizeBytes?: number;
}

export const AI_BROWSER_TAB_PATH = '__zeor_ai_browser__';

export interface BrowserDomSnapshot {
  url?: string;
  title?: string;
  textExcerpt?: string;
  interactiveCount?: number;
  brokenImages?: number;
  horizontalOverflowPx?: number;
  consoleErrors?: string[];
}

export interface BrowserTimelineStep {
  id: string;
  action: string;
  status: 'running' | 'done' | 'error';
  url: string;
  title: string;
  selector?: string | null;
  textPreview?: string | null;
  statusDetail: string;
  modelLabel: string;
  timestamp: string;
}

export interface AiBrowserState {
  isOpen: boolean;
  isBrowsing: boolean;
  activeSubView: 'viewport' | 'iframe' | 'dom' | 'markdown';
  action: string;
  url: string;
  title: string;
  selector?: string | null;
  textPreview?: string | null;
  statusDetail: string;
  screenshotBase64?: string | null;
  domReport?: BrowserDomSnapshot | null;
  contentMarkdown?: string | null;
  modelLabel: string;
  steps: BrowserTimelineStep[];
}

export interface AgentFileDiff {
  before: string;
  after: string;
  added: number;
  removed: number;
  viewDiff: boolean;
}

const BINARY_EXTS = new Set([
  'png',
  'jpg',
  'jpeg',
  'gif',
  'webp',
  'bmp',
  'ico',
  'avif',
  'pdf',
  'mp4',
  'm4v',
  'webm',
  'mov',
  'ogg',
  'mkv',
  'avi',
  'mp3',
  'wav',
]);

export function isBinaryPreviewExtension(path: string): boolean {
  const ext = path.split('.').pop()?.toLowerCase() ?? '';
  return BINARY_EXTS.has(ext);
}

export function classifyFileKind(path: string): FilePreviewKind {
  const ext = path.split('.').pop()?.toLowerCase() ?? '';
  if (ext === 'html' || ext === 'htm') return 'html';
  if (ext === 'md' || ext === 'markdown' || ext === 'mdx') return 'markdown';
  if (ext === 'svg') return 'svg';
  if (['png', 'jpg', 'jpeg', 'gif', 'webp', 'bmp', 'ico', 'avif'].includes(ext)) return 'image';
  if (ext === 'pdf') return 'pdf';
  if (['mp4', 'm4v', 'webm', 'mov', 'ogg', 'mkv', 'avi'].includes(ext)) return 'video';
  if (['mp3', 'wav'].includes(ext)) return 'audio';
  return 'text';
}
