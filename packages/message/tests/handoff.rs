use std::{
    future::{Future, ready},
    sync::Mutex,
    task::{Context, Poll, Waker},
    time::{Duration, Instant, UNIX_EPOCH},
};

use azami_message::{
    HandoffAdapter, HandoffEvidence, HandoffKey, HandoffOutcome, HandoffRequest, MessageFuture,
};

#[derive(Default)]
struct Mailbox {
    input: Mutex<Vec<(String, String, String)>>,
}

fn delivered() -> HandoffOutcome {
    HandoffOutcome::Confirmed(HandoffEvidence {
        source: "mailbox".into(),
        reference: Some("write-7".into()),
        observed_at: Some(UNIX_EPOCH),
    })
}

impl HandoffAdapter for Mailbox {
    fn submit<'a>(&'a self, request: HandoffRequest<'a>) -> MessageFuture<'a, HandoffOutcome> {
        self.input.lock().unwrap().push((
            request.key.correlation_key.into(),
            request.key.destination.into(),
            request.text.into(),
        ));
        Box::pin(ready(delivered()))
    }

    fn lookup_evidence<'a>(
        &'a self,
        key: HandoffKey<'a>,
        _deadline: Instant,
    ) -> MessageFuture<'a, HandoffOutcome> {
        let recorded = self.input.lock().unwrap().iter().any(|(id, target, _)| {
            id.as_str() == key.correlation_key && target.as_str() == key.destination
        });
        Box::pin(ready(if recorded {
            delivered()
        } else {
            HandoffOutcome::Uncertain
        }))
    }
}

fn complete<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(result) => result,
        Poll::Pending => panic!("the fixture future must be ready"),
    }
}

#[test]
fn caller_keys_support_handoff_and_read_only_lookup() {
    let mailbox = Mailbox::default();
    let adapter: &dyn HandoffAdapter = &mailbox;
    let key = HandoffKey {
        correlation_key: "job/42",
        destination: "mailbox:7",
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    assert_eq!(
        complete(adapter.lookup_evidence(key, deadline)),
        HandoffOutcome::Uncertain,
    );
    assert!(mailbox.input.lock().unwrap().is_empty());

    let text = "first\r\nsecond\n";
    assert_eq!(
        complete(adapter.submit(HandoffRequest {
            key,
            text,
            deadline,
        })),
        delivered(),
    );
    assert_eq!(
        complete(adapter.lookup_evidence(key, deadline)),
        delivered()
    );
    assert_eq!(
        complete(adapter.lookup_evidence(
            HandoffKey {
                destination: "mailbox:8",
                ..key
            },
            deadline,
        )),
        HandoffOutcome::Uncertain,
    );
    assert_eq!(
        *mailbox.input.lock().unwrap(),
        [("job/42".to_owned(), "mailbox:7".to_owned(), text.to_owned())],
    );
}
