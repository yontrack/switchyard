import type { Board, ClaudeProfile, ClaudeProfileId, CoreError, Settings } from '../core/types';

/** The built-in profile that sets no CLAUDE_CONFIG_DIR (commands.md 4.14). */
export const BUILTIN_PROFILE_ID = 'builtin:default';
export const BUILTIN_PROFILE_NAME = 'Default';

/** The name the UI shows for a profile ID; an ID that matches nothing falls back to Default. */
export function profileName(id: ClaudeProfileId, profiles: readonly ClaudeProfile[]): string {
  if (id === BUILTIN_PROFILE_ID) return BUILTIN_PROFILE_NAME;
  return profiles.find((p) => p.id === id)?.name ?? BUILTIN_PROFILE_NAME;
}

/** `board.claudeProfileId ?? settings.defaultClaudeProfileId` (commands.md 4.14). */
export function effectiveProfileId(
  board: Pick<Board, 'claudeProfileId'>,
  settings: Pick<Settings, 'defaultClaudeProfileId'> | null,
): ClaudeProfileId {
  return board.claudeProfileId ?? settings?.defaultClaudeProfileId ?? BUILTIN_PROFILE_ID;
}

/** The chip on the board header: only when the effective profile is not the built-in Default. */
export function boardProfileChip(
  board: Pick<Board, 'claudeProfileId'>,
  settings: Pick<Settings, 'defaultClaudeProfileId'> | null,
  profiles: readonly ClaudeProfile[],
): string | null {
  const id = effectiveProfileId(board, settings);
  if (id === BUILTIN_PROFILE_ID) return null;
  const found = profiles.find((p) => p.id === id);
  return found ? found.name : null;
}

/** The options of the board's profile select, in order. The first one has the value ''. */
export function boardProfileOptions(
  settings: Pick<Settings, 'defaultClaudeProfileId'> | null,
  profiles: readonly ClaudeProfile[],
): { value: string; label: string }[] {
  const appDefault = profileName(settings?.defaultClaudeProfileId ?? BUILTIN_PROFILE_ID, profiles);
  return [
    { value: '', label: `App default (${appDefault})` },
    { value: BUILTIN_PROFILE_ID, label: BUILTIN_PROFILE_NAME },
    ...profiles.map((p) => ({ value: p.id, label: p.name })),
  ];
}

/** The options of the app-wide default select: Default plus the profiles. */
export function defaultProfileOptions(
  profiles: readonly ClaudeProfile[],
): { value: string; label: string }[] {
  return [
    { value: BUILTIN_PROFILE_ID, label: BUILTIN_PROFILE_NAME },
    ...profiles.map((p) => ({ value: p.id, label: p.name })),
  ];
}

/**
 * The profile of a card that has launched: matched by directory, the path when no profile has it
 * any more, Default when the card has a session and no directory. Null: nothing to show.
 */
export function cardProfileLabel(
  card: { hasSession: boolean; agent: string; claudeConfigDir: string | null },
  profiles: readonly ClaudeProfile[],
): string | null {
  if (!card.hasSession || card.agent !== 'claudeCode') return null;
  if (card.claudeConfigDir === null) return BUILTIN_PROFILE_NAME;
  return profiles.find((p) => p.configDir === card.claudeConfigDir)?.name ?? card.claudeConfigDir;
}

/** The boards, archived ones not included (the snapshot has none), that name the profile. */
export function boardsUsingProfile(
  id: ClaudeProfileId,
  boards: readonly Pick<Board, 'name' | 'claudeProfileId'>[],
): string[] {
  return boards.filter((b) => b.claudeProfileId === id).map((b) => b.name);
}

/** The contract's refusal of `claude_profile_delete` for a profile in use, naming what uses it. */
export function inUseMessage(
  profile: Pick<ClaudeProfile, 'id' | 'name'>,
  boards: readonly Pick<Board, 'name' | 'claudeProfileId'>[],
  settings: Pick<Settings, 'defaultClaudeProfileId'> | null,
): string {
  const users = boardsUsingProfile(profile.id, boards).map((n) => `board ${n}`);
  if (settings?.defaultClaudeProfileId === profile.id) users.push('the app default');
  const who = users.length > 0 ? users.join(', ') : 'a board (an archived one)';
  return `${profile.name} cannot be deleted: it is used by ${who}. Choose another profile there first.`;
}

export interface ProfileFieldError {
  field: 'name' | 'configDir' | 'form';
  message: string;
}

/** Maps a core error of `claude_profile_create` or `claude_profile_update` to the field it names. */
export function profileFieldError(error: CoreError, userMessage: string): ProfileFieldError {
  const d = error.details;
  if (error.code === 'invalidArgument' && d?.kind === 'validation') {
    if (d.field === 'name') {
      const text: Record<string, string> = {
        empty: 'Enter a name.',
        tooLong: 'The name is too long. Use at most 100 characters.',
        duplicate: 'Another profile already has this name.',
      };
      return { field: 'name', message: text[d.reason] ?? `Not accepted (${d.reason}).` };
    }
    if (d.field === 'configDir') {
      return {
        field: 'configDir',
        message: 'Enter an absolute path, or one starting with ~.',
      };
    }
  }
  if (error.code === 'directoryNotFound') {
    return { field: 'configDir', message: 'That directory does not exist, or is not a directory.' };
  }
  return { field: 'form', message: userMessage };
}
