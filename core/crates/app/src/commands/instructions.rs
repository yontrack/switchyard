//! Instructions (`commands.md` section 4.15): `board_set_instructions` and
//! `instructions_preview`. The `settings_update` part is in `workspace.rs`.

use std::sync::Arc;

use switchyard_model::{
    Board, BoardSetInstructionsRequest, CoreError, DataChangeOp, DataEntity, InstructionsPreview,
    InstructionsPreviewRequest,
};

use crate::core::AppCore;
use crate::inner::{Inner, change};
use crate::instructions::validated;

impl Inner {
    /// [`Inner::gc_instruction_cache`] on the blocking pool.
    pub(crate) async fn gc_instruction_cache_async(self: &Arc<Self>) {
        let this = Arc::clone(self);
        let _ = tokio::task::spawn_blocking(move || this.gc_instruction_cache()).await;
    }
}

impl AppCore {
    /// `board_set_instructions`: validates, stores, emits a `board` upsert, then deletes the
    /// cache repositories nothing uses any more. Nothing is fetched here: the UI calls
    /// `instructions_preview` with `refresh` after saving a source.
    pub async fn board_set_instructions(
        &self,
        req: BoardSetInstructionsRequest,
    ) -> Result<Board, CoreError> {
        let inner = &self.inner;
        let instructions = validated(&req.instructions)?;
        let urls_before = inner.instruction_urls();
        let board = inner.db(|s| {
            s.board_set_instructions(
                &req.board_id,
                &instructions,
                req.ignore_global_instructions,
                inner.now(),
            )
        })?;
        inner.data_changed(vec![change(
            DataEntity::Board,
            &[&req.board_id],
            DataChangeOp::Upsert,
        )]);
        // Only a source added, removed or moved to another URL can leave a repository unused.
        if inner.instruction_urls() != urls_before {
            inner.gc_instruction_cache_async().await;
        }
        Ok(board)
    }

    /// `instructions_preview`: what a launch on the board (or, for `boardId` null, of the global
    /// level alone) would pass now. With `refresh` the sources taking part are fetched first;
    /// without, the network is never touched. Emits nothing.
    pub async fn instructions_preview(
        &self,
        req: InstructionsPreviewRequest,
    ) -> Result<InstructionsPreview, CoreError> {
        self.inner
            .preview_impl(req.board_id.as_deref(), req.refresh.unwrap_or(false))
            .await
    }
}
