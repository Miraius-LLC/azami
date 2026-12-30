use super::*;
use azami_client::DeliveryPurpose;

const FRESH: &str = "delivery:message:fresh";
const NEXT: &str = "delivery:message:next";
const BUDGET: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug)]
enum Provider {
    Codex,
    Claude,
}

impl Provider {
    fn route(self) -> DirectDeliveryRoute {
        match self {
            Self::Codex => DirectDeliveryRoute::SessionQueue,
            Self::Claude => DirectDeliveryRoute::SessionSocket,
        }
    }
}

fn offer(id: &str, old: bool) -> Delivery {
    let mut offer = Delivery {
        delivery_id: id.into(),
        pane_id: "pane".into(),
        window_id: Some("window".into()),
        expected_session_id: "session".into(),
        action: DeliveryAction::DirectHandOff.into(),
        purpose: DeliveryPurpose::TeamMessage.into(),
        retransmission: old,
        short_reference: "abcd1234".into(),
        ..Default::default()
    };
    let message = offer.message.get_or_insert_default();
    message.message_id = id.strip_prefix("delivery:").unwrap().into();
    message.body = "Synthetic delivery".into();
    offer
}

#[derive(Default)]
struct Evidence {
    reads: usize,
    active_reads: usize,
    peak_reads: usize,
    inputs: Vec<(String, tokio::time::Instant, DirectDeliveryRoute)>,
}

async fn trial(provider: Provider, old: usize, response: Option<Duration>) -> Duration {
    let mut deliveries = DirectDeliveries::default();
    let evidence = Arc::new(Mutex::new(Evidence::default()));
    let (release, gate) = tokio::sync::watch::channel(false);
    let submit = |offer: Delivery, _, tracking: DirectTracking| {
        let evidence = evidence.clone();
        let mut gate = gate.clone();
        async move {
            if offer.retransmission {
                {
                    let mut seen = evidence.lock().unwrap();
                    seen.reads += 1;
                    seen.active_reads += 1;
                    seen.peak_reads = seen.peak_reads.max(seen.active_reads);
                }
                gate.wait_for(|open| *open).await.unwrap();
                match response {
                    Some(delay) => sleep(delay).await,
                    None => {
                        assert!(tokio::time::timeout(BUDGET, pending::<()>()).await.is_err());
                    }
                }
                evidence.lock().unwrap().active_reads -= 1;
            } else {
                assert!(tracking.started.route().is_none());
                evidence.lock().unwrap().inputs.push((
                    offer.delivery_id,
                    tokio::time::Instant::now(),
                    provider.route(),
                ));
            }
            Ok(AttemptOutcome::Complete)
        }
    };
    for index in 0..old {
        deliveries.push(
            offer(&format!("delivery:message:old-{index}"), true),
            &submit,
        );
    }
    for _ in 0..old {
        deliveries.advance(&submit).await.unwrap();
    }

    let sent = tokio::time::Instant::now();
    deliveries.push(offer(FRESH, false), &submit);
    deliveries.push(offer(NEXT, false), &submit);
    release.send_replace(true);
    while deliveries.has_work() {
        deliveries.advance(&submit).await.unwrap();
    }
    let evidence = evidence.lock().unwrap();
    assert_eq!(evidence.reads, old);
    assert_eq!(evidence.active_reads, 0);
    assert_eq!(evidence.peak_reads, 1);
    assert_eq!(
        evidence
            .inputs
            .iter()
            .map(|(id, _, route)| (id.as_str(), *route))
            .collect::<Vec<_>>(),
        [(FRESH, provider.route()), (NEXT, provider.route())],
        "the two fresh inputs must run in order and each run only once"
    );
    let wait = evidence.inputs[0].1 - sent;
    println!(
        "{provider:?}\t{old}\t{response:?}\t{}\t{}",
        wait.as_millis(),
        evidence.reads
    );
    wait
}

#[tokio::test(start_paused = true)]
async fn reconnect_queue_keeps_old_reads_out_of_the_input_slot() {
    println!("agent\told\tresponse\tfresh_wait_ms\told_checks");
    let mut waits = Vec::new();
    for provider in [Provider::Codex, Provider::Claude] {
        for old in [1, 9, 24] {
            for response in [
                Some(Duration::from_millis(100)),
                Some(Duration::from_millis(400)),
                None,
            ] {
                waits.push(trial(provider, old, response).await);
            }
        }
    }
    assert!(
        waits.into_iter().all(|wait| wait.is_zero()),
        "fresh input waited for an old read"
    );
}
