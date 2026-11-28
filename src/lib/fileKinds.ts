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
