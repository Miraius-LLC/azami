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

const DELIVERY_TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const LOOKALIKE_TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

#[test]
fn delivery_frame_preserves_the_body_and_reads_only_the_last_frame() {
    use azami_message::DeliveryFrame;

    let lookalike = DeliveryFrame::new("delivery:other", LOOKALIKE_TOKEN).unwrap();
    let body = lookalike.append_to("first\r\nsecond\n");
    let frame = DeliveryFrame::new("delivery:job/42", DELIVERY_TOKEN).unwrap();
    let outbound = frame.append_to(&body);

    assert_eq!(
        outbound.strip_prefix(&body),
        Some(
            "\n\n[azami-delivery:v1 delivery:job/42 0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef]"
        ),
    );
    let parsed = DeliveryFrame::parse(&outbound).unwrap();
    assert_eq!(parsed.delivery_id(), "delivery:job/42");
    assert_eq!(parsed.correlation_token(), DELIVERY_TOKEN);
    assert!(!format!("{parsed:?}").contains(DELIVERY_TOKEN));
}

#[test]
fn delivery_frame_rejects_invalid_or_nonfinal_metadata() {
    use azami_message::DeliveryFrame;

    let frame = DeliveryFrame::new("delivery:job/42", DELIVERY_TOKEN).unwrap();
    let valid = frame.append_to("body");
    for invalid in [
        "ordinary user input".to_owned(),
        valid.replace(":v1", ":v2"),
        valid.replace(DELIVERY_TOKEN, "short"),
        valid.replace(DELIVERY_TOKEN, &DELIVERY_TOKEN.to_ascii_uppercase()),
        valid.replace("\n\n", "\n"),
        valid.trim_end_matches(']').to_owned(),
        format!("{valid}\nmore text"),
        format!("{valid}\n\n[azami-delivery:v1 delivery:other invalid]"),
    ] {
        assert!(DeliveryFrame::parse(&invalid).is_none());
    }
    assert!(DeliveryFrame::new("", DELIVERY_TOKEN).is_none());
    assert!(DeliveryFrame::new("delivery:bad\nnode", DELIVERY_TOKEN).is_none());
}

#[test]
fn compact_marker_round_trips_full_ids_and_rejects_malformed_frames() {
    use azami_message::DeliveryFrame;

    const TAG: &str = "AAECAwQFBgcICQoLDA0ODw";
    for id in [
        format!("delivery:message:message-write-{}", "9a".repeat(32)),
        format!("delivery:assign-{}", "2b".repeat(16)),
        "delivery:custom command".to_owned(),
    ] {
        let frame = DeliveryFrame::new(&id, TAG).unwrap();
        let text = frame.append_to("body");
        assert!(DeliveryFrame::contains_marker(&text));
        assert!(text.contains("[azami-delivery:v2 "));
        let parsed = DeliveryFrame::parse(&text).unwrap();
        assert_eq!(parsed.delivery_id(), id);
        assert_eq!(parsed.correlation_token(), TAG);
        assert!(!format!("{parsed:?}").contains(TAG));
        for invalid in [
            text.replace(TAG, "AAECAwQFBgcICQoLDA0ODx"),
            text.replace(TAG, DELIVERY_TOKEN),
            text.replace(":v2", ":v1"),
            text.replace(":v2", ":v3"),
            format!("{text}\nmore body"),
        ] {
            assert!(DeliveryFrame::contains_marker(&invalid));
            assert!(DeliveryFrame::parse(&invalid).is_none());
        }
    }
}

#[test]
fn public_delivery_reference_marks_input_without_proving_receipt() {
    use azami_message::DeliveryFrame;

    for prompt in [
        "body\n\n[azami-delivery:v3 1234abcd]",
        "body\n\n[azami-delivery:v3 delivery:complete]",
    ] {
        assert!(DeliveryFrame::contains_marker(prompt));
        if prompt.ends_with("1234abcd]") {
            let reference = DeliveryFrame::parse(prompt).unwrap();
            assert_eq!(reference.delivery_id(), "1234abcd");
            assert_eq!(reference.correlation_token(), "1234abcd");
        } else {
            assert!(DeliveryFrame::parse(prompt).is_none());
        }
    }
}
