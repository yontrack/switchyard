import { describe, expect, it, vi } from 'vitest';
import { makeError } from '../core/api';
import {
  formatBytes,
  formFromInstructions,
  instructionErrorFrom,
  instructionFieldMessage,
  instructionsFromForm,
  sameInstructions,
  shortCommit,
  sourceNeedsFetch,
  validateInstructionsForm,
} from './instructions';
import { SETTINGS_TAB_KEY, loadSettingsTab, saveSettingsTab, tabOfField } from './settingsTabs';

const SOURCE = { url: 'git@github.com:acme/ai-rules.git', ref: 'main', path: 'a.md' };

describe('instructions form', () => {
  it('round-trips a value, keeping the text exactly as typed', () => {
    const value = { text: '  keep\n', source: SOURCE };
    expect(instructionsFromForm(formFromInstructions(value))).toEqual(value);
    expect(instructionsFromForm(formFromInstructions({ text: '', source: null }))).toEqual({
      text: '',
      source: null,
    });
  });

  it('trims the source and sends an empty ref as null', () => {
    expect(
      instructionsFromForm({ text: '', useRepo: true, url: ' u ', ref: ' ', path: ' p ' }).source,
    ).toEqual({ url: 'u', ref: null, path: 'p' });
  });

  it('ignores the source fields once the repository is removed', () => {
    expect(
      instructionsFromForm({ text: 't', useRepo: false, url: 'u', ref: 'r', path: 'p' }),
    ).toEqual({ text: 't', source: null });
  });

  it('compares what would be saved, outer slashes and empty refs aside', () => {
    expect(
      sameInstructions(
        { text: 'a', source: { url: 'u ', ref: '', path: '/p/' } },
        { text: 'a', source: { url: 'u', ref: null, path: 'p' } },
      ),
    ).toBe(true);
    expect(sameInstructions({ text: 'a', source: null }, { text: 'a ', source: null })).toBe(false);
  });

  it('fetches on save only for a source that is new or changed', () => {
    const none = { text: '', source: null };
    expect(sourceNeedsFetch(none, { text: '', source: SOURCE })).toBe(true);
    expect(sourceNeedsFetch({ text: '', source: SOURCE }, { text: 'x', source: SOURCE })).toBe(
      false,
    );
    expect(
      sourceNeedsFetch(
        { text: '', source: SOURCE },
        { text: '', source: { ...SOURCE, ref: null } },
      ),
    ).toBe(true);
    expect(sourceNeedsFetch({ text: '', source: SOURCE }, none)).toBe(false);
  });

  it('asks for a URL when the repository is on and the URL is empty', () => {
    expect(
      Object.keys(
        validateInstructionsForm({ text: '', useRepo: true, url: ' ', ref: '', path: '' }),
      ),
    ).toEqual(['instructions.source.url']);
    expect(
      validateInstructionsForm({ text: '', useRepo: false, url: '', ref: '', path: '' }),
    ).toEqual({});
  });

  it('shortens a commit to 12 characters and writes a size', () => {
    expect(shortCommit('3b18e512dba79e4c8300dd08aeb37f8e728b8dad')).toBe('3b18e512dba7');
    expect(formatBytes(280)).toBe('280 bytes');
    expect(formatBytes(40_000)).toMatch(/^39\.1 KB/);
  });
});

describe('instruction validation messages', () => {
  it('names the fix for each reason of the contract', () => {
    expect(instructionFieldMessage('instructions.source.url', 'credentialsInUrl')).toBe(
      'Remove the password from the URL; Switchyard uses your git credentials.',
    );
    expect(instructionFieldMessage('instructions.source.url', 'unsupportedScheme')).toContain(
      'https://',
    );
    expect(instructionFieldMessage('instructions.source.ref', 'invalidRef')).toContain(
      'branch or tag',
    );
    expect(instructionFieldMessage('instructions.source.path', 'invalidPath')).toContain(
      'relative',
    );
    expect(instructionFieldMessage('instructions.text', 'tooLong')).toContain('256 KB');
    expect(instructionFieldMessage('instructions.text', 'odd')).toContain('(odd)');
  });

  it('maps only validation errors on instruction fields', () => {
    const err = (field: string) =>
      makeError('invalidArgument', 'x', { kind: 'validation', field, reason: 'invalidRef' });
    expect(instructionErrorFrom(err('instructions.source.ref'))?.field).toBe(
      'instructions.source.ref',
    );
    expect(instructionErrorFrom(err('claudePath'))).toBeNull();
    expect(instructionErrorFrom(makeError('notFound', 'x', null))).toBeNull();
  });
});

describe('the remembered Settings tab', () => {
  it('reads what was saved, and falls back to General for anything else', () => {
    saveSettingsTab('tools');
    expect(loadSettingsTab()).toBe('tools');
    window.localStorage.setItem(SETTINGS_TAB_KEY, 'nonsense');
    expect(loadSettingsTab()).toBe('general');
  });

  it('survives a storage that throws', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('denied');
    });
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('full');
    });
    expect(loadSettingsTab()).toBe('general');
    expect(() => saveSettingsTab('profiles')).not.toThrow();
    vi.restoreAllMocks();
  });

  it('knows the tab of each settings field', () => {
    expect(tabOfField('instructions.source.url')).toBe('instructions');
    expect(tabOfField('claudePath')).toBe('general');
    expect(tabOfField('terminalApp')).toBe('tools');
    expect(tabOfField('stuckSilenceMinutes')).toBe('notifications');
    expect(tabOfField('defaultClaudeProfileId')).toBe('profiles');
    expect(tabOfField('form')).toBeNull();
  });
});
