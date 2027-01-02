//! Hold input back before an agent runtime drops it without telling the sender.
use super::{registry::DirectWindow, *};
use azami_agent_runtime::ReceiverQueue;
use azami_storage::messages::{MessageError, ReceiverBacklog};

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
        let (unread, reserved) = match priority {
            InputPriority::Ordinary => (
                self.limits.unread,
                self.limits.urgent_burst.saturating_sub(self.limits.burst),
            ),
            InputPriority::Urgent => (self.limits.urgent_unread, 0),
        };
        let after = |ms: i64| Hold::After(Duration::from_millis(ms.max(1).unsigned_abs()));
        let now = self.backlog.as_of_ms;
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
        let missing_ms =
            i64::from(reserved + 1) * i64::from(self.limits.refill_ms) - self.room_ms();
        if missing_ms > 0 {
            return Err(after(missing_ms));
        }
        self.backlog.hand_off();
        Ok(())
    }

    /// Replay recent handoffs to find the remaining burst, as refill time.
    fn room_ms(&self) -> i64 {
        let refill_ms = i64::from(self.limits.refill_ms);
        let full = i64::from(self.limits.urgent_burst) * refill_ms;
        let (room, last) =
            self.backlog
                .recent_ms
                .iter()
                .fold((full, i64::MIN), |(room, last), &handed_ms| {
                    let room = room
                        .saturating_add(handed_ms.saturating_sub(last))
                        .min(full);
                    (room - refill_ms, handed_ms)
                });
        room.saturating_add(self.backlog.as_of_ms.saturating_sub(last))
            .min(full)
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
                burst: 25,
                urgent_burst: 28,
                refill_ms: 2_400,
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
    fn a_burst_leaves_room_for_tasks_and_then_refills_steadily() {
        use InputPriority::{Ordinary, Urgent};
        let mut burst = room(0, 0, 0);
        for _ in 0..25 {
            assert!(burst.take(Ordinary).is_ok());
        }
        let wait = Err(Hold::After(Duration::from_millis(2_400)));
        assert_eq!(burst.take(Ordinary), wait);
        for _ in 0..3 {
            assert!(burst.take(Urgent).is_ok());
        }
        assert_eq!(burst.take(Urgent), wait);

        // 20 seconds restore eight places.
        let mut later = room(0, 0, 28);
        for _ in 0..5 {
            assert!(later.take(Ordinary).is_ok());
        }
        assert!(later.take(Ordinary).is_err());
    }

    /// The receiver keeps 30 inputs at once and regains one every 2 seconds.
    #[test]
    fn a_long_backlog_never_outruns_the_receiver() {
        let mut handed = Vec::new();
        let (mut now, mut kept_ms) = (NOW, 60_000);
        for _ in 0..1_000 {
            let mut room = room(0, 0, 0);
            room.backlog.as_of_ms = now;
            room.backlog.recent_ms = handed
                .iter()
                .copied()
                .filter(|at| *at > now - azami_storage::messages::RATE_WINDOW_MS)
                .collect();
            match room.take(InputPriority::Urgent) {
                Ok(()) => {
                    handed.push(now);
                    kept_ms -= 2_000;
                    assert!(kept_ms >= 0, "dropped after {} inputs", handed.len());
                }
                Err(Hold::After(wait)) => {
                    let wait = i64::try_from(wait.as_millis()).unwrap();
                    now += wait;
                    kept_ms = (kept_ms + wait).min(60_000);
                }
                Err(Hold::UntilReceiverReads) => unreachable!(),
            }
        }
        assert!(handed.len() > 400);
    }
}
