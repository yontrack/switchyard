import { useId, useState } from 'react';
import type { Tag } from '../core/types';
import { useApp, useCore } from '../state/AppProvider';
import { ColourInput } from './ColourInput';
import { ConfirmDialog, Dialog } from './Dialog';
import { TagChip } from './CardFace';

const PALETTE = [
  '#6366f1',
  '#14b8a6',
  '#ef4444',
  '#f59e0b',
  '#3b82f6',
  '#a855f7',
  '#ec4899',
  '#84cc16',
];

/** Create, recolour, rename and delete tags. Tags are global, shared by all boards. */
export function TagManager({ onClose }: { onClose: () => void }) {
  const core = useCore();
  const { state, actions } = useApp();
  const [name, setName] = useState('');
  const [color, setColor] = useState(PALETTE[0] ?? '#6366f1');
  const [deleting, setDeleting] = useState<Tag | null>(null);
  const nameId = useId();

  async function create() {
    if (name.trim() === '') return;
    if (await actions.guard(core.tagCreate({ name: name.trim(), color }))) {
      setName('');
      await actions.refresh();
    }
  }

  return (
    <Dialog title="Tags" onClose={onClose} size="wide">
      <div className="dialog__body">
        <ul className="tag-list">
          {state.tags.length === 0 && <li className="muted">No tags yet.</li>}
          {state.tags.map((tag) => (
            <li key={tag.id} className="tag-list__row">
              <TagChip tag={tag} />
              <ColourInput
                aria-label={`Colour of ${tag.name}`}
                value={tag.color}
                onCommit={(color) => {
                  void actions
                    .guard(core.tagUpdate({ tagId: tag.id, color }))
                    .then(() => actions.refresh());
                }}
              />
              <button
                type="button"
                className="btn btn--ghost"
                onClick={() => setDeleting(tag)}
                aria-label={`Delete tag ${tag.name}`}
              >
                Delete
              </button>
            </li>
          ))}
        </ul>
        <form
          className="tag-form"
          onSubmit={(e) => {
            e.preventDefault();
            void create();
          }}
        >
          <label htmlFor={nameId} className="field__label">
            New tag
          </label>
          <input
            id={nameId}
            className="input"
            value={name}
            maxLength={50}
            onChange={(e) => setName(e.target.value)}
            data-autofocus
          />
          <input
            type="color"
            aria-label="New tag colour"
            value={color}
            onChange={(e) => setColor(e.target.value)}
          />
          <button type="submit" className="btn btn--primary" disabled={name.trim() === ''}>
            Add tag
          </button>
        </form>
      </div>
      <div className="dialog__actions">
        <button type="button" className="btn" onClick={onClose}>
          Close
        </button>
      </div>
      {deleting && (
        <ConfirmDialog
          title="Delete tag"
          message={`Delete the tag "${deleting.name}"? It is removed from every card.`}
          confirmLabel="Delete tag"
          onCancel={() => setDeleting(null)}
          onConfirm={() => {
            const id = deleting.id;
            setDeleting(null);
            void actions.guard(core.tagDelete({ tagId: id })).then(() => actions.refresh());
          }}
        />
      )}
    </Dialog>
  );
}
