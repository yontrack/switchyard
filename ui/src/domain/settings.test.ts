import { describe, expect, it } from 'vitest';
import { makeError } from '../core/api';
import type { Settings } from '../core/types';
import {
  buildPatch,
  fieldErrorFrom,
  formFromSettings,
  validateNumbers,
  type SettingsForm,
} from './settings';

const SETTINGS: Settings = {
  stuckSilenceMinutes: 5,
  toolTimeoutMinutes: 15,
  toolFailureThreshold: 5,
  startupNoticeSeconds: 10,
  degradedAfterSeconds: 60,
  notifications: {
    needsPermission: true,
    waitingForMe: true,
    stuck: true,
    failed: true,
    answerPrompt: true,
  },
  defaultAgent: 'claudeCode',
  defaultModel: null,
  defaultPermissionMode: null,
  claudePath: null,
  defaultClaudeProfileId: 'builtin:default',
  terminalApp: null,
  keepAwake: false,
  defaultRemoteControl: false,
  instructions: { text: '', source: null },
  cardDetail: 'full',
  panelCollapsed: false,
  viewSpaceFilter: [],
};

describe('buildPatch', () => {
  it('is empty when nothing changed', () => {
    expect(buildPatch(SETTINGS, formFromSettings(SETTINGS))).toEqual({});
  });

  it('sends only the changed fields, and null to reset a nullable one', () => {
    const initial = { ...SETTINGS, defaultModel: 'opus', claudePath: '/x/claude' };
    const form: SettingsForm = formFromSettings(initial);
    form.numbers.toolTimeoutMinutes = '20';
    form.notifications.failed = false;
    form.defaultModel = '  ';
    expect(buildPatch(initial, form)).toEqual({
      toolTimeoutMinutes: 20,
      notifications: { failed: false },
      defaultModel: null,
    });
  });
});

describe('validateNumbers', () => {
  const ok = formFromSettings(SETTINGS).numbers;
  it('accepts the contract defaults and both ends of every range', () => {
    expect(validateNumbers(ok)).toEqual({});
    expect(
      validateNumbers({
        stuckSilenceMinutes: '240',
        toolTimeoutMinutes: '1440',
        toolFailureThreshold: '2',
        startupNoticeSeconds: '3',
        degradedAfterSeconds: '600',
      }),
    ).toEqual({});
  });

  it('refuses values just outside, fractions and blanks', () => {
    const errors = validateNumbers({
      stuckSilenceMinutes: '0',
      toolTimeoutMinutes: '1441',
      toolFailureThreshold: '1.5',
      startupNoticeSeconds: '',
      degradedAfterSeconds: '601',
    });
    expect(Object.keys(errors).sort()).toEqual([
      'degradedAfterSeconds',
      'startupNoticeSeconds',
      'stuckSilenceMinutes',
      'toolFailureThreshold',
      'toolTimeoutMinutes',
    ]);
  });

  it('requires degraded to be at least the start-up notice time', () => {
    const below = validateNumbers({
      ...ok,
      startupNoticeSeconds: '100',
      degradedAfterSeconds: '50',
    });
    expect(below.degradedAfterSeconds).toMatch(/at least the start-up notice/);
    const equal = validateNumbers({
      ...ok,
      startupNoticeSeconds: '50',
      degradedAfterSeconds: '50',
    });
    expect(equal).toEqual({});
  });
});

describe('fieldErrorFrom', () => {
  it('maps a validation detail to its field and ignores other errors', () => {
    const detail = (field: string, reason: string) =>
      makeError('invalidArgument', 'x', { kind: 'validation', field, reason });
    expect(fieldErrorFrom(detail('stuckSilenceMinutes', 'range'))?.message).toMatch(/1 to 240/);
    expect(fieldErrorFrom(detail('degradedAfterSeconds', 'belowStartupNotice'))?.field).toBe(
      'degradedAfterSeconds',
    );
    expect(fieldErrorFrom(detail('claudePath', 'notExecutable'))?.field).toBe('claudePath');
    expect(fieldErrorFrom(detail('other', 'weird'))?.message).toMatch(/weird/);
    expect(fieldErrorFrom(makeError('storage', 'x'))).toBeNull();
    expect(fieldErrorFrom(makeError('invalidArgument', 'x'))).toBeNull();
  });
});
