//! `commands.md` section 4.13: files attached to a card's draft prompt.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use switchyard_model::{
    AttachmentKind, AttachmentPreview, AttachmentSource, CardAttachment,
    CardAttachmentPreviewRequest, CardAttachmentRemoveRequest, CardAttachmentsAddRequest,
    CoreError, DataChangeOp, DataEntity, ErrorCode,
};
use switchyard_state::SessionState;
use switchyard_store::NewAttachment;

use crate::attachments::{
    MAX_FILE_BYTES, MAX_PER_CARD, card_dir, check_name, create_dir, dto, free_name, kind_of,
    mime_of, read_head, too_large, too_many, warning_of,
};
use crate::core::AppCore;
use crate::error::{err, internal, invalid, not_found};
use crate::inner::{Inner, change, lock, new_id};

/// One checked source, before the copy.
enum Content {
    File(PathBuf),
    Bytes(Vec<u8>),
}

struct Checked {
    name: String,
    size: u64,
    content: Content,
}

impl Inner {
    /// The rule of `draftPrompt`: a draft, or an ended or failed card that is restartable.
    fn check_attachments_editable(&self, card_id: &str) -> Result<(), CoreError> {
        let card = self
            .db(|s| s.card_get(card_id))?
            .filter(|c| c.archived_at.is_none())
            .ok_or_else(|| not_found("card"))?;
        let state = self
            .hub
            .read_card(&card.id)
            .map_or(card.status.state, |l| l.status.state);
        let editable = !self.is_live(&card.id)
            && (state == SessionState::Draft
                || (matches!(state, SessionState::Ended | SessionState::Failed)
                    && self.flags_for(&card.id, state).1));
        if editable {
            Ok(())
        } else {
            Err(err(
                ErrorCode::InvalidState,
                "the attachments cannot be changed now",
            ))
        }
    }

    pub(crate) fn card_attachments(&self, card_id: &str) -> Result<Vec<CardAttachment>, CoreError> {
        let rows = self.db(|s| s.attachments_list(card_id))?;
        Ok(rows.iter().map(|r| dto(&self.data, r)).collect())
    }

    /// The whole add, blocking: check, copy, store; nothing kept on failure.
    fn add_blocking(
        &self,
        card_id: &str,
        files: Vec<AttachmentSource>,
    ) -> Result<Vec<CardAttachment>, CoreError> {
        let _guard = lock(&self.attachment_lock);
        self.check_attachments_editable(card_id)?;
        if files.is_empty() {
            return Err(invalid("files", "empty"));
        }
        let mut checked = Vec::with_capacity(files.len());
        for source in files {
            checked.push(check_source(source)?);
        }
        let existing = self.db(|s| s.attachments_list(card_id))?;
        let total = existing.len() + checked.len();
        if total > MAX_PER_CARD {
            return Err(too_many(total));
        }
        if let Some(big) = checked.iter().find(|c| c.size > MAX_FILE_BYTES) {
            return Err(too_large(big.size));
        }
        let mut taken: HashSet<String> = existing.iter().map(|r| r.name.to_lowercase()).collect();
        for c in &mut checked {
            c.name = free_name(&c.name, &taken);
            taken.insert(c.name.to_lowercase());
        }

        let dir = card_dir(&self.data, card_id)?;
        create_dir(&dir)?;
        let mut written: Vec<PathBuf> = Vec::new();
        let result = (|| {
            let mut items = Vec::with_capacity(checked.len());
            for c in &checked {
                let dst = dir.join(&c.name);
                written.push(dst.clone());
                let size = copy_one(c, &dst)?;
                let kind = kind_of(&c.name);
                let head = read_head(&dst)
                    .map_err(|_| err(ErrorCode::Storage, "an attachment could not be read"))?;
                items.push(NewAttachment {
                    id: new_id(),
                    name: c.name.clone(),
                    size_bytes: size,
                    kind,
                    warning: warning_of(kind, &head, size),
                });
            }
            self.db(|s| s.attachments_add(card_id, &items, self.now()))
        })();
        match result {
            Ok(rows) => Ok(rows.iter().map(|r| dto(&self.data, r)).collect()),
            Err(e) => {
                for path in &written {
                    let _ = std::fs::remove_file(path);
                }
                Err(e)
            }
        }
    }
}

