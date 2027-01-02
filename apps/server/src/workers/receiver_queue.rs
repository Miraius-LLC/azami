//! Hold input back before an agent runtime drops it without telling the sender.
use super::{registry::DirectWindow, *};
use azami_agent_runtime::ReceiverQueue;
use azami_storage::messages::{MessageError, RATE_WINDOW_MS, ReceiverBacklog};

/// A receiver whose starts were all lost must not stay held forever. Offer one
/// item after this much silence. Its start releases everything before it.
const SILENCE_MS: i64 = 30 * 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InputPriority {
    Ordinary,
    /// A Task or its cancellation, which waiting Messages must not hold back.
    Urgent,
}

/// When held input can be tried again.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Hold {
    After(Duration),
    /// Only a start or the end of the process makes room.
    UntilReceiverReads,
}

/// The room left in one window during a dispatch pass.
pub(super) struct ReceiverRoom {
    limits: ReceiverQueue,
    backlog: ReceiverBacklog,
}

impl ReceiverRoom {
    pub(super) async fn read(
        storage: &Storage,
        node: &str,
        window: &str,
        (limits, launch): (ReceiverQueue, Option<&str>),
    ) -> Result<Self, MessageError> {
        let backlog = storage.receiver_backlog(node, window, launch).await?;
        Ok(Self { limits, backlog })
    }

    /// Take one place for new input, or report when to try again.
    pub(super) fn take(&mut self, priority: InputPriority) -> Result<(), Hold> {
        let (unread, per_minute) = match priority {
            InputPriority::Ordinary => (self.limits.unread, self.limits.per_minute),
            InputPriority::Urgent => (self.limits.urgent_unread, self.limits.urgent_per_minute),
        };
        let after = |ms: i64| Hold::After(Duration::from_millis(ms.max(1).unsigned_abs()));
        let ReceiverBacklog {
            as_of_ms: now,
            recent_ms,
            ..
        } = &self.backlog;
        // A receiver without the start hook never reports that it read anything.
        if self.backlog.reports_starts && self.backlog.unread >= unread {
            let silent_ms = self
                .backlog
                .latest_unread_ms
                .map_or(SILENCE_MS, |latest| now - latest);
            if self.backlog.unread >= self.limits.urgent_unread {
                return Err(Hold::UntilReceiverReads);
            }
            if silent_ms < SILENCE_MS {
                return Err(after(SILENCE_MS - silent_ms));
            }
        }
        if let Some(oldest) = recent_ms.len().checked_sub(per_minute) {
            return Err(after(recent_ms[oldest] + RATE_WINDOW_MS - now));
        }
        self.backlog.hand_off();
        Ok(())
    }
}

impl WorkerConnections {
    /// Whether a Task or cancellation must wait for room in this window.
    pub(crate) async fn receiver_is_full(
        &self,
        storage: &Storage,
        destination: &azami_formation::SeatBinding,
    ) -> bool {
        let node = &destination.node_id;
        let observed = match destination.window_id.as_deref() {
            Some(window) => self.direct_window(node, window),
            None => self
                .direct_windows(node)
                .and_then(|mut windows| windows.remove(&destination.pane_id)),
        };
        let Some(DirectWindow {
            window_id: Some(window),
            receiver_queue: Some((limits, launch)),
            ..
        }) = observed
        else {
            return false;
        };
        match ReceiverRoom::read(storage, node, &window, (limits, launch.as_deref())).await {
            Ok(mut room) => room.take(InputPriority::Urgent).is_err(),
            Err(error) => {
                tracing::debug!(%error, "Could not read the receiver's backlog");
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 10_000_000;

    fn room(unread: usize, silent_ms: i64, recent: usize) -> ReceiverRoom {
        ReceiverRoom {
            limits: ReceiverQueue {
                unread: 30,
                urgent_unread: 45,
                per_minute: 20,
                urgent_per_minute: 25,
            },
            backlog: ReceiverBacklog {
                as_of_ms: NOW,
                unread,
                recent_ms: vec![NOW - 20_000; recent],
                latest_unread_ms: (unread > 0).then_some(NOW - silent_ms),
                reports_starts: true,
            },
        }
    }

    #[test]
    fn tasks_pass_a_pile_of_messages_up_to_their_own_limit() {
        use InputPriority::{Ordinary, Urgent};
        assert!(room(29, 0, 0).take(Ordinary).is_ok());
        assert_eq!(
            room(30, 60_000, 0).take(Ordinary),
            Err(Hold::After(Duration::from_secs(29 * 60)))
        );
        assert!(room(44, 60_000, 0).take(Urgent).is_ok());
        assert_eq!(
            room(45, 60_000, 0).take(Urgent),
            Err(Hold::UntilReceiverReads)
        );
    }

    #[test]
    fn silence_releases_one_item_and_never_passes_the_urgent_limit() {
        let mut held = room(30, SILENCE_MS, 0);
        assert!(held.take(InputPriority::Ordinary).is_ok());
        assert!(held.take(InputPriority::Ordinary).is_err());
        assert_eq!(
            room(45, SILENCE_MS * 20, 0).take(InputPriority::Ordinary),
            Err(Hold::UntilReceiverReads)
        );
    }

    #[test]
    fn the_rate_limit_names_the_next_free_time() {
        use InputPriority::{Ordinary, Urgent};
        let wait = Err(Hold::After(Duration::from_secs(40)));
        assert_eq!(room(0, 0, 20).take(Ordinary), wait);
        assert!(room(0, 0, 20).take(Urgent).is_ok());
        assert_eq!(room(0, 0, 25).take(Urgent), wait);
    }
}
