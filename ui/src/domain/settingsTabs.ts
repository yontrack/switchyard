/** The tabs of the Settings dialog, in order. */
export const SETTINGS_TABS = [
  { id: 'general', label: 'General' },
  { id: 'profiles', label: 'Claude profiles' },
  { id: 'instructions', label: 'Instructions' },
  { id: 'notifications', label: 'Notifications and timers' },
  { id: 'tools', label: 'External tools' },
] as const;

export type SettingsTabId = (typeof SETTINGS_TABS)[number]['id'];

export const SETTINGS_TAB_KEY = 'switchyard.settingsTab';
const DEFAULT_TAB: SettingsTabId = 'general';

const isTab = (value: unknown): value is SettingsTabId => SETTINGS_TABS.some((t) => t.id === value);

/** The last tab used. Storage may be missing, full or refused: any failure gives the first tab. */
export function loadSettingsTab(): SettingsTabId {
  try {
    const value = window.localStorage.getItem(SETTINGS_TAB_KEY);
    return isTab(value) ? value : DEFAULT_TAB;
  } catch {
    return DEFAULT_TAB;
  }
}

export function saveSettingsTab(tab: SettingsTabId): void {
  try {
    window.localStorage.setItem(SETTINGS_TAB_KEY, tab);
  } catch {
    // Remembering the tab is a convenience only.
  }
}

/** The tab that holds a settings field, so an error there can be brought into view. */
export function tabOfField(field: string): SettingsTabId | null {
  if (field.startsWith('instructions')) return 'instructions';
  if (field === 'defaultClaudeProfileId') return 'profiles';
  if (field === 'terminalApp') return 'tools';
  if (['defaultAgent', 'defaultModel', 'defaultPermissionMode', 'claudePath'].includes(field)) {
    return 'general';
  }
  if (field === 'form') return null;
  return 'notifications';
}
