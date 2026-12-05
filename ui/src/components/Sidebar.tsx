import { useState } from 'react';
import type { View } from '../core/types';
import { customViews } from '../domain/views';
import type { SettingsTabId } from '../domain/settingsTabs';
import type { Selection } from '../state/reducer';
import { useApp } from '../state/AppProvider';
import { ArchivedDialog } from './ArchivedDialog';
import { NewBoardDialog } from './BoardRepositories';
import { Icon } from './icons';
import { SettingsDialog } from './SettingsDialog';

function ViewList({
  views,
  selection,
  onSelect,
}: {
  views: View[];
  selection: Selection;
  onSelect: (viewId: string) => void;
}) {
  return (
    <ul className="sidebar__list">
      {views.map((view) => {
        const selected = selection?.kind === 'view' && selection.viewId === view.id;
        return (
          <li key={view.id}>
            <button
              type="button"
              className={selected ? 'nav-item nav-item--selected' : 'nav-item'}
              aria-current={selected ? 'page' : undefined}
              onClick={() => onSelect(view.id)}
            >
              <span className="nav-item__name">{view.name}</span>
              <span
                className={
                  view.highlight ? 'nav-item__count nav-item__count--hot' : 'nav-item__count'
                }
                aria-label={`${view.count} cards${view.highlight ? ', needs attention' : ''}`}
              >
                {view.count}
              </span>
            </button>
          </li>
        );
      })}
    </ul>
  );
}

/** Shown while the core keeps the computer awake (Settings.keepAwake). */
function KeepAwakeIndicator({ sessions }: { sessions: number }) {
  if (sessions === 0) return null;
  const label = `Keeping the computer awake: ${sessions} ${sessions === 1 ? 'session' : 'sessions'} working`;
  return (
    <div className="keep-awake" role="status" aria-label={label} title={label}>
      <Icon name="coffee" />
      <span className="keep-awake__text">Awake</span>
    </div>
  );
}

/** Boards with counts, then the cross-board views (Needs me highlighted), then New board. */
export function Sidebar() {
  const { state, dispatch, actions } = useApp();
  const [creating, setCreating] = useState(false);
  const [archivedOpen, setArchivedOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  // The start-up scene's Settings dialog shows, on its tab, until it is closed (commands.md 4.1).
  const startup = state.startupDialog?.kind === 'settings' ? state.startupDialog : null;
  const startupTab: SettingsTabId | undefined = startup?.tab;
  const selection = state.selection;
  const custom = customViews(state.views);

  return (
    <nav className="sidebar" aria-label="Boards and views">
      <div className="sidebar__brand">
        <span className="sidebar__logo" aria-hidden="true" />
        <span className="sidebar__name">Switchyard</span>
      </div>

      <h2 className="sidebar__heading">Boards</h2>
      <ul className="sidebar__list">
        {state.boards.map((board) => {
          const selected = selection?.kind === 'board' && selection.boardId === board.id;
          return (
            <li key={board.id}>
              <button
                type="button"
                className={selected ? 'nav-item nav-item--selected' : 'nav-item'}
                aria-current={selected ? 'page' : undefined}
                onClick={() => actions.selectBoard(board.id)}
              >
                <span className="nav-item__name">{board.name}</span>
                <span className="nav-item__count" aria-label={`${board.cardCount} cards`}>
                  {board.cardCount}
                </span>
              </button>
            </li>
          );
        })}
      </ul>

      <h2 className="sidebar__heading">Views across boards</h2>
      <ViewList
        views={state.views.filter((v) => v.builtIn)}
        selection={selection}
        onSelect={actions.selectView}
      />
      {custom.length > 0 && (
        <>
          <h2 className="sidebar__heading">Saved views</h2>
          <ViewList views={custom} selection={selection} onSelect={actions.selectView} />
        </>
      )}

      <div className="sidebar__spacer" />
      <KeepAwakeIndicator sessions={state.keepAwakeSessions} />
      <button type="button" className="new-board" onClick={() => setCreating(true)}>
        New board
      </button>
      <button type="button" className="new-board" onClick={() => setArchivedOpen(true)}>
        Archived
      </button>
      <button type="button" className="new-board" onClick={() => setSettingsOpen(true)}>
        Settings
      </button>
      {(settingsOpen || startup) && (
        <SettingsDialog
          initialTab={startupTab}
          onClose={() => {
            setSettingsOpen(false);
            if (startup) dispatch({ type: 'startupDialogShown' });
          }}
        />
      )}
      {archivedOpen && <ArchivedDialog onClose={() => setArchivedOpen(false)} />}
      {creating && <NewBoardDialog onClose={() => setCreating(false)} />}
    </nav>
  );
}
