import { describe, expect, it } from 'vitest';
import { makeError } from '../core/api';
import type { ClaudeProfile } from '../core/types';
import {
  boardProfileChip,
  boardProfileOptions,
  boardsUsingProfile,
  cardProfileLabel,
  defaultProfileOptions,
  inUseMessage,
  profileFieldError,
} from './profiles';

const work: ClaudeProfile = {
  id: 'p-work',
  name: 'Work',
  configDir: '/Users/me/.claude-work',
  createdAt: 1,
  updatedAt: 1,
};
const lab: ClaudeProfile = { ...work, id: 'p-lab', name: 'Lab', configDir: '/Users/me/.lab' };
const profiles = [lab, work];

describe('board profile chip', () => {
  it('shows nothing for the built-in Default, chosen or inherited', () => {
    const builtin = { defaultClaudeProfileId: 'builtin:default' };
    expect(boardProfileChip({ claudeProfileId: null }, builtin, profiles)).toBeNull();
    expect(boardProfileChip({ claudeProfileId: 'builtin:default' }, builtin, profiles)).toBeNull();
    expect(boardProfileChip({ claudeProfileId: null }, null, profiles)).toBeNull();
  });
  it('shows the name of the board profile', () => {
    expect(
      boardProfileChip(
        { claudeProfileId: 'p-work' },
        { defaultClaudeProfileId: 'builtin:default' },
        profiles,
      ),
    ).toBe('Work');
  });
  it('shows the app default profile for a board that follows it', () => {
    expect(
      boardProfileChip({ claudeProfileId: null }, { defaultClaudeProfileId: 'p-lab' }, profiles),
    ).toBe('Lab');
  });
  it('a board that picks Default hides the chip even when the app default is a profile', () => {
    expect(
      boardProfileChip(
        { claudeProfileId: 'builtin:default' },
        { defaultClaudeProfileId: 'p-lab' },
        profiles,
      ),
    ).toBeNull();
  });
});

describe('profile options', () => {
  it('the board select starts with the app default, then Default, then the profiles', () => {
    expect(boardProfileOptions({ defaultClaudeProfileId: 'p-work' }, profiles)).toEqual([
      { value: '', label: 'App default (Work)' },
      { value: 'builtin:default', label: 'Default' },
      { value: 'p-lab', label: 'Lab' },
      { value: 'p-work', label: 'Work' },
    ]);
    expect(boardProfileOptions({ defaultClaudeProfileId: 'builtin:default' }, [])[0]?.label).toBe(
      'App default (Default)',
    );
  });
  it('the app default select is Default plus the profiles', () => {
    expect(defaultProfileOptions(profiles).map((o) => o.label)).toEqual(['Default', 'Lab', 'Work']);
  });
});

describe('card profile label', () => {
  const launched = { hasSession: true, agent: 'claudeCode' };
  it('matches the directory against the profiles', () => {
    expect(
      cardProfileLabel({ ...launched, claudeConfigDir: '/Users/me/.claude-work' }, profiles),
    ).toBe('Work');
  });
  it('falls back to the path when no profile has the directory any more', () => {
    expect(cardProfileLabel({ ...launched, claudeConfigDir: '/gone/dir' }, profiles)).toBe(
      '/gone/dir',
    );
  });
  it('is Default for a launched card with no directory', () => {
    expect(cardProfileLabel({ ...launched, claudeConfigDir: null }, profiles)).toBe('Default');
  });
  it('shows nothing before a launch, or for a generic session', () => {
    expect(
      cardProfileLabel({ hasSession: false, agent: 'claudeCode', claudeConfigDir: null }, profiles),
    ).toBeNull();
    expect(
      cardProfileLabel({ hasSession: true, agent: 'generic', claudeConfigDir: null }, profiles),
    ).toBeNull();
  });
});

describe('deleting a profile in use', () => {
  const boards = [
    { name: 'Platform', claudeProfileId: 'p-work' },
    { name: 'Docs', claudeProfileId: null },
    { name: 'Infra', claudeProfileId: 'p-work' },
  ];
  it('lists the boards that use it', () => {
    expect(boardsUsingProfile('p-work', boards)).toEqual(['Platform', 'Infra']);
  });
  it('names the boards and the app default in the refusal', () => {
    expect(inUseMessage(work, boards, { defaultClaudeProfileId: 'p-work' })).toBe(
      'Work cannot be deleted: it is used by space Platform, space Infra, the app default. Choose another profile there first.',
    );
  });
  it('still explains a refusal that names no board in the snapshot (an archived board)', () => {
    expect(inUseMessage(lab, boards, { defaultClaudeProfileId: 'builtin:default' })).toContain(
      'an archived one',
    );
  });
});

describe('profileFieldError', () => {
  it('maps core validation errors to the field', () => {
    const duplicate = makeError('invalidArgument', 'x', {
      kind: 'validation',
      field: 'name',
      reason: 'duplicate',
    });
    expect(profileFieldError(duplicate, 'm')).toEqual({
      field: 'name',
      message: 'Another profile already has this name.',
    });
    const relative = makeError('invalidArgument', 'x', {
      kind: 'validation',
      field: 'configDir',
      reason: 'notAbsolute',
    });
    expect(profileFieldError(relative, 'm').field).toBe('configDir');
    expect(profileFieldError(makeError('directoryNotFound', 'x', null), 'm').field).toBe(
      'configDir',
    );
    expect(profileFieldError(makeError('storage', 'x', null), 'm')).toEqual({
      field: 'form',
      message: 'm',
    });
  });
});
