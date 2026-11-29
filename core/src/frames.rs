//! The terminal `Channel` as a `FrameSink` (`events.md` section 4).

use switchyard_app::{FrameSink, FrameSinkClosed};
use switchyard_model::TerminalFrame;
use tauri::ipc::Channel;

/// Wraps the `Channel<TerminalFrame>` the UI passed to `terminal_attach`. A send that fails
/// means the webview dropped the channel: the core then drops the attachment and the session
/// keeps running.
pub struct ChannelSink(pub Channel<TerminalFrame>);

impl FrameSink for ChannelSink {
    fn send(&self, frame: TerminalFrame) -> Result<(), FrameSinkClosed> {
        self.0.send(frame).map_err(|_| FrameSinkClosed)
    }
}
