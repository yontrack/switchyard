import {
  formFromInstructions,
  instructionErrorFrom,
  instructionsFromForm,
  sameInstructions,
  type InstructionsForm,
} from './instructions';
import type {
  AgentKind,
  CoreError,
  NotificationKind,
  PermissionMode,
  Settings,
  SettingsPatch,
} from '../core/types';

/** The numeric settings with the contract's ranges and defaults (commands.md section 3, `Settings`). */
export const NUMERIC_FIELDS = [
  {
    key: 'stuckSilenceMinutes',
    label: 'Stuck after silence (minutes)',
    help: 'A running session with no signal for this long becomes Stuck.',
    min: 1,
    max: 240,
    def: 5,
  },
  {
    key: 'toolTimeoutMinutes',
    label: 'Tool timeout (minutes)',
    help: 'A tool call that runs longer than this makes the session Stuck.',
    min: 1,
    max: 1440,
    def: 15,
  },
  {
    key: 'toolFailureThreshold',
    label: 'Repeated tool failures',
    help: 'Consecutive failed tool calls in one turn before the session is Stuck.',
    min: 2,
    max: 20,
    def: 5,
  },
  {
    key: 'startupNoticeSeconds',
    label: 'Start-up notice after (seconds)',
    help: 'Time before the card says it is waiting for your answer in the terminal.',
    min: 3,
    max: 120,
    def: 10,
  },
  {
    key: 'degradedAfterSeconds',
    label: 'Degraded mode after (seconds)',
    help: 'Time without a start event before the state follows terminal activity. At least the start-up notice time.',
    min: 10,
    max: 600,
    def: 60,
  },
] as const;

export type NumericKey = (typeof NUMERIC_FIELDS)[number]['key'];

export const NOTIFICATION_FIELDS: readonly { kind: NotificationKind; label: string }[] = [
  { kind: 'needsPermission', label: 'Needs permission' },
  { kind: 'waitingForMe', label: 'Waiting for me' },
  { kind: 'stuck', label: 'Stuck' },
  { kind: 'failed', label: 'Failed' },
  { kind: 'answerPrompt', label: 'Waiting for an answer in the terminal' },
];

export interface SettingsForm {
  numbers: Record<NumericKey, string>;
  notifications: Record<NotificationKind, boolean>;
  defaultAgent: AgentKind;
  defaultModel: string;
  /** '' is the CLI default. */
  defaultPermissionMode: PermissionMode | '';
  claudePath: string;
  defaultClaudeProfileId: string;
  /** '' is Terminal. */
  terminalApp: string;
  keepAwake: boolean;
  defaultRemoteControl: boolean;
  instructions: InstructionsForm;
}

export function formFromSettings(s: Settings): SettingsForm {
  return {
    numbers: {
      stuckSilenceMinutes: String(s.stuckSilenceMinutes),
      toolTimeoutMinutes: String(s.toolTimeoutMinutes),
      toolFailureThreshold: String(s.toolFailureThreshold),
      startupNoticeSeconds: String(s.startupNoticeSeconds),
      degradedAfterSeconds: String(s.degradedAfterSeconds),
    },
    notifications: { ...s.notifications },
    defaultAgent: s.defaultAgent,
    defaultModel: s.defaultModel ?? '',
    defaultPermissionMode: s.defaultPermissionMode ?? '',
    claudePath: s.claudePath ?? '',
    defaultClaudeProfileId: s.defaultClaudeProfileId,
    terminalApp: s.terminalApp ?? '',
    keepAwake: s.keepAwake,
    defaultRemoteControl: s.defaultRemoteControl,
    instructions: formFromInstructions(s.instructions),
  };
}

export function rangeText(field: { min: number; max: number }): string {
  return `Whole number from ${field.min} to ${field.max}.`;
}

/** Field errors by field key; `form` is for an error that belongs to no field. */
export type FieldErrors = Partial<Record<string, string>>;

