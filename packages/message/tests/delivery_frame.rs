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