fn check_source(source: AttachmentSource) -> Result<Checked, CoreError> {
    match source {
        AttachmentSource::Path { path } => {
            let path = PathBuf::from(path);
            let not_a_file = || invalid("path", "notAFile");
            if !path.is_absolute() {
                return Err(not_a_file());
            }
            let meta = std::fs::metadata(&path).map_err(|_| not_a_file())?;
            if !meta.is_file() {
                return Err(not_a_file());
            }
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .ok_or_else(not_a_file)?;
            check_name(&name)?;
            Ok(Checked {
                name,
                size: meta.len(),
                content: Content::File(path),
            })
        }
        AttachmentSource::Bytes { name, data } => {
            check_name(&name)?;
            let bytes = STANDARD
                .decode(data.as_bytes())
                .map_err(|_| invalid("data", "not base64"))?;
            Ok(Checked {
                name,
                size: bytes.len() as u64,
                content: Content::Bytes(bytes),
            })
        }
    }
}

/// Writes the copy (0600) and returns its size. A file that grew past the limit since it was
/// checked is refused.
fn copy_one(c: &Checked, dst: &Path) -> Result<u64, CoreError> {
    let storage = |_| err(ErrorCode::Storage, "an attachment could not be copied");
    match &c.content {
        Content::File(src) => {
            let copied =
                switchyard_platform::paths::copy_private_file_capped(src, dst, MAX_FILE_BYTES)
                    .map_err(|_| invalid("path", "notAFile"))?;
            if copied > MAX_FILE_BYTES {
                return Err(too_large(copied));
            }
            Ok(copied)
        }
        Content::Bytes(bytes) => {
            switchyard_platform::paths::write_private_file(dst, bytes).map_err(storage)?;
            Ok(bytes.len() as u64)
        }
    }
}

impl AppCore {
    /// `card_attachments_add`.
    pub async fn card_attachments_add(
        &self,
        req: CardAttachmentsAddRequest,
    ) -> Result<Vec<CardAttachment>, CoreError> {
        let inner = Arc::clone(&self.inner);
        let card_id = req.card_id.clone();
        let result =
            tokio::task::spawn_blocking(move || inner.add_blocking(&req.card_id, req.files))
                .await
                .map_err(|_| internal("adding attachments failed"))??;
        self.inner.data_changed(vec![change(
            DataEntity::Card,
            &[&card_id],
            DataChangeOp::Upsert,
        )]);
        Ok(result)
    }

    /// `card_attachment_remove`.
    pub async fn card_attachment_remove(
        &self,
        req: CardAttachmentRemoveRequest,
    ) -> Result<Vec<CardAttachment>, CoreError> {
        let inner = &self.inner;
        let rows = {
            let _guard = lock(&inner.attachment_lock);
            inner.check_attachments_editable(&req.card_id)?;
            let (removed, rows) =
                inner.db(|s| s.attachment_remove(&req.card_id, &req.attachment_id, inner.now()))?;
            if let Ok(dir) = card_dir(&inner.data, &req.card_id) {
                let _ = std::fs::remove_file(dir.join(&removed.name));
            }
            rows
        };
        inner.data_changed(vec![change(
            DataEntity::Card,
            &[&req.card_id],
            DataChangeOp::Upsert,
        )]);
        Ok(rows.iter().map(|r| dto(&inner.data, r)).collect())
    }

    /// `card_attachment_preview`: the bytes of an image attachment.
    pub async fn card_attachment_preview(
        &self,
        req: CardAttachmentPreviewRequest,
    ) -> Result<AttachmentPreview, CoreError> {
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || {
            if inner.db(|s| s.card_get(&req.card_id))?.is_none() {
                return Err(not_found("card"));
            }
            let row = inner
                .db(|s| s.attachment_get(&req.card_id, &req.attachment_id))?
                .ok_or_else(|| not_found("attachment"))?;
            if row.kind != AttachmentKind::Image {
                return Err(invalid("attachmentId", "notAnImage"));
            }
            let path = card_dir(&inner.data, &row.card_id)?.join(&row.name);
            let bytes = std::fs::read(&path).map_err(|_| not_found("attachment file"))?;
            Ok(AttachmentPreview {
                mime_type: mime_of(&row.name).to_string(),
                data: STANDARD.encode(bytes),
            })
        })
        .await
        .map_err(|_| internal("reading the attachment failed"))?
    }
}