export function validateNumbers(numbers: Record<NumericKey, string>): FieldErrors {
  const errors: FieldErrors = {};
  const parsed: Partial<Record<NumericKey, number>> = {};
  for (const field of NUMERIC_FIELDS) {
    const raw = numbers[field.key].trim();
    const value = Number(raw);
    if (raw === '' || !Number.isInteger(value) || value < field.min || value > field.max) {
      errors[field.key] = rangeText(field);
    } else {
      parsed[field.key] = value;
    }
  }
  const startup = parsed.startupNoticeSeconds;
  const degraded = parsed.degradedAfterSeconds;
  if (startup !== undefined && degraded !== undefined && degraded < startup) {
    errors.degradedAfterSeconds = `Must be at least the start-up notice time (${startup} seconds).`;
  }
  return errors;
}

/**
 * Patch semantics (commands.md section 1): only what changed is sent. A nullable field that is
 * emptied is sent as `null`, which resets it to the default. Assumes the numbers are valid.
 */
export function buildPatch(initial: Settings, form: SettingsForm): SettingsPatch {
  const patch: SettingsPatch = {};
  for (const field of NUMERIC_FIELDS) {
    const value = Number(form.numbers[field.key].trim());
    if (value !== initial[field.key]) patch[field.key] = value;
  }
  const switches: Partial<Record<NotificationKind, boolean>> = {};
  for (const { kind } of NOTIFICATION_FIELDS) {
    if (form.notifications[kind] !== initial.notifications[kind]) {
      switches[kind] = form.notifications[kind];
    }
  }
  if (Object.keys(switches).length > 0) patch.notifications = switches;
  if (form.defaultAgent !== initial.defaultAgent) patch.defaultAgent = form.defaultAgent;
  const model = form.defaultModel.trim() === '' ? null : form.defaultModel.trim();
  if (model !== initial.defaultModel) patch.defaultModel = model;
  const mode = form.defaultPermissionMode === '' ? null : form.defaultPermissionMode;
  if (mode !== initial.defaultPermissionMode) patch.defaultPermissionMode = mode;
  const path = form.claudePath.trim() === '' ? null : form.claudePath.trim();
  if (path !== initial.claudePath) patch.claudePath = path;
  if (form.defaultClaudeProfileId !== initial.defaultClaudeProfileId) {
    patch.defaultClaudeProfileId = form.defaultClaudeProfileId;
  }
  const terminal = form.terminalApp.trim() === '' ? null : form.terminalApp.trim();
  if (terminal !== initial.terminalApp) patch.terminalApp = terminal;
  if (form.keepAwake !== initial.keepAwake) patch.keepAwake = form.keepAwake;
  if (form.defaultRemoteControl !== initial.defaultRemoteControl) {
    patch.defaultRemoteControl = form.defaultRemoteControl;
  }
  const instructions = instructionsFromForm(form.instructions);
  if (!sameInstructions(instructions, initial.instructions)) patch.instructions = instructions;
  return patch;
}

/** Maps a `validation` error from `settings_update` to the field it names. */
export function fieldErrorFrom(error: CoreError): { field: string; message: string } | null {
  const d = error.details;
  if (error.code !== 'invalidArgument' || d?.kind !== 'validation') return null;
  const instruction = instructionErrorFrom(error);
  if (instruction) return instruction;
  const numeric = NUMERIC_FIELDS.find((f) => f.key === d.field);
  if (numeric) {
    if (d.reason === 'belowStartupNotice') {
      return { field: d.field, message: 'Must be at least the start-up notice time.' };
    }
    return { field: d.field, message: `Not accepted. ${rangeText(numeric)}` };
  }
  if (d.field === 'claudePath') {
    return { field: d.field, message: 'Not an executable file the app may use.' };
  }
  if (d.field === 'terminalApp') {
    return { field: d.field, message: 'No application of that name or bundle ID is installed.' };
  }
  return { field: d.field, message: `Not accepted (${d.reason}).` };
}
