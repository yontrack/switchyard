import { describe, expect, it } from 'vitest';
import { makeCard, makeStatus } from '../test/factories';
import {
  COST_LABEL,
  VIEW_STATE_ORDER,
  cardElapsed,
  formatCost,
  formatElapsed,
  modelLabel,
  silentFor,
} from './format';
import {
  EMPTY_FILTER,
  distinctModels,
  distinctRepositories,
  groupByState,
  isFilterActive,
  toCardFilter,
  toggle,
} from './filters';
import { resolveCoreMode } from '../core/api';

const MIN = 60_000;

describe('formatting', () => {
  it('formats elapsed time', () => {
    expect(formatElapsed(10_000)).toBe('<1 min');
    expect(formatElapsed(14 * MIN)).toBe('14 min');
    expect(formatElapsed(60 * MIN)).toBe('1 h');
    expect(formatElapsed(125 * MIN)).toBe('2 h 5 min');
    expect(formatElapsed(50 * 60 * MIN)).toBe('2 d');
    expect(formatElapsed(-5)).toBe('<1 min');
  });

  it('formats cost as an amount and keeps the contract label', () => {
    expect(formatCost(0.42)).toBe('$0.42');
    expect(formatCost(0.004)).toBe('<$0.01');
    expect(formatCost(0)).toBe('$0.00');
    expect(COST_LABEL).toBe('API-equivalent estimate');
  });

  it('computes elapsed per state: none for draft, running time for live and ended', () => {
    const now = 100 * MIN;
    expect(cardElapsed(makeCard(), now)).toBeNull();
    const live = makeCard({ status: makeStatus('running'), sessionStartedAt: 86 * MIN });
    expect(cardElapsed(live, now)).toBe('14 min');
    const ended = makeCard({
      status: makeStatus('ended', {
        exit: {
          code: 0,
          signal: null,
          stopRequestedBy: null,
          sessionEndReason: null,
          reachedSessionStart: true,
          at: 40 * MIN,
        },
      }),
      sessionStartedAt: 10 * MIN,
    });
    expect(cardElapsed(ended, now)).toBe('30 min');
  });

  it('shows "silent for" only after 60 s and only for running or stuck cards', () => {
    const now = 100 * MIN;
    const base = { sessionStartedAt: 0 };
    expect(
      silentFor(
        makeCard({ ...base, status: makeStatus('running', { lastSignalAt: now - 30_000 }) }),
        now,
      ),
    ).toBeNull();
    expect(
      silentFor(
        makeCard({ ...base, status: makeStatus('running', { lastSignalAt: now - 90_000 }) }),
        now,
      ),
    ).toBe('1 min');
    const stuck = makeCard({
      ...base,
      status: makeStatus('stuck', {
        lastSignalAt: now - 2 * MIN,
        stuckReason: { kind: 'silence', since: now - 9 * MIN },
      }),
    });
    expect(silentFor(stuck, now)).toBe('9 min');
    expect(
      silentFor(makeCard({ status: makeStatus('waitingForMe', { lastSignalAt: 0 }) }), now),
    ).toBeNull();
  });

  it('prefers the model name the CLI reported over the requested alias', () => {
    expect(modelLabel({ model: 'opus', resolvedModel: { id: 'x', displayName: 'Opus 4' } })).toBe(
      'Opus 4',
    );
    expect(modelLabel({ model: 'opus', resolvedModel: null })).toBe('opus');
    expect(modelLabel({ model: null, resolvedModel: null })).toBeNull();
  });
});

describe('filters and counts', () => {
  it('detects an active filter and builds a board-scoped CardFilter', () => {
    expect(isFilterActive(EMPTY_FILTER)).toBe(false);
    expect(toCardFilter(EMPTY_FILTER, 'b')).toBeNull();
    expect(isFilterActive({ ...EMPTY_FILTER, text: '   ' })).toBe(false);
    const filter = toCardFilter(
      { ...EMPTY_FILTER, text: ' billing ', tagIds: ['t'], states: ['running'], models: ['opus'] },
      'b',
    );
    expect(filter).toEqual({
      boardIds: ['b'],
      tagMode: 'any',
      text: 'billing',
      tagIds: ['t'],
      states: ['running'],
      models: ['opus'],
    });
  });

  it('toggles list membership immutably', () => {
    const a = ['x'];
    expect(toggle(a, 'y')).toEqual(['x', 'y']);
    expect(toggle(a, 'x')).toEqual([]);
    expect(a).toEqual(['x']);
  });

  it('derives distinct models and repositories for the filter menus', () => {
    const cards = [
      makeCard({ model: 'opus', repositoryPaths: ['/b', '/a'] }),
      makeCard({
        model: 'opus',
        resolvedModel: { id: 'sonnet', displayName: null },
        repositoryPaths: ['/a'],
      }),
      makeCard(),
    ];
    expect(distinctModels(cards)).toEqual(['opus', 'sonnet']);
    expect(distinctRepositories(cards)).toEqual(['/a', '/b']);
  });

  it('groups a board-by-state view in the contract order and drops empty groups', () => {
    const cards = [
      makeCard({ status: makeStatus('running') }),
      makeCard({ status: makeStatus('needsPermission') }),
      makeCard({ status: makeStatus('running') }),
    ];
    const groups = groupByState(cards, VIEW_STATE_ORDER);
    expect(groups.map((g) => [g.state, g.cards.length])).toEqual([
      ['needsPermission', 1],
      ['running', 2],
    ]);
  });
});

describe('core selection flag', () => {
  it('defaults to mock in dev and tauri in production, and honours the flag', () => {
    expect(resolveCoreMode(undefined, false)).toBe('mock');
    expect(resolveCoreMode(undefined, true)).toBe('tauri');
    expect(resolveCoreMode('mock', true)).toBe('mock');
    expect(resolveCoreMode('tauri', false)).toBe('tauri');
    expect(resolveCoreMode('nonsense', true)).toBe('tauri');
  });
});
