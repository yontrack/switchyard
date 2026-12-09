import { useId, useState, type CSSProperties, type FormEvent } from 'react';
import {
  DndContext,
  KeyboardSensor,
  PointerSensor,
  closestCenter,
  useSensor,
  useSensors,
  type DragEndEvent,
} from '@dnd-kit/core';
import {
  SortableContext,
  sortableKeyboardCoordinates,
  useSortable,
  verticalListSortingStrategy,
} from '@dnd-kit/sortable';
import { CSS } from '@dnd-kit/utilities';
import type {
  Board,
  BoardId,
  BoardRepository,
  BoardRepositoryInput,
  BoardRepositoryPatch,
  RepositoryId,
} from '../core/types';
import { userMessage } from '../domain/errors';
import { repositoryLabel, reorderTarget } from '../domain/repositories';
import { useApp, useCore } from '../state/AppProvider';
import { BoardInstructionsSection } from './BoardInstructions';
import { Dialog } from './Dialog';
import { BoardProfileSelect } from './ClaudeProfiles';
import { Menu } from './Menu';
import { SpaceIconSettings } from './SpaceIconSettings';

/** What the repository list shows for one entry. */
export type RepositoryRow = Pick<
  BoardRepository,
  'id' | 'path' | 'displayName' | 'baseRef' | 'branchPrefix' | 'primary'
>;

/**
 * What the list does with the user's edits. Each method resolves to an error message or null.
 * Space settings runs them against the core; the board creation dialog keeps them in memory.
 */
export interface RepositoryController {
  add(path: string): Promise<string | null>;
  update(id: RepositoryId, patch: BoardRepositoryPatch): Promise<string | null>;
  remove(id: RepositoryId): Promise<string | null>;
  reorder(id: RepositoryId, toIndex: number): Promise<string | null>;
  setPrimary(id: RepositoryId | null): Promise<string | null>;
}

/** Where a newly added repository's branches start, until the user edits it. */
export const DEFAULT_BASE_REF = 'origin/main';

const REPOSITORIES_HINT =
  'Each card picks some of these, and works in a new worktree of each on its own branch. The default is preselected on new cards.';

