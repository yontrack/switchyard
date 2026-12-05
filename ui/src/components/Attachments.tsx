import { useEffect, useState } from 'react';
import type { CardAttachment, CardDetail } from '../core/types';
import type { CoreApi } from '../core/api';
import { ATTACHMENT_WARNING_TEXT, formatSize } from '../domain/attachments';
import { userMessage } from '../domain/errors';
import { Icon } from './icons';

export interface AttachmentActions {
  error: string | null;
  busy: boolean;
  /** The file picker, then `card_attachments_add` with path sources. */
  pick: () => Promise<void>;
  addPaths: (paths: string[]) => Promise<void>;
  addBytes: (name: string, data: string) => Promise<void>;
  remove: (attachment: CardAttachment) => Promise<void>;
}

/** The three attachment commands of commands.md 4.13, with the error shown under the strip. */
export function useAttachmentActions(
  core: CoreApi,
  card: Pick<CardDetail, 'id'>,
  onChanged: () => void,
): AttachmentActions {
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function run(work: () => Promise<unknown>): Promise<void> {
    setBusy(true);
    setError(null);
    try {
      await work();
      onChanged();
    } catch (e) {
      setError(userMessage(e));
    } finally {
      setBusy(false);
    }
  }
  const addPaths = (paths: string[]) =>
    paths.length === 0
      ? Promise.resolve()
      : run(() =>
          core.cardAttachmentsAdd({
            cardId: card.id,
            files: paths.map((path) => ({ kind: 'path' as const, path })),
          }),
        );
  return {
    error,
    busy,
    addPaths,
    addBytes: (name, data) =>
      run(() =>
        core.cardAttachmentsAdd({ cardId: card.id, files: [{ kind: 'bytes', name, data }] }),
      ),
    pick: () =>
      run(async () => {
        const paths = await core.dialogPickFiles({ title: 'Attach files' });
        if (paths.length > 0) {
          await core.cardAttachmentsAdd({
            cardId: card.id,
            files: paths.map((path) => ({ kind: 'path' as const, path })),
          });
        }
      }),
    remove: (attachment) =>
      run(() => core.cardAttachmentRemove({ cardId: card.id, attachmentId: attachment.id })),
  };
}

function Thumbnail({
  core,
  cardId,
  attachment,
}: {
  core: CoreApi;
  cardId: string;
  attachment: CardAttachment;
}) {
  const [src, setSrc] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    core
      .cardAttachmentPreview({ cardId, attachmentId: attachment.id })
      .then((p) => {
        if (live) setSrc(`data:${p.mimeType};base64,${p.data}`);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [core, cardId, attachment.id]);
  return src === null ? (
    <Icon name="file" />
  ) : (
    <img className="attachment__thumb" src={src} alt={attachment.name} />
  );
}

/**
 * The attachments under the prompt: a chip per file (thumbnail for an image, icon otherwise),
 * a warning when the agent cannot read the format, and, when `actions` is set, a remove button
 * per chip and the picker button. Without `actions` the strip is read-only.
 */
export function AttachmentStrip({
  core,
  card,
  actions,
}: {
  core: CoreApi;
  card: Pick<CardDetail, 'id' | 'attachments'>;
  actions: AttachmentActions | null;
}) {
  return (
    <div className="attachments" role="group" aria-label="Attachments">
      {card.attachments.length > 0 && (
        <ul className="attachments__list">
          {card.attachments.map((a) => (
            <li key={a.id} className="attachment" title={`${a.path} (${formatSize(a.sizeBytes)})`}>
              <span className="attachment__icon">
                {a.kind === 'image' ? (
                  <Thumbnail core={core} cardId={card.id} attachment={a} />
                ) : (
                  <Icon name={a.kind === 'pdf' ? 'pdf' : 'file'} />
                )}
              </span>
              <span className="attachment__name">{a.name}</span>
              {a.warning !== null && (
                <span
                  className="attachment__warning"
                  role="img"
                  aria-label={`Warning: ${ATTACHMENT_WARNING_TEXT[a.warning]}`}
                  title={ATTACHMENT_WARNING_TEXT[a.warning]}
                >
                  <Icon name="warning" />
                </span>
              )}
              {actions && (
                <button
                  type="button"
                  className="attachment__remove"
                  aria-label={`Remove ${a.name}`}
                  title="Remove this attachment"
                  disabled={actions.busy}
                  onClick={() => void actions.remove(a)}
                >
                  <Icon name="close" />
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
      {actions && (
        <button
          type="button"
          className="btn"
          disabled={actions.busy}
          title="Attach images or files. You can also paste an image or drop files on the prompt."
          onClick={() => void actions.pick()}
        >
          <Icon name="paperclip" />
          Attach files
        </button>
      )}
      {actions?.error && (
        <p role="alert" className="form__error">
          {actions.error}
        </p>
      )}
    </div>
  );
}
