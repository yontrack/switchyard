//! Flags on cards and the recent flag messages (`commands.md` section 4.16, issue #26), and
//! favourite cards (section 4.18).
//!
//! A flag never touches the state machine, the card's state, notifications, keep-awake, the
//! session or the session event log. Flag messages are user text: never logged.

use switchyard_model::{
    CardSetFavouriteRequest, CardSetFlagRequest, CardSummary, CoreError, DataChangeOp, DataEntity,
    FlagMessageRemoveRequest,
};
use switchyard_store::normalize_flag_message;

use crate::core::AppCore;
use crate::error::invalid;
use crate::inner::change;

/// The longest flag message, in Unicode scalar values after trim.
pub(crate) const FLAG_MESSAGE_MAX: usize = 200;

/// The trimmed message, `None` when empty; over 200 characters is `invalidArgument`.
fn checked_message(message: Option<&str>) -> Result<Option<String>, CoreError> {
    let message = normalize_flag_message(message);
    if message
        .as_ref()
        .is_some_and(|m| m.chars().count() > FLAG_MESSAGE_MAX)
    {
        return Err(invalid("message", "tooLong"));
    }
    Ok(message)
}

impl AppCore {
    /// `card_set_flag`: any existing card, archived or not, in any state, live included.
    /// `flagged: false` clears the flag and its message; the message is still length-checked.
    pub async fn card_set_flag(&self, req: CardSetFlagRequest) -> Result<CardSummary, CoreError> {
        let inner = &self.inner;
        let message = checked_message(req.message.as_deref())?;
        let ctx = inner.read_ctx_warm().await;
        let (row, list_changed) = inner
            .db(|s| s.card_set_flag(&req.card_id, req.flagged, message.as_deref(), inner.now()))?;
        let mut changes = vec![change(DataEntity::Card, &[&row.id], DataChangeOp::Upsert)];
        if list_changed {
            changes.push(change(DataEntity::FlagMessages, &[], DataChangeOp::Upsert));
        }
        inner.data_changed(changes);
        let mut all = inner.summaries(&ctx, vec![row])?;
        all.pop()
            .ok_or_else(|| crate::error::internal("card summary missing"))
    }

    /// `card_set_favourite` (`commands.md` section 4.18): any existing card, archived or not,
    /// in any state, live included.
    pub async fn card_set_favourite(
        &self,
        req: CardSetFavouriteRequest,
    ) -> Result<CardSummary, CoreError> {
        let inner = &self.inner;
        let ctx = inner.read_ctx_warm().await;
        let row = inner.db(|s| s.card_set_favourite(&req.card_id, req.favourite, inner.now()))?;
        inner.data_changed(vec![change(
            DataEntity::Card,
            &[&row.id],
            DataChangeOp::Upsert,
        )]);
        let mut all = inner.summaries(&ctx, vec![row])?;
        all.pop()
            .ok_or_else(|| crate::error::internal("card summary missing"))
    }

    /// `flag_messages_list`: the recent messages, most recent first, at most 10.
    pub async fn flag_messages_list(&self) -> Result<Vec<String>, CoreError> {
        self.inner.db(|s| s.flag_messages_list())
    }

    /// `flag_message_remove`: removes the message equal to the trimmed `message`; one not in
    /// the list changes nothing. A card's `flagMessage` never changes.
    pub async fn flag_message_remove(
        &self,
        req: FlagMessageRemoveRequest,
    ) -> Result<Vec<String>, CoreError> {
        let message = req.message.trim();
        let (list, changed) = self.inner.db(|s| s.flag_message_remove(message))?;
        if changed {
            self.inner.data_changed(vec![change(
                DataEntity::FlagMessages,
                &[],
                DataChangeOp::Upsert,
            )]);
        }
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_trimmed_empty_is_none_and_200_characters_is_the_limit() {
        assert_eq!(checked_message(None).unwrap(), None);
        assert_eq!(checked_message(Some("   ")).unwrap(), None);
        assert_eq!(
            checked_message(Some("  look  ")).unwrap().as_deref(),
            Some("look")
        );
        let limit = "é".repeat(FLAG_MESSAGE_MAX);
        assert_eq!(
            checked_message(Some(&format!(" {limit} ")))
                .unwrap()
                .as_deref(),
            Some(limit.as_str())
        );
        let err = checked_message(Some(&"é".repeat(FLAG_MESSAGE_MAX + 1))).unwrap_err();
        assert_eq!(err.code, switchyard_model::ErrorCode::InvalidArgument);
    }
}