function RepositoryItem({
  repo,
  index,
  count,
  controller,
  onError,
}: {
  repo: RepositoryRow;
  index: number;
  count: number;
  controller: RepositoryController;
  onError: (message: string | null) => void;
}) {
  const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({
    id: repo.id,
  });
  const style: CSSProperties = { transform: CSS.Transform.toString(transform), transition };
  const label = repositoryLabel(repo);
  const [editing, setEditing] = useState(false);
  const [displayName, setDisplayName] = useState(repo.displayName ?? '');
  const [baseRef, setBaseRef] = useState(repo.baseRef ?? '');
  const [prefix, setPrefix] = useState(repo.branchPrefix);
  const ids = { name: useId(), ref: useId(), prefix: useId() };

  async function run(action: Promise<string | null>) {
    onError(await action);
  }
  async function save() {
    const message = await controller.update(repo.id, {
      displayName: displayName.trim() === '' ? null : displayName.trim(),
      baseRef: baseRef.trim() === '' ? null : baseRef.trim(),
      branchPrefix: prefix,
    });
    onError(message);
    if (message === null) setEditing(false);
  }

  return (
    <li
      ref={setNodeRef}
      style={style}
      className={isDragging ? 'brepo brepo--dragging' : 'brepo'}
      aria-label={`Repository ${label}`}
    >
      <div className="brepo__row">
        <button
          type="button"
          className="brepo__handle"
          aria-label={`Drag ${label} to reorder`}
          title="Drag to reorder"
          {...attributes}
          {...listeners}
        >
          ⠿
        </button>
        <div className="brepo__main">
          <div className="brepo__title">
            <span className="brepo__label">{label}</span>
            {repo.primary && (
              <span className="brepo__default" title="Preselected on new cards">
                Default
              </span>
            )}
          </div>
          <span className="brepo__path muted" title={repo.path}>
            <bdi>{repo.path}</bdi>
          </span>
          <div className="brepo__chips">
            <span className="brepo__chip" title="Prefix of the branch each card creates">
              Branches <code>{repo.branchPrefix}…</code>
            </span>
            <span className="brepo__chip" title="Where each new branch starts">
              From <code>{repo.baseRef ?? 'HEAD'}</code>
            </span>
          </div>
        </div>
        <Menu
          label={`Actions for ${label}`}
          // The last of several rows opens its menu upward, so it stays inside the dialog.
          className={count > 1 && index === count - 1 ? 'brepo__menu menu--up' : 'brepo__menu'}
          trigger="⋯"
          items={[
            { label: 'Edit…', onSelect: () => setEditing(true) },
            repo.primary
              ? {
                  label: 'Unset as default',
                  onSelect: () => void run(controller.setPrimary(null)),
                }
              : {
                  label: 'Make default',
                  onSelect: () => void run(controller.setPrimary(repo.id)),
                },
            ...(count > 1
              ? [
                  {
                    label: 'Move up',
                    disabled: index === 0,
                    onSelect: () => void run(controller.reorder(repo.id, index - 1)),
                  },
                  {
                    label: 'Move down',
                    disabled: index >= count - 1,
                    onSelect: () => void run(controller.reorder(repo.id, index + 1)),
                  },
                ]
              : []),
            {
              label: 'Remove',
              danger: true,
              onSelect: () => void run(controller.remove(repo.id)),
            },
          ]}
        />
      </div>
      {editing && (
        <div className="brepo__form form">
          <label htmlFor={ids.name} className="field__label">
            Display name (empty: the folder name)
          </label>
          <input
            id={ids.name}
            className="input"
            value={displayName}
            maxLength={200}
            onChange={(e) => setDisplayName(e.target.value)}
          />
          <label htmlFor={ids.ref} className="field__label">
            New branches start from (empty: the repository HEAD)
          </label>
          <input
            id={ids.ref}
            className="input"
            value={baseRef}
            onChange={(e) => setBaseRef(e.target.value)}
            placeholder="e.g. origin/main"
          />
          <label htmlFor={ids.prefix} className="field__label">
            Branch prefix
          </label>
          <input
            id={ids.prefix}
            className="input"
            value={prefix}
            onChange={(e) => setPrefix(e.target.value)}
          />
          <div className="dialog__actions">
            <button type="button" className="btn" onClick={() => setEditing(false)}>
              Cancel
            </button>
            <button type="button" className="btn btn--primary" onClick={() => void save()}>
              Save settings
            </button>
          </div>
        </div>
      )}
    </li>
  );
}

/** The ordered list of a board's repositories, with add, edit, remove, reorder and the primary star. */
export function RepositoryList({
  repositories,
  controller,
}: {
  repositories: readonly RepositoryRow[];
  controller: RepositoryController;
}) {
  const core = useCore();
  const [error, setError] = useState<string | null>(null);
  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 4 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }),
  );
  const ids = repositories.map((r) => r.id);

  async function add() {
    setError(null);
    try {
      const picked = await core.dialogPickDirectory({ title: 'Choose a git repository' });
      if (picked === null) return;
      setError(await controller.add(picked));
    } catch (e) {
      setError(userMessage(e));
    }
  }

  function onDragEnd(event: DragEndEvent) {
    const { active, over } = event;
    if (!over) return;
    const toIndex = reorderTarget(ids, String(active.id), String(over.id));
    if (toIndex === null) return;
    void controller.reorder(String(active.id), toIndex).then(setError);
  }

  return (
    <div className="brepos">
      {repositories.length === 0 ? (
        <p className="brepos__empty muted">This space has no repositories.</p>
      ) : (
        <DndContext sensors={sensors} collisionDetection={closestCenter} onDragEnd={onDragEnd}>
          <SortableContext items={ids} strategy={verticalListSortingStrategy}>
            <ul className="brepos__list" aria-label="Repositories">
              {repositories.map((repo, index) => (
                <RepositoryItem
                  key={repo.id}
                  repo={repo}
                  index={index}
                  count={repositories.length}
                  controller={controller}
                  onError={setError}
                />
              ))}
            </ul>
          </SortableContext>
        </DndContext>
      )}
      <div className="brepos__actions">
        <button type="button" className="btn" onClick={() => void add()}>
          <span aria-hidden="true">+ </span>
          Add repository
        </button>
      </div>
      {error && (
        <p role="alert" className="form__error">
          {error}
        </p>
      )}
    </div>
  );
}

