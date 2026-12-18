import { useEffect, useState } from 'react';
import {
  columnSwitchDirection,
  isModalOpen,
  isNewBoardNote,
  isNotesToggle,
  isShellToggle,
  SHELL_TOGGLE_EVENT,
  NEW_BOARD_NOTE_EVENT,
  isPanelToggle,
  NOTES_TOGGLE_EVENT,
} from './domain/shortcuts';
import { createCore, type CoreApi } from './core/api';
import { BoardView } from './components/BoardView';
import { Drawer } from './components/Drawer';
import { Sidebar } from './components/Sidebar';
import { QuitDialog, Toasts } from './components/Toasts';
import { ViewPanel } from './components/ViewPanel';
import { AppProvider, useApp } from './state/AppProvider';
import './styles.css';

/**
 * App-wide keys, taken in the capture phase so that they work wherever the focus is, the terminal
 * included: Cmd+Backslash toggles the left panel, Option+Cmd+Left/Right switch the column of a
 * space while a card is open, Option+Cmd+N toggles the Notes pane of the open card, Option+Cmd+T shows or hides the shell of the open card, Option+Cmd+J adds a note to the space's Notes column. They do nothing while a modal dialog is open.
 */
function useShortcuts() {
  const { state, dispatch, actions } = useApp();
  const collapsed = state.settings?.panelCollapsed ?? false;
  const cardOpen = state.openCardId !== null && state.selection?.kind === 'board';
  const openCard = state.openCardId !== null;
  const spaceShown = state.selection?.kind === 'board' && !openCard;
  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (isModalOpen()) return;
      if (isPanelToggle(event)) {
        event.preventDefault();
        event.stopPropagation();
        void actions.updateSettings({ panelCollapsed: !collapsed });
        return;
      }
      if (isNotesToggle(event)) {
        event.preventDefault();
        event.stopPropagation();
        if (openCard) window.dispatchEvent(new Event(NOTES_TOGGLE_EVENT));
        return;
      }
      if (isShellToggle(event)) {
        event.preventDefault();
        event.stopPropagation();
        if (openCard) window.dispatchEvent(new Event(SHELL_TOGGLE_EVENT));
        return;
      }
      if (isNewBoardNote(event)) {
        // Only a space's board with no card open shows the Notes column.
        if (spaceShown) {
          event.preventDefault();
          event.stopPropagation();
          window.dispatchEvent(new Event(NEW_BOARD_NOTE_EVENT));
        }
        return;
      }
      const direction = columnSwitchDirection(event);
      if (direction !== null && cardOpen) {
        event.preventDefault();
        event.stopPropagation();
        dispatch({ type: 'switchColumn', delta: direction });
      }
    }
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [actions, dispatch, collapsed, cardOpen, openCard, spaceShown]);
}

function Shell() {
  const { state } = useApp();
  useShortcuts();
  if (!state.ready) return <div className="loading">Loading</div>;
  return (
    <div className="app">
      <Sidebar />
      {state.selection?.kind === 'view' ? <ViewPanel /> : <BoardView />}
      <Drawer key={state.openCardId ?? 'none'} />
      <Toasts />
      <QuitDialog />
    </div>
  );
}

/** `core` is injected by tests; the app picks it from VITE_SWITCHYARD_CORE. */
export default function App({ core: injected }: { core?: CoreApi }) {
  const [core, setCore] = useState<CoreApi | null>(injected ?? null);
  const [failure, setFailure] = useState<string | null>(null);
  useEffect(() => {
    if (injected) return;
    createCore().then(setCore, () => setFailure('The core could not be started.'));
  }, [injected]);
  if (failure) return <div role="alert">{failure}</div>;
  if (!core) return <div className="loading">Loading</div>;
  return (
    <AppProvider core={injected ?? core}>
      <Shell />
    </AppProvider>
  );
}
