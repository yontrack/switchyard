import { describe, expect, it } from 'vitest';
import { makeCard, makeStatus } from '../test/factories';
import type { SessionState } from '../core/types';
import { GROUP_LABEL, STATE_GROUPS, byCreation, groupOf, neighbourGroup } from './columns';
import { columnSwitchDirection, isAppShortcut, isPanelToggle } from './shortcuts';
import { monogram, spaceColor } from './spaces';

describe('state groups (commands.md section 3)', () => {
  it('has the five columns in order, with the labels of the contract', () => {
    expect(STATE_GROUPS.map((g) => [g.id, g.label])).toEqual([
      ['draft', 'Draft'],
      ['working', 'Working'],
      ['needsMe', 'Needs me'],
      ['stopped', 'Stopped'],
      ['ended', 'Ended'],
    ]);
    expect(Object.values(GROUP_LABEL)).toEqual(STATE_GROUPS.map((g) => g.label));
  });

  it('maps every state to exactly one column, as the table does', () => {
    const table: Record<SessionState, string> = {
      draft: 'draft',
      starting: 'working',
      running: 'working',
      needsPermission: 'needsMe',
      waitingForMe: 'needsMe',
      stuck: 'needsMe',
      failed: 'needsMe',
      stopped: 'stopped',
      ended: 'ended',
    };
    for (const [state, group] of Object.entries(table)) {
      expect(groupOf(state as SessionState), state).toBe(group);
    }
    const listed = STATE_GROUPS.flatMap((g) => g.states).sort();
    expect(listed).toEqual(Object.keys(table).sort());
  });

  it('steps to the neighbour column and stops at both ends', () => {
    expect(neighbourGroup('draft', -1)).toBe('draft');
    expect(neighbourGroup('draft', 1)).toBe('working');
    expect(neighbourGroup('needsMe', -1)).toBe('working');
    expect(neighbourGroup('stopped', 1)).toBe('ended');
    expect(neighbourGroup('ended', 1)).toBe('ended');
  });

  it('orders cards by creation time, oldest first, then by id', () => {
    const cards = [
      makeCard({ id: 'b', createdAt: 5, status: makeStatus('running') }),
      makeCard({ id: 'a', createdAt: 5 }),
      makeCard({ id: 'z', createdAt: 1 }),
      makeCard({ id: 'c', createdAt: 9 }),
    ];
    expect([...cards].sort(byCreation).map((c) => c.id)).toEqual(['z', 'a', 'b', 'c']);
  });
});

describe('space monograms', () => {
  it('takes the first letter of the name, in capitals', () => {
    expect(monogram('platform')).toBe('P');
    expect(monogram('  Mobile app')).toBe('M');
    expect(monogram('édition')).toBe('É');
    expect(monogram('📋 Backlog')).toBe('📋');
    expect(monogram('   ')).toBe('?');
  });

  it('derives a stable colour from the ID, and different IDs usually differ', () => {
    const id = '0190a0b0-0000-7000-8000-000000000003';
    expect(spaceColor(id)).toBe(spaceColor(id));
    expect(spaceColor(id)).toMatch(/^hsl\(\d+ 52% 34%\)$/);
    const colours = new Set(
      Array.from({ length: 20 }, (_, i) =>
        spaceColor(`0190a0b0-0000-7000-8000-${String(i).padStart(12, '0')}`),
      ),
    );
    expect(colours.size).toBeGreaterThan(10);
  });
});

describe('app shortcuts', () => {
  const base = {
    key: '',
    code: '',
    shiftKey: false,
    ctrlKey: false,
    altKey: false,
    metaKey: false,
  };

  it('Cmd+Backslash toggles the panel, and nothing else does', () => {
    expect(isPanelToggle({ ...base, key: '\\', metaKey: true })).toBe(true);
    expect(isPanelToggle({ ...base, code: 'Backslash', metaKey: true })).toBe(true);
    expect(isPanelToggle({ ...base, key: '\\' })).toBe(false);
    expect(isPanelToggle({ ...base, key: '\\', metaKey: true, altKey: true })).toBe(false);
    expect(isPanelToggle({ ...base, key: '\\', metaKey: true, ctrlKey: true })).toBe(false);
    expect(isPanelToggle({ ...base, key: '\\', metaKey: true, shiftKey: true })).toBe(false);
  });

  it('Option+Cmd+Left and Right switch the column; the plain arrows do not', () => {
    const both = { ...base, altKey: true, metaKey: true };
    expect(columnSwitchDirection({ ...both, key: 'ArrowLeft' })).toBe(-1);
    expect(columnSwitchDirection({ ...both, key: 'ArrowRight' })).toBe(1);
    expect(columnSwitchDirection({ ...both, code: 'ArrowRight' })).toBe(1);
    expect(columnSwitchDirection({ ...both, key: 'ArrowUp' })).toBeNull();
    expect(columnSwitchDirection({ ...base, key: 'ArrowLeft' })).toBeNull();
    expect(columnSwitchDirection({ ...base, key: 'ArrowLeft', altKey: true })).toBeNull();
    expect(columnSwitchDirection({ ...base, key: 'ArrowLeft', metaKey: true })).toBeNull();
    expect(columnSwitchDirection({ ...both, key: 'ArrowLeft', shiftKey: true })).toBeNull();
  });

  it('names the keys the terminal must leave to the app', () => {
    expect(isAppShortcut({ ...base, key: '\\', metaKey: true })).toBe(true);
    expect(isAppShortcut({ ...base, key: 'ArrowRight', altKey: true, metaKey: true })).toBe(true);
    expect(isAppShortcut({ ...base, key: 'a', metaKey: true })).toBe(false);
    expect(isAppShortcut({ ...base, key: 'ArrowRight', altKey: true })).toBe(false);
  });
});
