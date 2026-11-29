import { useEffect, useState } from 'react';
import { createCore, type CoreApi } from './core/api';
import { BoardView } from './components/BoardView';
import { Drawer } from './components/Drawer';
import { Sidebar } from './components/Sidebar';
import { QuitDialog, Toasts } from './components/Toasts';
import { ViewPanel } from './components/ViewPanel';
import { AppProvider, useApp } from './state/AppProvider';
import './styles.css';

function Shell() {
  const { state } = useApp();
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
