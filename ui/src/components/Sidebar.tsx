import { useState } from 'react';
import type { Board, View } from '../core/types';
import { monogram, spaceColor } from '../domain/spaces';
import type { SettingsTabId } from '../domain/settingsTabs';
import { useApp } from '../state/AppProvider';
import { ArchivedDialog } from './ArchivedDialog';
import { NewBoardDialog } from './BoardRepositories';
import { Icon, type IconName } from './icons';
import { SettingsDialog } from './SettingsDialog';

/** The icon of each built-in view. */
const VIEW_ICON: Record<string, IconName> = {
  'builtin:needsMe': 'bell',
  'builtin:working': 'play',
  'builtin:stopped': 'pauseCircle',
  'builtin:recentlyEnded': 'checkCircle',
  'builtin:drafts': 'pencil',
  'builtin:flagged': 'flag',
};

const cardsText = (n: number) => `${n} ${n === 1 ? 'card' : 'cards'}`;

/** The count of a row, shown as a number; the row's button carries `, N cards` in its name. */
function RowCount({ count, hot = false }: { count: number; hot?: boolean }) {
  return (
    <span
      className={hot ? 'nav-item__count nav-item__count--hot' : 'nav-item__count'}
      aria-hidden="true"
    >
      {count}
    </span>
  );
}

function Monogram({ board }: { board: Board }) {
  return (
    <span className="monogram" style={{ background: spaceColor(board.id) }} aria-hidden="true">
      {monogram(board.name)}
    </span>
  );
}

/** Shown while the core keeps the computer awake (Settings.keepAwake). */
function KeepAwakeIndicator({ sessions, collapsed }: { sessions: number; collapsed: boolean }) {
  if (sessions === 0) return null;
  const label = `Keeping the computer awake: ${sessions} ${sessions === 1 ? 'session' : 'sessions'} working`;
  return (
    <div className="keep-awake" role="status" aria-label={label} title={label}>
      <Icon name="coffee" />
      {!collapsed && <span className="keep-awake__text">Awake</span>}
    </div>
  );
}

function ViewItem({
  view,
  selected,
  collapsed,
  onSelect,
}: {
  view: View;
  selected: boolean;
  collapsed: boolean;
  onSelect: () => void;
}) {
  const icon = VIEW_ICON[view.id] ?? 'info';
  const label = `${view.name}, ${cardsText(view.count)}${view.highlight ? ', needs attention' : ''}`;
  const classes = ['nav-item'];
  if (selected) classes.push('nav-item--selected');
  if (collapsed) classes.push('nav-item--rail');
  return (
    <li>
      <button
        type="button"
        className={classes.join(' ')}
        aria-current={selected ? 'page' : undefined}
        aria-label={label}
        {...(collapsed ? { title: label } : {})}
        onClick={onSelect}
      >
        <span className="nav-item__icon">
          <Icon name={icon} />
        </span>
        {!collapsed && <span className="nav-item__name">{view.name}</span>}
        <RowCount count={view.count} hot={view.highlight} />
      </button>
    </li>
  );
}

function SpaceItem({
  board,
  selected,
  collapsed,
  onSelect,
}: {
  board: Board;
  selected: boolean;
  collapsed: boolean;
  onSelect: () => void;
}) {
  const label = `${board.name}, ${cardsText(board.cardCount)}`;
  const classes = ['nav-item'];
  if (selected) classes.push('nav-item--selected');
  if (collapsed) classes.push('nav-item--rail');
  return (
    <li>
      <button
        type="button"
        className={classes.join(' ')}
        aria-current={selected ? 'page' : undefined}
        aria-label={label}
        {...(collapsed ? { title: label } : {})}
        onClick={onSelect}
      >
        <Monogram board={board} />
        {!collapsed && (
          <>
            <span className="nav-item__name">{board.name}</span>
            <RowCount count={board.cardCount} />
          </>
        )}
      </button>
    </li>
  );
}

