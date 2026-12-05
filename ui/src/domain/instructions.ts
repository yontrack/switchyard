import type { CoreError, InstructionSource, Instructions } from '../core/types';

/** The statement under both editors (issue #10). */
export const INSTRUCTIONS_APPLY_NOTE =
  'Changes apply to new sessions and to resumes. Running sessions keep the instructions they started with.';
export const OVER_WARNING_TEXT = 'over 32 KB: these instructions are sent with every request';
export const OVER_LIMIT_TEXT = 'over 256 KB: sessions will not start';

/** The editor's fields, as typed. */
export interface InstructionsForm {
  text: string;
  useRepo: boolean;
  url: string;
  /** '' is the remote's default branch. */
  ref: string;
  /** '' is the repository root. */
  path: string;
}

export function formFromInstructions(value: Instructions): InstructionsForm {
  const s = value.source;
  return {
    text: value.text,
    useRepo: s !== null,
    url: s?.url ?? '',
    ref: s?.ref ?? '',
    path: s?.path ?? '',
  };
}

/** The value to send: the text as typed (the core does not trim it), the source trimmed. */
export function instructionsFromForm(form: InstructionsForm): Instructions {
  const ref = form.ref.trim();
  const source: InstructionSource | null = form.useRepo
    ? { url: form.url.trim(), ref: ref === '' ? null : ref, path: form.path.trim() }
    : null;
  return { text: form.text, source };
}

export function sameSource(a: InstructionSource | null, b: InstructionSource | null): boolean {
  if (a === null || b === null) return a === b;
  return a.url === b.url && a.ref === b.ref && a.path === b.path;
}

/** Equality of what would be saved, with the path's outer slashes and the empty ref normalised. */
export function sameInstructions(a: Instructions, b: Instructions): boolean {
  if (a.text !== b.text) return false;
  const norm = (s: InstructionSource | null): InstructionSource | null =>
    s && {
      url: s.url.trim(),
      ref: s.ref === '' ? null : s.ref,
      path: s.path.replace(/^\/+|\/+$/g, ''),
    };
  return sameSource(norm(a.source), norm(b.source));
}

/** True when saving `next` sets or changes the source, so it has to be fetched (4.15). */
export function sourceNeedsFetch(before: Instructions, next: Instructions): boolean {
  return next.source !== null && !sameSource(before.source, next.source);
}

export const shortCommit = (commit: string): string => commit.slice(0, 12);

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} bytes`;
  const kb = bytes / 1024;
  return `${kb >= 100 ? Math.round(kb) : kb.toFixed(1)} KB (${bytes.toLocaleString()} bytes)`;
}

export const INSTRUCTION_FIELDS = [
  'instructions.text',
  'instructions.source.url',
  'instructions.source.ref',
  'instructions.source.path',
] as const;
export type InstructionField = (typeof INSTRUCTION_FIELDS)[number];

export const isInstructionField = (field: string): field is InstructionField =>
  (INSTRUCTION_FIELDS as readonly string[]).includes(field);

/** A human sentence for a core validation `reason` (commands.md 4.15). */
export function instructionFieldMessage(field: InstructionField, reason: string): string {
  switch (field) {
    case 'instructions.text':
      return reason === 'tooLong'
        ? 'The text is over 256 KB. Shorten it, or put it in a repository.'
        : `The text is not accepted (${reason}).`;
    case 'instructions.source.url':
      if (reason === 'credentialsInUrl') {
        return 'Remove the password from the URL; Switchyard uses your git credentials.';
      }
      if (reason === 'unsupportedScheme') {
        return 'Use an https:// or ssh:// URL, a git@host:path address, or a file:/// URL.';
      }
      if (reason === 'tooLong') return 'The URL is too long (2048 bytes at most).';
      return `The URL is not accepted (${reason}).`;
    case 'instructions.source.ref':
      return reason === 'invalidRef'
        ? 'Not a valid branch or tag name. Leave it empty for the default branch.'
        : `The ref is not accepted (${reason}).`;
    case 'instructions.source.path':
      return reason === 'invalidPath'
        ? 'Use a path relative to the repository root, with / and no . or .. parts.'
        : `The path is not accepted (${reason}).`;
  }
}

/** Maps a `validation` error to the instruction field it names, or null for any other error. */
export function instructionErrorFrom(
  error: CoreError,
): { field: InstructionField; message: string } | null {
  const d = error.details;
  if (error.code !== 'invalidArgument' || d?.kind !== 'validation') return null;
  if (!isInstructionField(d.field)) return null;
  return { field: d.field, message: instructionFieldMessage(d.field, d.reason) };
}

/** Checks the core cannot be asked to repeat for an empty field. */
export function validateInstructionsForm(form: InstructionsForm): Partial<Record<string, string>> {
  if (form.useRepo && form.url.trim() === '') {
    return {
      'instructions.source.url': 'Enter the repository URL, or remove the repository.',
    };
  }
  return {};
}
