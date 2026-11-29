import { describe, expect, it } from 'vitest';
import { EMPTY_FILTER } from './filters';
import {
  describeFilter,
  draftFromView,
  filterFromDraft,
  parseEndedWithin,
  toViewFilter,
} from './views';

describe('toViewFilter', () => {
  it('keeps only the constraints that are set', () => {
    expect(toViewFilter(EMPTY_FILTER, null)).toEqual({});
    expect(
      toViewFilter(
        {
          text: ' fix ',
          tagIds: ['t1'],
          states: ['running'],
          models: ['opus'],
          repositories: ['/r'],
        },
        'b1',
      ),
    ).toEqual({
      text: 'fix',
      tagIds: ['t1'],
      tagMode: 'any',
      states: ['running'],
      models: ['opus'],
      repositories: ['/r'],
      boardIds: ['b1'],
    });
  });
});

describe('view draft', () => {
  it('round-trips every field of the contract filter', () => {
    const filter = {
      text: 'x',
      tagIds: ['a', 'b'],
      tagMode: 'all' as const,
      states: ['failed' as const],
      models: ['m1', 'm2'],
      repositories: ['/a', '/b'],
      boardIds: ['b1'],
      endedWithinMs: 7_200_000,
      includeArchived: true,
    };
    expect(filterFromDraft(draftFromView('n', 'list', filter))).toEqual(filter);
  });

  it('leaves out empty lists and a blank limit', () => {
    expect(filterFromDraft(draftFromView('n', 'list', {}))).toEqual({});
  });

  it('parses the hours limit', () => {
    expect(parseEndedWithin('')).toBeUndefined();
    expect(parseEndedWithin('0.5')).toBe(1_800_000);
    expect(parseEndedWithin('0')).toBeNull();
    expect(parseEndedWithin('-1')).toBeNull();
    expect(parseEndedWithin('abc')).toBeNull();
  });
});

describe('describeFilter', () => {
  it('names tags and says when nothing is filtered', () => {
    expect(describeFilter({}, [], [])).toBe('All cards');
    const text = describeFilter(
      { states: ['stuck'], tagIds: ['t1'], tagMode: 'all', endedWithinMs: 3_600_000 },
      [{ id: 't1', name: 'urgent', color: '#ffffff' }],
      [],
    );
    expect(text).toBe('tags all of urgent · states Stuck · ended within 1 h');
  });
});