/** Space settings: the repositories of one board, every change applied at once. */
export function BoardSettingsDialog({
  boardId,
  openPreview = false,
  onClose,
}: {
  boardId: BoardId;
  /** Opens "Preview effective instructions" at once (the start-up scene, issue #10). */
  openPreview?: boolean;
  onClose: () => void;
}) {
  const core = useCore();
  const { state, actions } = useApp();
  const [local, setLocal] = useState<Board | null>(null);
  const [profileError, setProfileError] = useState<string | null>(null);
  const known = state.boards.find((b) => b.id === boardId) ?? null;
  // The result of the last command is the freshest; the app state catches up after a refresh.
  const board = local !== null && local.updatedAt >= (known?.updatedAt ?? 0) ? local : known;

  async function apply(command: Promise<Board>): Promise<string | null> {
    try {
      setLocal(await command);
      await actions.refresh();
      return null;
    } catch (e) {
      return userMessage(e);
    }
  }
  const controller: RepositoryController = {
    add: (path) =>
      apply(core.boardRepositoryAdd({ boardId, repository: { path, baseRef: DEFAULT_BASE_REF } })),
    update: (repositoryId, patch) => apply(core.boardRepositoryUpdate({ repositoryId, patch })),
    remove: (repositoryId) => apply(core.boardRepositoryRemove({ repositoryId })),
    reorder: (repositoryId, toIndex) =>
      apply(core.boardRepositoryReorder({ repositoryId, toIndex })),
    setPrimary: (repositoryId) => apply(core.boardRepositorySetPrimary({ boardId, repositoryId })),
  };

  return (
    <Dialog
      title={board ? `Space settings: ${board.name}` : 'Space settings'}
      onClose={onClose}
      size="wide"
    >
      <div className="dialog__body form">
        <h3 className="dialog__subtitle">Icon</h3>
        {board && (
          <SpaceIconSettings
            board={board}
            onSet={(text, color) => apply(core.boardSetIcon({ boardId, text, color }))}
          />
        )}
        <h3 className="dialog__subtitle">Repositories</h3>
        <p className="dialog__hint muted">{REPOSITORIES_HINT}</p>
        <RepositoryList repositories={board?.repositories ?? []} controller={controller} />
        <h3 className="dialog__subtitle">Claude profile</h3>
        <BoardProfileSelect
          value={board?.claudeProfileId ?? null}
          disabled={board === null}
          onChange={(profileId) => {
            setProfileError(null);
            void apply(core.boardSetClaudeProfile({ boardId, profileId })).then(setProfileError);
          }}
        />
        {profileError && (
          <p role="alert" className="form__error">
            {profileError}
          </p>
        )}
        <h3 className="dialog__subtitle">Instructions</h3>
        {board && (
          <BoardInstructionsSection
            board={board}
            openPreviewOnMount={openPreview}
            onSaved={async (saved) => {
              setLocal(saved);
              await actions.refresh();
            }}
          />
        )}
      </div>
      <div className="dialog__actions">
        <button type="button" className="btn btn--primary" onClick={onClose} data-autofocus>
          Done
        </button>
      </div>
    </Dialog>
  );
}

let localCounter = 0;

