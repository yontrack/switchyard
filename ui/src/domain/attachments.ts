import type { CardAttachment, CardDetail, AgentInfo } from '../core/types';

export const ATTACHMENT_WARNING_TEXT: Record<NonNullable<CardAttachment['warning']>, string> = {
  unreadableFormat: "The agent can't read this format; only its path is passed.",
  textTooLarge: 'This text file is over 256 KB; the agent may read only part of it.',
};

const pad = (n: number, width = 2): string => String(n).padStart(width, '0');

/** `yyyyMMdd-HHmmss` in local time. */
export function pasteStamp(date: Date): string {
  return (
    `${pad(date.getFullYear(), 4)}${pad(date.getMonth() + 1)}${pad(date.getDate())}` +
    `-${pad(date.getHours())}${pad(date.getMinutes())}${pad(date.getSeconds())}`
  );
}

/** The extension of a clipboard image: its real one, png when the type says nothing. */
export function imageExtension(mimeType: string): string {
  const sub = mimeType.split('/')[1]?.split(';')[0]?.split('+')[0]?.trim().toLowerCase() ?? '';
  if (sub === 'jpeg') return 'jpg';
  return /^[a-z0-9]{1,8}$/.test(sub) ? sub : 'png';
}

/** `pasted-<yyyyMMdd-HHmmss>.png` (commands.md 4.13). */
export function pastedName(mimeType: string, date: Date): string {
  return `pasted-${pasteStamp(date)}.${imageExtension(mimeType)}`;
}

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1_048_576) return `${(bytes / 1024).toFixed(bytes < 10_240 ? 1 : 0)} KiB`;
  return `${(bytes / 1_048_576).toFixed(1)} MiB`;
}

/** The controls show only for an agent that passes attachments on (commands.md 4.13). */
export function agentSupportsAttachments(
  agents: readonly AgentInfo[],
  card: Pick<CardDetail, 'agent'>,
): boolean {
  return agents.find((a) => a.kind === card.agent)?.capabilities.attachments === true;
}
