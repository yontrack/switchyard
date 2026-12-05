import type {
  InstructionLevel,
  InstructionSource,
  Instructions,
  InstructionsPreview,
  InstructionSourceStatus,
} from '../types';

/** commands.md 4.15 limits. */
export const INSTRUCTIONS_WARNING_BYTES = 32_768;
export const INSTRUCTIONS_LIMIT_BYTES = 262_144;

const encoder = new TextEncoder();
export const utf8Length = (text: string): number => encoder.encode(text).length;

/** What the mock knows of one repository URL: the files of its default branch, by path. */
export interface FakeRepository {
  commit: string;
  files: Record<string, string>;
}

/** The content of a source's path, as 4.15 "Reading a source" describes; or a content error. */
export function readSource(
  files: Record<string, string>,
  path: string,
): { content: string } | { error: string } {
  if (path in files) return { content: files[path] ?? '' };
  const prefix = path === '' ? '' : `${path}/`;
  const names = Object.keys(files)
    .filter((f) => f.startsWith(prefix) && !f.slice(prefix.length).includes('/'))
    .filter((f) => f.endsWith('.md'))
    .sort();
  if (names.length === 0) return { error: `path not found or empty folder: ${path || '/'}` };
  return { content: names.map((n) => files[n] ?? '').join('\n\n') };
}

/** The last fetch of one (url, ref): a failure keeps the previous commit and time (4.15). */
export interface FetchRecord {
  commit: string | null;
  fetchedAt: number | null;
  error: string | null;
}

/** A stand-in digest: lowercase hex of 64 characters, stable per text. Not a real SHA-256. */
export function fakeDigest(text: string): string {
  let out = '';
  for (let round = 0; round < 8; round += 1) {
    let h = (0x811c9dc5 ^ (round * 0x9e3779b1)) >>> 0;
    for (const ch of text) h = Math.imul(h ^ (ch.codePointAt(0) ?? 0), 0x01000193) >>> 0;
    out += h.toString(16).padStart(8, '0');
  }
  return out;
}

/** One level of the composition: its repository content (null: none) and its inline text. */
export interface LevelParts {
  source: InstructionSource | null;
  /** The content read from the cached copy, with the commit it came from; null: nothing. */
  content: { text: string; commit: string } | null;
  inline: string;
}

function levelBlocks(heading: string, parts: LevelParts): string[] {
  const blocks = [heading];
  if (parts.source && parts.content) {
    const { url, ref, path } = parts.source;
    blocks.push(
      `Source: ${url} @ ${ref ?? 'default branch'} (${parts.content.commit.slice(0, 12)}), ${path === '' ? '/' : path}`,
    );
    blocks.push(parts.content.text.trimEnd());
  }
  if (parts.inline.trim() !== '') blocks.push(parts.inline.trim());
  return blocks;
}

const present = (p: LevelParts): boolean => p.content !== null || p.inline.trim() !== '';

/** The composition of commands.md 4.15; `ignoreGlobal` drops the global level. */
export function composeInstructions(
  global: LevelParts,
  board: LevelParts,
  boardName: string | null,
  ignoreGlobal: boolean,
): string {
  const useGlobal = !ignoreGlobal && present(global);
  const useBoard = boardName !== null && present(board);
  const blocks: string[] = [];
  if (useGlobal && useBoard) {
    blocks.push('Board instructions override global instructions where they conflict.');
  }
  if (useGlobal) blocks.push(...levelBlocks('## Global instructions', global));
  if (useBoard) blocks.push(...levelBlocks(`## Board instructions — ${boardName}`, board));
  return blocks.length === 0 ? '' : `${blocks.join('\n\n')}\n`;
}

export function previewOf(text: string, sources: InstructionSourceStatus[]): InstructionsPreview {
  const bytes = utf8Length(text);
  return {
    text,
    bytes,
    overWarning: bytes > INSTRUCTIONS_WARNING_BYTES,
    overLimit: bytes > INSTRUCTIONS_LIMIT_BYTES,
    sources,
  };
}

export const emptyInstructions = (): Instructions => ({ text: '', source: null });

export function sourceStatus(
  level: InstructionLevel,
  source: InstructionSource,
  cache: FetchRecord | undefined,
  contentError: string | null,
): InstructionSourceStatus {
  return {
    level,
    url: source.url,
    ref: source.ref,
    path: source.path,
    commit: cache?.commit ?? null,
    fetchedAt: cache?.fetchedAt ?? null,
    error: cache?.error ?? contentError,
  };
}
