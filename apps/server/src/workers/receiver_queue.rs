//! Hold input back before an agent runtime drops it without telling the sender.
use super::{registry::DirectWindow, *};
use azami_agent_runtime::ReceiverQueue;
use azami_storage::messages::{MessageError, ReceiverBacklog};

/// A receiver whose starts were all lost must not stay held forever. Offer one
/// item after this much silence. Its start releases everything before it.
const SILENCE_MS: i64 = 30 * 60_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Input {
    Message,
    /// Input whose loss nobody would learn about.
    Notice,
    Task,
    Cancellation,
}

impl Input {
    /// Waiting Messages must not hold back a Task or its cancellation.
    fn is_urgent(self) -> bool {
        matches!(self, Self::Task | Self::Cancellation)
    }

    /// How long a receiver with too much unread input stays silent before it
    /// gets this input as a probe. Input that nobody would miss goes last, only
    /// when no sender's input was there to go first.
    fn probe_after_ms(self) -> i64 {
        match self {
            Self::Message | Self::Task => SILENCE_MS,
            Self::Notice | Self::Cancellation => 2 * SILENCE_MS,
        }
    }
}

/// Why input waits, and when to check again.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Hold {
    pub(super) wait: Duration,
    /// The receiver has too much unread input, so its next start can release this.
    pub(super) unread: bool,
}

/// The room left in one window during a dispatch pass.
pub(super) struct ReceiverRoom {
    limits: ReceiverQueue,
    backlog: ReceiverBacklog,
    awaits_answer: bool,
}

impl ReceiverRoom {
    /// Read the room in this window, unless its agent declares no limits.
    pub(super) async fn read(
        storage: &Storage,
        node: &str,
        observed: &DirectWindow,
    ) -> Result<Option<Self>, MessageError> {
        let (Some(limits), Some(window)) = (observed.receiver_queue, &observed.window_id) else {
            return Ok(None);
        };
        let launch = observed.foreground_launch.as_deref();
        Ok(Some(Self {
            limits,
            backlog: storage.receiver_backlog(node, window, launch).await?,
            awaits_answer: observed.awaits_answer,
        }))
    }

    /// Whether this input must wait.
    pub(super) fn hold(&self, input: Input) -> Option<Hold> {
        let (unread, reserved) = if input.is_urgent() {
            (self.limits.urgent_unread, 0)
        } else {
            (
                self.limits.unread,
                self.limits.urgent_burst.saturating_sub(self.limits.burst),
            )
        };
        let wait = |ms: i64, unread| {
            let wait = Duration::from_millis(ms.max(1).unsigned_abs());
            Some(Hold { wait, unread })
        };
        // A receiver without the start hook never reports that it read anything.
        if self.backlog.reports_starts && self.backlog.unread >= unread {
            let probe_after_ms = input.probe_after_ms();
            let silent_ms = self
                .backlog
                .latest_unread_ms
                .map_or(probe_after_ms, |latest| self.backlog.as_of_ms - latest);
            if silent_ms < probe_after_ms {
                return wait(probe_after_ms - silent_ms, true);
            }
            // An open question reads nothing, so a probe would only fill the queue.
            if self.awaits_answer {
                return wait(SILENCE_MS, true);
            }
        }
        let missing_ms =
            i64::from(reserved + 1) * i64::from(self.limits.refill_ms) - self.room_ms();
        if missing_ms > 0 {
            return wait(missing_ms, false);
        }
        None
    }

