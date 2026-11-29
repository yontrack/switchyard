import { useState } from 'react';
import { useApp } from '../state/AppProvider';
import { ArchivedDialog } from './ArchivedDialog';
import { PromptDialog } from './Dialog';

/** Boards with counts, then the cross-board views (Needs me highlighted), then New board. */
export function Sidebar() {
  const { state, actions } = useApp();
  const [creating, setCreating] = useState(false);
  const [archivedOpen, setArchivedOpen] = useState(false);
  const selection = state.selection;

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
      <ul className="sidebar__list">
        {state.views.map((view) => {
          const selected = selection?.kind === 'view' && selection.viewId === view.id;
          return (
            <li key={view.id}>
              <button
                type="button"
                className={selected ? 'nav-item nav-item--selected' : 'nav-item'}
                aria-current={selected ? 'page' : undefined}
                onClick={() => actions.selectView(view.id)}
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

      <div className="sidebar__spacer" />
      <button type="button" className="new-board" onClick={() => setCreating(true)}>
        New board
      </button>
      <button type="button" className="new-board" onClick={() => setArchivedOpen(true)}>
        Archived
      </button>
      {archivedOpen && <ArchivedDialog onClose={() => setArchivedOpen(false)} />}
      {creating && (
        <PromptDialog
          title="New board"
          label="Board name"
          submitLabel="Create board"
          onCancel={() => setCreating(false)}
          onSubmit={(name) => {
            setCreating(false);
            void actions.createBoard(name);
          }}
        />
      )}
    </nav>
  );
}