function BottomRow({
  icon,
  label,
  collapsed,
  onClick,
}: {
  icon: IconName;
  label: string;
  collapsed: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className={
        collapsed ? 'nav-item nav-item--rail nav-item--bottom' : 'nav-item nav-item--bottom'
      }
      aria-label={label}
      {...(collapsed ? { title: label } : {})}
      onClick={onClick}
    >
      <span className="nav-item__icon">
        <Icon name={icon} />
      </span>
      {!collapsed && <span className="nav-item__name">{label}</span>}
    </button>
  );
}

/**
 * The left panel: spaces with colour monograms and counts, the six built-in views with icons and
 * counts (Needs me as an amber badge), then New space, Archived and Settings. It collapses to a
 * 56 px rail of icons (⌘\, the collapse button or the logo), and `Settings.panelCollapsed`
 * remembers the choice.
 */
export function Sidebar() {
  const { state, dispatch, actions } = useApp();
  const [creating, setCreating] = useState(false);
  const [archivedOpen, setArchivedOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  // The start-up scene's Settings dialog shows, on its tab, until it is closed (commands.md 4.1).
  const startup = state.startupDialog?.kind === 'settings' ? state.startupDialog : null;
  const startupTab: SettingsTabId | undefined = startup?.tab;
  const selection = state.selection;
  const collapsed = state.settings?.panelCollapsed ?? false;
  const toggle = () => void actions.updateSettings({ panelCollapsed: !collapsed });

  return (
    <nav
      className={collapsed ? 'sidebar sidebar--collapsed' : 'sidebar'}
      aria-label="Spaces and views"
    >
      <div className="sidebar__brand">
        {collapsed ? (
          <button
            type="button"
            className="sidebar__logo-button"
            aria-label="Expand the panel"
            aria-keyshortcuts={'Meta+\\'}
            title="Expand the panel (⌘\)"
            onClick={toggle}
          >
            <span className="sidebar__logo" aria-hidden="true" />
          </button>
        ) : (
          <>
            <span className="sidebar__logo" aria-hidden="true" />
            <span className="sidebar__name">Switchyard</span>
            <button
              type="button"
              className="btn btn--icon sidebar__collapse"
              aria-label="Collapse the panel"
              aria-keyshortcuts={'Meta+\\'}
              title="Collapse the panel (⌘\)"
              onClick={toggle}
            >
              <Icon name="panelCollapse" />
            </button>
          </>
        )}
      </div>

      {!collapsed && <h2 className="sidebar__heading">Spaces</h2>}
      <ul className="sidebar__list" aria-label="Spaces">
        {state.boards.map((board) => (
          <SpaceItem
            key={board.id}
            board={board}
            collapsed={collapsed}
            selected={selection?.kind === 'board' && selection.boardId === board.id}
            onSelect={() => actions.selectBoard(board.id)}
          />
        ))}
      </ul>

      {!collapsed && <h2 className="sidebar__heading">Views</h2>}
      {collapsed && <hr className="sidebar__rule" />}
      <ul className="sidebar__list" aria-label="Views">
        {state.views.map((view) => (
          <ViewItem
            key={view.id}
            view={view}
            collapsed={collapsed}
            selected={selection?.kind === 'view' && selection.viewId === view.id}
            onSelect={() => actions.selectView(view.id)}
          />
        ))}
      </ul>

      <div className="sidebar__spacer" />
      <KeepAwakeIndicator sessions={state.keepAwakeSessions} collapsed={collapsed} />
      <BottomRow
        icon="plus"
        label="New space"
        collapsed={collapsed}
        onClick={() => setCreating(true)}
      />
      <BottomRow
        icon="archive"
        label="Archived"
        collapsed={collapsed}
        onClick={() => setArchivedOpen(true)}
      />
      <BottomRow
        icon="sliders"
        label="Settings"
        collapsed={collapsed}
        onClick={() => setSettingsOpen(true)}
      />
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
