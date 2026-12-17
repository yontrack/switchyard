import type { ReactNode } from 'react';
import type { CardDetailMode, CardSummary } from '../core/types';
import {
  EMPTY_FILTER,
  distinctModels,
  distinctRepositories,
  isFilterActive,
  toggle,
} from '../domain/filters';
import { ALL_STATES, STATE_LABEL } from '../domain/format';
import { useApp } from '../state/AppProvider';
import { TagChip } from './CardFace';
import { Icon } from './icons';
import { CheckMenu } from './Menu';

const DETAIL_CHOICES: { value: CardDetailMode; label: string }[] = [
  { value: 'full', label: 'Full' },
  { value: 'reduced', label: 'Reduced' },
];

/**
 * The Full / Reduced switch of the card face, in the header of spaces and views. One setting
 * shared by both, saved in `Settings.cardDetail`.
 */
export function DetailSwitch() {
  const { state, actions } = useApp();
  const value = state.settings?.cardDetail ?? 'full';
  return (
    <div className="segmented" role="group" aria-label="Card detail">
      {DETAIL_CHOICES.map((choice) => (
        <button
          key={choice.value}
          type="button"
          className={
            value === choice.value ? 'segmented__item segmented__item--on' : 'segmented__item'
          }
          aria-pressed={value === choice.value}
          title={
            choice.value === 'full'
              ? 'Show the whole card'
              : 'Show only the title, the state and the flag'
          }
          onClick={() => void actions.updateSettings({ cardDetail: choice.value })}
        >
          {choice.label}
        </button>
      ))}
    </div>
  );
}

/** The tag buttons that filter the cards by tag; `children` follows them (the Tags manager). */
export function TagFilter({ children }: { children?: ReactNode }) {
  const { state, dispatch } = useApp();
  const filter = state.filter;
  return (
    <div className="board__tags" role="group" aria-label="Filter by tag">
      {state.tags.map((tag) => (
        <button
          key={tag.id}
          type="button"
          className={filter.tagIds.includes(tag.id) ? 'tag-filter tag-filter--on' : 'tag-filter'}
          aria-pressed={filter.tagIds.includes(tag.id)}
          onClick={() =>
            dispatch({
              type: 'setFilter',
              filter: { ...filter, tagIds: toggle(filter.tagIds, tag.id) },
            })
          }
        >
          <TagChip tag={tag} />
        </button>
      ))}
      {children}
    </div>
  );
}

/**
 * Search, State (spaces only), Model, Repository, Flagged, Favourites and Clear filters, over `cards`: the
 * cards the options come from. `trailing` goes at the right end of the row.
 */
export function FilterRow({
  cards,
  withState = false,
  trailing,
}: {
  cards: readonly CardSummary[];
  withState?: boolean;
  trailing?: ReactNode;
}) {
  const { state, dispatch } = useApp();
  const filter = state.filter;
  const stateOptions = ALL_STATES.map((s) => ({ value: s, label: STATE_LABEL[s] }));
  const modelOptions = distinctModels(cards).map((m) => ({ value: m, label: m }));
  const repoOptions = distinctRepositories(cards).map((r) => ({
    value: r,
    label: r.split('/').filter(Boolean).pop() ?? r,
  }));
  return (
    <div className="board__row board__row--filters">
      <input
        type="search"
        className="input input--search"
        placeholder="Search cards"
        aria-label="Search cards"
        value={filter.text}
        onChange={(e) =>
          dispatch({ type: 'setFilter', filter: { ...filter, text: e.target.value } })
        }
      />
      {withState && (
        <CheckMenu
          label="State"
          options={stateOptions}
          selected={filter.states}
          onToggle={(v) =>
            dispatch({
              type: 'setFilter',
              filter: {
                ...filter,
                states: toggle(filter.states, ALL_STATES.find((s) => s === v) ?? 'draft'),
              },
            })
          }
        />
      )}
      <CheckMenu
        label="Model"
        options={modelOptions}
        selected={filter.models}
        onToggle={(v) =>
          dispatch({ type: 'setFilter', filter: { ...filter, models: toggle(filter.models, v) } })
        }
      />
      <CheckMenu
        label="Repository"
        options={repoOptions}
        selected={filter.repositories}
        onToggle={(v) =>
          dispatch({
            type: 'setFilter',
            filter: { ...filter, repositories: toggle(filter.repositories, v) },
          })
        }
      />
      <button
        type="button"
        className={filter.flagged ? 'btn btn--active' : 'btn'}
        aria-pressed={filter.flagged}
        title="Show only the flagged cards"
        onClick={() =>
          dispatch({ type: 'setFilter', filter: { ...filter, flagged: !filter.flagged } })
        }
      >
        <Icon name="flag" />
        Flagged
      </button>
      <button
        type="button"
        className={filter.favourite ? 'btn btn--active' : 'btn'}
        aria-pressed={filter.favourite}
        title="Show only the favourite cards"
        onClick={() =>
          dispatch({ type: 'setFilter', filter: { ...filter, favourite: !filter.favourite } })
        }
      >
        <Icon name="star" />
        Favourites
      </button>
      {isFilterActive(filter) && (
        <button
          type="button"
          className="btn btn--ghost"
          onClick={() => dispatch({ type: 'setFilter', filter: EMPTY_FILTER })}
        >
          Clear filters
        </button>
      )}
      <div className="board__spacer" />
      {trailing}
    </div>
  );
}
