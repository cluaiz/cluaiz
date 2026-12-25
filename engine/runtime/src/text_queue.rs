//! The text of one request on its way from the model to its reader. The thread that runs the model may
//! serve other requests too (`batch_host`), so it only appends here and never waits; a task hands the
//! pieces on as the reader takes them. Pieces stay as they are: the error token is one piece of its own
//! (`host::stream_error`).
//!
//! Text the reader has not taken may grow up to `serving.max_unread_bytes`. Beyond that the request ends:
//! the text up to there still goes out, with one error after it.

use crate::host::error_token;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::mpsc;

/// The model's end. The reader's channel stays open until every handle is dropped and all text is taken.
#[derive(Clone)]
pub(crate) struct TextQueue {
    pieces: mpsc::UnboundedSender<String>,
    reader: mpsc::Sender<String>,
    /// Bytes appended and not yet in the reader's channel
    unread: Arc<AtomicUsize>,
    /// 0: no limit
    limit: usize,
    /// The limit was passed: nothing more is taken
    behind: Arc<AtomicBool>,
}

impl TextQueue {
    /// A queue in front of `reader`, with the user's limit. Call it on the async runtime.
    pub(crate) fn new(reader: mpsc::Sender<String>) -> Self {
        Self::with_limit(reader, cluaiz_core::Settings::current().serving.max_unread_bytes)
    }

    pub(crate) fn with_limit(reader: mpsc::Sender<String>, limit: usize) -> Self {
        let (pieces, mut waiting) = mpsc::unbounded_channel::<String>();
        let unread = Arc::new(AtomicUsize::new(0));
        let (to, count) = (reader.clone(), unread.clone());
        tokio::spawn(async move {
            while let Some(piece) = waiting.recv().await {
                let bytes = piece.len();
                if to.send(piece).await.is_err() {
                    return;
                }
                count.fetch_sub(bytes, Ordering::AcqRel);
            }
        });
        Self { pieces, reader, unread, limit, behind: Arc::default() }
    }

    /// Appends a piece; false when the request must end (the reader has left, or is too far behind)
    pub(crate) fn push(&self, piece: String) -> bool {
        if self.behind.load(Ordering::Acquire) || self.reader.is_closed() {
            return false;
        }
        let bytes = piece.len();
        let before = self.unread.fetch_add(bytes, Ordering::AcqRel);
        // A reader with nothing waiting is not behind, however large the piece is
        if self.limit > 0 && before > 0 && before + bytes > self.limit {
            self.fail(format!(
                "The answer was stopped because its reader is too far behind: more than {} bytes of text were waiting (serving.max_unread_bytes)",
                self.limit
            ));
            self.behind.store(true, Ordering::Release);
            return false;
        }
        self.pieces.send(piece).is_ok()
    }

    /// The error that ends the stream; a request that already has one gets no second
    pub(crate) fn fail(&self, error: impl std::fmt::Display) {
        if !self.behind.load(Ordering::Acquire) {
            let _ = self.pieces.send(error_token(error));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_large_piece_is_no_reason_to_stop_a_reader_with_nothing_waiting() {
        let (tx, mut rx) = mpsc::channel(1);
        let queue = TextQueue::with_limit(tx, 10);
        assert!(queue.push("x".repeat(100)));
        assert_eq!(rx.recv().await.map(|piece| piece.len()), Some(100));
        while queue.unread.load(Ordering::Acquire) > 0 {
            tokio::task::yield_now().await;
        }
        assert!(queue.push("next".into()));
    }

    #[tokio::test]
    async fn no_text_for_a_reader_that_has_left() {
        let (tx, rx) = mpsc::channel(1);
        let queue = TextQueue::with_limit(tx, 0);
        assert!(queue.push("a".into()));
        drop(rx);
        assert!(!queue.push("b".into()));
    }
}