/** The in-memory list of the board creation dialog, and what it sends as `repositories`. */
export function useDraftRepositories(): {
  rows: RepositoryRow[];
  controller: RepositoryController;
  inputs: () => BoardRepositoryInput[];
} {
  const [rows, setRows] = useState<RepositoryRow[]>([]);
  const controller: RepositoryController = {
    add: async (path) => {
      localCounter += 1;
      setRows((rs) => [
        ...rs,
        {
          id: `draft-${localCounter}`,
          path,
          displayName: null,
          baseRef: DEFAULT_BASE_REF,
          branchPrefix: 'sy/',
          primary: false,
        },
      ]);
      return null;
    },
    update: async (id, patch) => {
      setRows((rs) =>
        rs.map((r) =>
          r.id === id
            ? {
                ...r,
                ...(patch.displayName !== undefined ? { displayName: patch.displayName } : {}),
                ...(patch.baseRef !== undefined ? { baseRef: patch.baseRef } : {}),
                ...(patch.branchPrefix !== undefined ? { branchPrefix: patch.branchPrefix } : {}),
              }
            : r,
        ),
      );
      return null;
    },
    remove: async (id) => {
      setRows((rs) => rs.filter((r) => r.id !== id));
      return null;
    },
    reorder: async (id, toIndex) => {
      setRows((rs) => {
        const moved = rs.find((r) => r.id === id);
        if (!moved) return rs;
        const rest = rs.filter((r) => r.id !== id);
        rest.splice(Math.min(toIndex, rest.length), 0, moved);
        return rest;
      });
      return null;
    },
    setPrimary: async (id) => {
      setRows((rs) => rs.map((r) => ({ ...r, primary: r.id === id })));
      return null;
    },
  };
  const inputs = (): BoardRepositoryInput[] =>
    rows.map((r) => ({
      path: r.path,
      ...(r.displayName !== null ? { displayName: r.displayName } : {}),
      ...(r.baseRef !== null ? { baseRef: r.baseRef } : {}),
      branchPrefix: r.branchPrefix,
      primary: r.primary,
    }));
  return { rows, controller, inputs };
}

/** New space: a name and, optionally, its repositories. */
export function NewBoardDialog({ onClose }: { onClose: () => void }) {
  const core = useCore();
  const { actions } = useApp();
  const nameId = useId();
  const [name, setName] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [profileId, setProfileId] = useState<string | null>(null);
  const draft = useDraftRepositories();
  const valid = name.trim().length > 0 && [...name.trim()].length <= 200;

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!valid || busy) return;
    setBusy(true);
    setError(null);
    try {
      const repositories = draft.inputs();
      const board = await core.boardCreate({
        name: name.trim(),
        ...(repositories.length > 0 ? { repositories } : {}),
      });
      // board_create has no profile field: the choice is applied right after (commands.md 4.14).
      if (profileId !== null) await core.boardSetClaudeProfile({ boardId: board.id, profileId });
      await actions.refresh();
      actions.selectBoard(board.id);
      onClose();
    } catch (e) {
      setError(userMessage(e));
      setBusy(false);
    }
  }

  return (
    <Dialog title="New space" onClose={onClose} size="wide">
      <form onSubmit={(e) => void submit(e)}>
        <div className="dialog__body form">
          <label htmlFor={nameId} className="field__label">
            Space name
          </label>
          <input
            id={nameId}
            className="input"
            value={name}
            maxLength={200}
            onChange={(e) => setName(e.target.value)}
            data-autofocus
          />
          <h3 className="dialog__subtitle">Repositories</h3>
          <p className="dialog__hint muted">{REPOSITORIES_HINT}</p>
          <RepositoryList repositories={draft.rows} controller={draft.controller} />
          <h3 className="dialog__subtitle">Claude profile</h3>
          <BoardProfileSelect value={profileId} onChange={setProfileId} />
          {error && (
            <p role="alert" className="form__error">
              {error}
            </p>
          )}
        </div>
        <div className="dialog__actions">
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button type="submit" className="btn btn--primary" disabled={!valid || busy}>
            Create space
          </button>
        </div>
      </form>
    </Dialog>
  );
}