    /// Count input offered since this room was read.
    pub(super) fn hand_off(&mut self) {
        self.backlog.hand_off();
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
    /// Why a Task or cancellation must wait for this window, if it must.
    pub(super) async fn receiver_hold(
        &self,
        storage: &Storage,
        destination: &azami_formation::SeatBinding,
        input: Input,
    ) -> Option<Hold> {
        let observed = self.receiver_window(destination)?;
        match ReceiverRoom::read(storage, &destination.node_id, &observed).await {
            Ok(room) => room?.hold(input),
            Err(error) => {
                tracing::debug!(%error, "Could not read the receiver's backlog");
                None
            }
        }
    }

    /// Whether the agent in this window declares input limits.
    pub(crate) fn limits_input(&self, destination: &azami_formation::SeatBinding) -> bool {
        self.receiver_window(destination)
            .is_some_and(|window| window.receiver_queue.is_some())
    }

    fn receiver_window(&self, destination: &azami_formation::SeatBinding) -> Option<DirectWindow> {
        let node = &destination.node_id;
        match destination.window_id.as_deref() {
            Some(window) => self.direct_window(node, window),
            None => self.direct_windows(node)?.remove(&destination.pane_id),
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
            awaits_answer: false,
        }
    }

    fn take(room: &mut ReceiverRoom, input: Input) -> Option<Hold> {
        let hold = room.hold(input);
        if hold.is_none() {
            room.hand_off();
        }
        hold
    }

    fn unread(minutes: u64) -> Option<Hold> {
        Some(Hold {
            wait: Duration::from_secs(minutes * 60),
            unread: true,
        })
    }

    #[test]
    fn tasks_pass_a_pile_of_messages_up_to_their_own_limit() {
        assert_eq!(room(29, 0, 0).hold(Input::Message), None);
        assert_eq!(room(30, 60_000, 0).hold(Input::Message), unread(29));
        assert_eq!(room(30, 60_000, 0).hold(Input::Notice), unread(59));
        for (input, minutes) in [(Input::Task, 29), (Input::Cancellation, 59)] {
            assert_eq!(room(44, 60_000, 0).hold(input), None);
            assert_eq!(room(45, 60_000, 0).hold(input), unread(minutes));
        }
    }

    #[test]
    fn silence_releases_one_item_and_prefers_one_that_its_sender_would_miss() {
        for pile in [30, 45, 90] {
            let mut held = room(pile, SILENCE_MS, 0);
            assert_eq!(held.hold(Input::Notice), unread(30));
            assert_eq!(take(&mut held, Input::Message), None);
            assert_eq!(held.hold(Input::Message), unread(30));
        }
        let mut held = room(45, SILENCE_MS, 0);
        assert_eq!(held.hold(Input::Cancellation), unread(30));
        assert_eq!(take(&mut held, Input::Task), None);
        assert_eq!(held.hold(Input::Task), unread(30));
        // Nothing else was there to go first.
        for input in [Input::Notice, Input::Cancellation] {
            assert_eq!(room(45, 2 * SILENCE_MS, 0).hold(input), None);
        }
    }

    #[test]
    fn an_open_question_gets_no_probe() {
        let mut held = room(30, SILENCE_MS * 20, 0);
        held.awaits_answer = true;
        assert_eq!(held.hold(Input::Message), unread(30));
        let mut below = room(29, 0, 0);
        below.awaits_answer = true;
        assert_eq!(below.hold(Input::Message), None);
    }

    #[test]
    fn a_burst_leaves_room_for_tasks_and_then_refills_steadily() {
        let refill = Some(Hold {
            wait: Duration::from_millis(2_400),
            unread: false,
        });
        let mut burst = room(0, 0, 0);
        for _ in 0..25 {
            assert_eq!(take(&mut burst, Input::Message), None);
        }
        assert_eq!(burst.hold(Input::Message), refill);
        for _ in 0..3 {
            assert_eq!(take(&mut burst, Input::Task), None);
        }
        assert_eq!(burst.hold(Input::Task), refill);

        // 20 seconds restore eight places.
        let mut later = room(0, 0, 28);
        for _ in 0..5 {
            assert_eq!(take(&mut later, Input::Message), None);
        }
        assert!(later.hold(Input::Message).is_some());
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
            if let Some(Hold { wait, .. }) = room.hold(Input::Task) {
                let wait = i64::try_from(wait.as_millis()).unwrap();
                now += wait;
                kept_ms = (kept_ms + wait).min(60_000);
            } else {
                handed.push(now);
                kept_ms -= 2_000;
                assert!(kept_ms >= 0, "dropped after {} inputs", handed.len());
            }
        }
        assert!(handed.len() > 400);
    }
}
