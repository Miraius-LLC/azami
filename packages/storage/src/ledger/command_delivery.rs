//! Prepare Task delivery and cancellation Events inside the command transaction.

use std::collections::{HashMap, HashSet};

use azami_formation::{
    DeliveryDeferralReason, DeliveryId, Run, RunEvent, RunTransition, WindowTaskOrder,
};

use super::{
    DeliveryReservation, FENCED_OFFER_VERSION, GatedEventKind, LedgerActor, LedgerError,
    LedgerWriteTx, NewLedgerEvent, SCHEMA_VERSION, cancellation, compatible_deferral_reason,
    is_gated, recovery, require_active, transition_fields, transition_schema_version,
};

pub(super) async fn prepare_task_delivery(
    transaction: &mut LedgerWriteTx,
    first: &NewLedgerEvent,
    command: &str,
    projection: &mut Run,
    reserve: DeliveryReservation<'_>,
    kinds: &mut HashSet<(&'static str, i64)>,
) -> Result<[NewLedgerEvent; 2], LedgerError> {
    for event in [
        GatedEventKind::DeliveryDeferred,
        GatedEventKind::DeliveryOfferReserved,
    ] {
        if kinds.insert((event.name(), SCHEMA_VERSION)) {
            require_active(transaction, event.name(), SCHEMA_VERSION).await?;
        }
    }
    let registration = task_delivery(first, command, projection)?;
    let RunTransition::RegisterDelivery {
        delivery,
        destination,
        ..
    } = &registration.event.transition
    else {
        return Err(LedgerError::InvalidEvent);
    };
    let defer = |reason| RunTransition::DeferDelivery {
        delivery: delivery.clone(),
        generation: None,
        reason,
    };
    // Check registration and the current window's other seats in one read.
    let other_team_waiting = recovery::other_team_has_earlier_window_task(
        &mut transaction.0,
        projection.id(),
        destination,
        None,
        kinds.insert((GatedEventKind::DeliveryRegistered.name(), SCHEMA_VERSION)),
        WindowTaskOrder::Capacity,
        &mut HashMap::new(),
    )
    .await?;
    let earlier_cancellation = reserve
        .checks
        .cancellation_order
        .is_some_and(|worker_can_offer| {
            projection.has_earlier_unoffered_cancellation(destination, None, |_| {
                worker_can_offer(destination)
            })
        });
    let reservation = if other_team_waiting
        || earlier_cancellation
        || projection.has_earlier_window_task(destination, None, WindowTaskOrder::Capacity)
    {
        Err(DeliveryDeferralReason::WorkerQueueFull)
    } else {
        (reserve.reserve)(destination, None)
    };
    let transition = match reservation {
        Ok((generation, fenced)) => {
            match require_active(
                transaction,
                GatedEventKind::DeliveryCapacityDeferred.name(),
                SCHEMA_VERSION,
            )
            .await
            {
                Ok(()) => match fenced {
                    true => match require_active(
                        transaction,
                        GatedEventKind::DeliveryFencedOfferReserved.name(),
                        FENCED_OFFER_VERSION,
                    )
                    .await
                    {
                        Ok(()) => {
                            kinds.insert((
                                GatedEventKind::DeliveryFencedOfferReserved.name(),
                                FENCED_OFFER_VERSION,
                            ));
                            RunTransition::ReserveFencedDeliveryOffer {
                                delivery: delivery.clone(),
                                generation,
                                previous_generation: None,
                            }
                        }
                        Err(error) => return Err(error),
                    },
                    false => RunTransition::ReserveDeliveryOffer {
                        delivery: delivery.clone(),
                        generation,
                    },
                },
                // A legacy reader can still read an ordinary deferral.
                // Keep the Assignment visible without streaming an offer
                // whose overflow cannot be recorded.
                Err(LedgerError::EventKindUnavailable) if !fenced => {
                    defer(DeliveryDeferralReason::WorkerUnavailable)
                }
                Err(error) => return Err(error),
            }
        }
        Err(DeliveryDeferralReason::AwaitingFirstTurn) => {
            require_active(
                transaction,
                GatedEventKind::MemberSessionAttached.name(),
                SCHEMA_VERSION,
            )
            .await?;
            defer(DeliveryDeferralReason::AwaitingFirstTurn)
        }
        Err(reason) => defer(compatible_deferral_reason(transaction, reason).await?),
    };
    let (kind, _) = transition_fields(&transition);
    let version = transition_schema_version(&transition);
    if is_gated(kind, version) && kinds.insert((kind, version)) {
        require_active(transaction, kind, version).await?;
    }
    let outcome = NewLedgerEvent {
        event_id: format!("delivery-dispatch:{command}"),
        causation_id: Some(registration.event_id.clone()),
        event: RunEvent {
            run: first.event.run.clone(),
            transition,
        },
        ..registration.clone()
    };
    for entry in [&registration, &outcome] {
        projection
            .apply(&entry.event)
            .map_err(LedgerError::DeliveryTransition)?;
    }
    Ok([registration, outcome])
}

pub(super) async fn prepare_task_cancellation(
    transaction: &mut LedgerWriteTx,
    first: &NewLedgerEvent,
    command: &str,
    projection: &mut Run,
) -> Result<Option<NewLedgerEvent>, LedgerError> {
    if !matches!(first.event.transition, RunTransition::CancelTask { .. }) {
        return Ok(None);
    }
    require_active(
        transaction,
        GatedEventKind::CancellationNoticeRegistered.name(),
        SCHEMA_VERSION,
    )
    .await?;
    let notice = cancellation::registration(first, command, projection)?;
    projection
        .apply(&notice.event)
        .map_err(LedgerError::DeliveryTransition)?;
    Ok(Some(notice))
}

pub(super) fn task_delivery(
    first: &NewLedgerEvent,
    command: &str,
    projection: &Run,
) -> Result<NewLedgerEvent, LedgerError> {
    let RunTransition::IssueTask { task, .. } = &first.event.transition else {
        return Err(LedgerError::InvalidCommand);
    };
    let destination = projection
        .seat_binding(&task.member)
        .cloned()
        .ok_or(LedgerError::InvalidCommand)?;
    let delivery = DeliveryId(format!("delivery:{command}"));
    Ok(NewLedgerEvent {
        event_id: delivery.0.clone(),
        occurred_at: first.occurred_at,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: Some(destination.node_id.clone()),
        command_id: Some(command.to_owned()),
        causation_id: Some(first.event_id.clone()),
        event: RunEvent {
            run: first.event.run.clone(),
            transition: RunTransition::RegisterDelivery {
                delivery,
                task: task.id.clone(),
                destination,
            },
        },
    })
}
