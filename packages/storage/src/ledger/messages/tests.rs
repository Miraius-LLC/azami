use std::sync::atomic::{AtomicUsize, Ordering};

use azami_formation::{RoleId, SeatingActor, SeatingChange};

use super::*;
use crate::{ActiveMemberSeat, MemberPlacement, MigrationMode, Pool, ledger::v1};

const ORIGIN: &str = "https://messages.example.test";

struct Seat {
    placement: MemberPlacement,
    binding: SeatBinding,
    digest: [u8; 32],
}

impl Seat {
    fn scope(&self) -> MessageScope<'_> {
        MessageScope {
            team: &self.placement.seat.run,
            member: &self.placement.seat.member,
            binding: &self.binding,
            credential: (ORIGIN, &self.digest),
            confirm_live: &|_| Ok(()),
        }
    }

    fn team(&self) -> RunId {
        self.placement.seat.run.clone()
    }
}

async fn worker(storage: &Storage, node: &str, id: u8) {
    crate::test_fixtures::seed_enrolled_worker(storage, node, ORIGIN, &[id + 64; 32])
        .await
        .unwrap();
}

async fn seed_team(
    storage: &Storage,
    id: &str,
    owner: &str,
    node: &str,
    worker_id: u8,
) -> [Seat; 2] {
    seed_team_with_name(storage, id, owner, node, worker_id, None).await
}

async fn seed_team_with_name(
    storage: &Storage,
    id: &str,
    owner: &str,
    node: &str,
    worker_id: u8,
    name: Option<TeamName>,
) -> [Seat; 2] {
    seed_team_with_roles(
        storage,
        id,
        owner,
        name,
        [("lead", node, worker_id), ("worker", node, worker_id)],
    )
    .await
}

async fn seed_team_with_roles<const N: usize>(
    storage: &Storage,
    id: &str,
    owner: &str,
    name: Option<TeamName>,
    roles: [(&str, &str, u8); N],
) -> [Seat; N] {
    let team = RunId(id.into());
    let seats = roles.map(|(role, node, worker_id)| Seat {
        placement: MemberPlacement {
            seat: ActiveMemberSeat {
                run: team.clone(),
                member: MemberId(role.into()),
                role: RoleId(role.into()),
                team_name: name.clone(),
            },
            event_id: format!("{id}-{role}"),
            ended: false,
            inferred_task: None,
        },
        binding: SeatBinding {
            node_id: node.into(),
            pane_id: format!("{id}-{role}"),
            session_id: format!("session-{id}-{role}"),
        },
        digest: [worker_id + 64; 32],
    });
    seed_team_seats(storage, &team, owner, name, &seats).await;
    seats
}

async fn seed_team_seats(
    storage: &Storage,
    team: &RunId,
    owner: &str,
    name: Option<TeamName>,
    seats: &[Seat],
) {
    let mut start = v1::fixture_start();
    start.definition.roles = seats
        .iter()
        .map(|seat| azami_formation::Role {
            id: seat.placement.seat.role.clone(),
        })
        .collect();
    let operator = SeatingActor::Operator {
        operator_id: owner.into(),
    };
    let start_id = format!("{}-start", team.0);
    let entry = |event_id: &str, transition| NewLedgerEvent {
        event_id: event_id.into(),
        occurred_at: 1,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: None,
        command_id: Some(start_id.clone()),
        causation_id: None,
        event: RunEvent {
            run: team.clone(),
            transition,
        },
    };
    let mut tx = storage.begin_ledger_write().await.unwrap();
    append(
        tx.connection(),
        &entry(
            &start_id,
            RunTransition::StartWithSeating {
                name: Some(name.unwrap_or_else(|| v1::fixture_team_name(&team.0))),
                start,
                operator_id: owner.into(),
                communication_tag: None,
                source_run: None,
                seats: seats.len(),
            },
        ),
        Some(&operator),
        None,
        None,
    )
    .await
    .unwrap();
    for seat in seats {
        append(
            tx.connection(),
            &entry(
                &seat.placement.event_id,
                RunTransition::ChangeSeat(SeatingChange::Add {
                    role: seat.placement.seat.role.clone(),
                    member: seat.placement.seat.member.clone(),
                    binding: seat.binding.clone(),
                }),
            ),
            Some(&operator),
            None,
            None,
        )
        .await
        .unwrap();
    }
    tx.finish(Ok(())).await.unwrap();
}

async fn existing_prepare(
    storage: &Storage,
    seat: &Seat,
    route: MessageRoute,
    body: &str,
) -> MessagePreparation {
    storage
        .prepare_message(seat.scope(), route, Sha256::digest(body.as_bytes()).into())
        .await
        .unwrap()
}

async fn send(storage: &Storage, seat: &Seat, route: MessageRoute, body: &str) -> MessageReceipt {
    let prepared = existing_prepare(storage, seat, route, body).await;
    storage
        .submit_message(seat.scope(), &prepared.command_id, body)
        .await
        .unwrap()
        .receipt
}

// The debug build polls several nested ledger futures on this test thread.
fn run_message_contract<F: Future<Output = ()>>(work: impl FnOnce() -> F + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(work());
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn sqlite_message_storage_contract() {
    run_message_contract(|| async {
        let dir = tempfile::tempdir().unwrap();
        let storage = Storage::connect(&format!(
            "sqlite://{}?mode=rwc",
            dir.path().join("message.sqlite").display()
        ))
        .await
        .unwrap();
        Box::pin(contract(storage)).await;
    });
}

#[test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
fn postgres_message_storage_contract() {
    run_message_contract(|| async {
        let database = crate::PostgresDatabase::create().await.unwrap();
        let url = database.url().to_owned();
        let control = Storage::connect(&url).await.unwrap();
        let Pool::Postgres(pool) = &control.pool else {
            unreachable!()
        };
        sqlx::query("CREATE SCHEMA azami_message_fixture")
            .execute(pool)
            .await
            .unwrap();
        let options = url
            .parse::<sqlx::postgres::PgConnectOptions>()
            .unwrap()
            .options([("search_path", "azami_message_fixture")]);
        #[expect(
            clippy::disallowed_methods,
            reason = "Storage test uses an isolated disposable schema."
        )]
        let fixture = sqlx::PgPool::connect_with(options).await.unwrap();
        Box::pin(contract(Storage::from_pool(Pool::Postgres(fixture)))).await;
        sqlx::query("DROP SCHEMA azami_message_fixture CASCADE")
            .execute(pool)
            .await
            .unwrap();
    });
}

async fn short_message_references(storage: &Storage) {
    async fn relocate(storage: &Storage, seat: &mut Seat, destination: SeatBinding, command: &str) {
        let team = seat.team();
        let member = &seat.placement.seat.member;
        storage
            .rebind_member(
                crate::MemberRebind {
                    run: &team,
                    member,
                    previous_placement: &seat.placement.event_id,
                    destination: &destination,
                    binding_revision: command,
                    command_id: command,
                    occurred_at: 2,
                },
                crate::RebindAuthority::Owner("owner"),
                async |_| Ok(((), Ok(()))),
            )
            .await
            .unwrap();
        let (_, placement) = storage
            .read_rebind_placement(&team, &crate::RebindAuthority::Owner("owner"), member)
            .await
            .unwrap();
        seat.placement.event_id = placement;
        seat.binding = destination;
    }

    worker(storage, "node-short-a", 41).await;
    worker(storage, "node-short-b", 42).await;
    let [sender, local] = seed_team(storage, "run:short-source", "owner", "node-short-a", 41).await;
    let [mut recipient, _] = seed_team(
        storage,
        "run:short-destination",
        "owner",
        "node-short-b",
        42,
    )
    .await;
    let cross_team = MessageRoute::TeamCoordinator(recipient.team());
    let first = send(
        storage,
        &sender,
        cross_team.clone(),
        "Original short Message",
    )
    .await;
    let original = first.id.strip_prefix("message:").unwrap();
    let reference = original
        .strip_prefix("message-write-")
        .unwrap()
        .get(..8)
        .unwrap();
    let mut offers = storage
        .message_notice_candidates(&recipient.binding.node_id, "generation")
        .await
        .unwrap();
    let mut offer = offers.pop().expect("original native Message notice");
    assert_eq!(offer.message_id, first.id);
    assert_eq!(
        storage
            .message_notice_reference(&offer)
            .await
            .unwrap()
            .unwrap()
            .to_string(),
        reference
    );
    let original_destination = offer.destination.clone();
    offer.destination.pane_id = "unseated-pane".into();
    assert_eq!(
        storage.message_notice_reference(&offer).await.unwrap(),
        None
    );
    offer.destination = sender.binding.clone();
    assert_eq!(
        storage.message_notice_reference(&offer).await.unwrap(),
        None
    );
    offer.destination = original_destination;
    for seat in [&sender, &recipient] {
        let short = storage
            .read_message(seat.scope(), &reference.to_ascii_uppercase())
            .await
            .unwrap();
        assert_eq!(short.receipt, first);
    }
    assert!(matches!(
        storage.read_message(local.scope(), reference).await,
        Err(MessageError::FullIdRequired)
    ));
    assert!(matches!(
        storage.lookup_message(sender.scope(), reference).await.unwrap(),
        MessageOutcome::Recorded(result) if result.receipt == first
    ));
    assert!(matches!(
        storage.lookup_message(recipient.scope(), reference).await,
        Err(MessageError::FullIdRequired)
    ));
    let later = send(storage, &sender, cross_team, "A later Message").await;
    let body = "A colliding Message for a different recipient";
    let prepared = existing_prepare(
        storage,
        &sender,
        MessageRoute::OwnMember(local.placement.seat.member.clone()),
        body,
    )
    .await;
    let fill = if original.ends_with(&"f".repeat(56)) {
        "0"
    } else {
        "f"
    };
    let collision = format!("message-write-{reference}{}", fill.repeat(56));
    let mut writer = storage.begin_ledger_write().await.unwrap();
    let mut intent = decode_intent(
        &preparation(&mut writer.0, &prepared.command_id)
            .await
            .unwrap()
            .unwrap()
            .intent,
    )
    .unwrap();
    intent.digest = intent_digest(&collision, Sha256::digest(body.as_bytes()).into());
    let sealed = encode(&intent).unwrap();
    execute!(&mut writer.0, |conn| sqlx::query(
        "UPDATE azami_message_preparations SET command_id = $1, intent = $2 WHERE command_id = $3"
    )
    .bind(&collision)
    .bind(&sealed)
    .bind(&prepared.command_id)
    .execute(conn))
    .unwrap();
    writer.finish(Ok(())).await.unwrap();
    storage
        .submit_message(sender.scope(), &collision, body)
        .await
        .unwrap();
    let mut writer = storage.begin_ledger_write().await.unwrap();
    execute!(&mut writer.0, |conn| sqlx::query(
        "UPDATE azami_messages SET expires_ms = accepted_ms WHERE command_id = $1"
    )
    .bind(&collision)
    .execute(conn))
    .unwrap();
    writer.finish(Ok(())).await.unwrap();
    assert!(matches!(
        storage.read_message(recipient.scope(), reference).await,
        Err(MessageError::FullIdRequired)
    ));
    assert_eq!(
        storage.message_notice_reference(&offer).await.unwrap(),
        None
    );
    let also_pending = storage
        .message_notice_candidates(&recipient.binding.node_id, "generation")
        .await
        .unwrap()
        .into_iter()
        .find(|offer| offer.message_id == later.id)
        .expect("later native Message notice");
    assert!(
        storage
            .message_notice_reference(&also_pending)
            .await
            .unwrap()
            .is_some()
    );
    let other_team = RunId("run:short-second-seat".into());
    let mut placement = recipient.placement.clone();
    placement.seat.run = other_team.clone();
    placement.event_id = "short-second-seat-lead".into();
    let other = Seat {
        placement,
        binding: recipient.binding.clone(),
        digest: recipient.digest,
    };
    seed_team_seats(
        storage,
        &other_team,
        "owner",
        None,
        std::slice::from_ref(&other),
    )
    .await;
    assert_eq!(
        storage
            .message_notice_reference(&also_pending)
            .await
            .unwrap(),
        None
    );
    assert!(matches!(
        storage.lookup_message(sender.scope(), reference).await,
        Err(MessageError::FullIdRequired)
    ));
    let original_binding = recipient.binding.clone();
    let moved = SeatBinding {
        session_id: "short-destination-other-session".into(),
        ..original_binding.clone()
    };
    relocate(storage, &mut recipient, moved, "move-short-destination").await;
    assert!(matches!(
        storage.read_message(other.scope(), reference).await,
        Err(MessageError::FullIdRequired)
    ));
    assert!(matches!(
        storage.read_message(other.scope(), &first.id).await,
        Err(MessageError::NotFound)
    ));
    relocate(
        storage,
        &mut recipient,
        original_binding,
        "restore-short-destination",
    )
    .await;
    let page = storage
        .message_inbox(recipient.scope(), None, Some(1))
        .await
        .unwrap();
    let next = storage
        .message_inbox(recipient.scope(), page.next.as_deref(), Some(1))
        .await
        .unwrap();
    assert_eq!(next.messages[0].receipt.id, first.id);
    assert_eq!(
        storage
            .read_message(recipient.scope(), &first.id)
            .await
            .unwrap()
            .receipt,
        first
    );
    assert!(
        matches!(storage.lookup_message(sender.scope(), original).await.unwrap(),
        MessageOutcome::Recorded(receipt) if receipt.receipt == first)
    );
}

async fn contract(storage: Storage) {
    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    worker(&storage, "node-a", 1).await;
    worker(&storage, "node-b", 2).await;
    same_team_members_exchange_messages(&storage).await;
    let [lead, member] = seed_team(&storage, "run:a", "owner", "node-a", 1).await;
    let [other, bystander] = seed_team(&storage, "run:b", "owner", "node-b", 2).await;
    let entry = crate::MemberEntryQuery {
        binding: &lead.binding,
        team: Some(&lead.placement.seat.run),
        team_name: None,
        authorize: None,
        allow_ended_coordinator: false,
        infer_task: false,
    };
    let select = |seats: Vec<crate::MemberPlacement>| {
        let [seat] = seats.try_into().map_err(|_| "expected one sender")?;
        Ok((seat, ()))
    };
    let mut abandoned = None;
    let refused: Result<(), _> = storage
        .prepare_entry_message(
            entry,
            lead.scope().credential,
            MessageEntryIntent::Fresh(MessageRoute::OwnCoordinator.into()),
            [0; 32],
            select,
            |_, (), id, _| {
                abandoned = Some(id);
                Err("proof could not be issued")
            },
        )
        .await
        .unwrap();
    assert_eq!(refused, Err("proof could not be issued"));
    assert_eq!(
        storage
            .lookup_message(lead.scope(), &abandoned.unwrap())
            .await
            .unwrap(),
        MessageOutcome::Unavailable
    );
    let [foreign, _] = seed_team_with_name(
        &storage,
        "run:foreign",
        "different-owner",
        "node-b",
        2,
        Some(TeamName::parse("foreign").unwrap()),
    )
    .await;

    for (sender, route, expected) in [
        (
            &member,
            MessageRoute::TeamCoordinator(other.team()),
            MessageError::CrossTeamCoordinatorRequired,
        ),
        (
            &lead,
            MessageRoute::TeamCoordinator(foreign.team()),
            MessageError::DestinationUnavailable,
        ),
        (
            &lead,
            MessageRoute::TeamCoordinator(RunId("run:missing".into())),
            MessageError::DestinationUnavailable,
        ),
    ] {
        assert_eq!(
            storage
                .prepare_message(sender.scope(), route, [0; 32])
                .await,
            Err(expected)
        );
    }
    for address in ["foreign", "missing"] {
        assert_eq!(
            storage
                .prepare_message(
                    lead.scope(),
                    MessageDestination::TeamName(TeamName::parse(address).unwrap()),
                    [0; 32],
                )
                .await,
            Err(MessageError::DestinationUnavailable)
        );
    }
    let unauthorized = MessageScope {
        credential: (ORIGIN, &[0; 32]),
        ..lead.scope()
    };
    assert_eq!(
        storage
            .prepare_message(unauthorized, MessageRoute::OwnCoordinator, [0; 32])
            .await,
        Err(MessageError::Source)
    );

    let question = send(
        &storage,
        &member,
        MessageRoute::OwnCoordinator,
        "Request a decision",
    )
    .await;
    assert_eq!(
        storage
            .read_message(lead.scope(), &question.id)
            .await
            .unwrap()
            .body
            .as_deref(),
        Some("Request a decision")
    );
    let reply = send(
        &storage,
        &lead,
        MessageRoute::OwnMember(member.placement.seat.member.clone()),
        "Yes",
    )
    .await;
    assert_eq!(
        storage
            .read_message(member.scope(), &reply.id)
            .await
            .unwrap()
            .body
            .as_deref(),
        Some("Yes")
    );

    let route = MessageRoute::TeamCoordinator(other.team());
    let prepared =
        existing_prepare(&storage, &lead, route.clone(), "First cross-Team Message").await;
    assert!(matches!(
        storage
            .lookup_message(lead.scope(), &prepared.command_id)
            .await
            .unwrap(),
        MessageOutcome::Pending { .. }
    ));
    assert_eq!(
        storage
            .lookup_message(other.scope(), &prepared.command_id)
            .await
            .unwrap(),
        MessageOutcome::Unavailable
    );
    assert_eq!(
        storage
            .lookup_operator_announcement("owner", &prepared.command_id)
            .await
            .unwrap(),
        MessageOutcome::Unavailable
    );
    let checks = AtomicUsize::new(0);
    let fail_after_insert = |_: &MessagePlacement| {
        if checks.fetch_add(1, Ordering::SeqCst) == 0 {
            Ok(())
        } else {
            Err(LedgerError::SeatBindingChanged)
        }
    };
    let source = MessageScope {
        confirm_live: &fail_after_insert,
        ..lead.scope()
    };
    assert_eq!(
        storage.lookup_message(source, &prepared.command_id).await,
        Err(MessageError::Source),
        "a pending status must be withheld if the observation changes during lookup"
    );
    checks.store(0, Ordering::SeqCst);
    assert_eq!(
        storage
            .submit_message(source, &prepared.command_id, "First cross-Team Message")
            .await,
        Err(MessageError::Source)
    );
    assert!(
        storage
            .message_inbox(other.scope(), None, None)
            .await
            .unwrap()
            .messages
            .is_empty()
    );
    assert!(matches!(
        storage
            .lookup_message(lead.scope(), &prepared.command_id)
            .await
            .unwrap(),
        MessageOutcome::Pending { .. }
    ));

    let consumed = std::sync::atomic::AtomicUsize::new(0);
    let consume = || {
        consumed.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    };
    let (first, replay) = tokio::join!(
        storage.submit_entry_message(
            lead.scope(),
            &prepared.command_id,
            "First cross-Team Message",
            consume,
        ),
        storage.submit_entry_message(
            lead.scope(),
            &prepared.command_id,
            "First cross-Team Message",
            consume,
        ),
    );
    let first_write = first.unwrap();
    assert_eq!(
        storage
            .lookup_operator_announcement("owner", &prepared.command_id)
            .await
            .unwrap(),
        MessageOutcome::Unavailable
    );
    assert!(matches!(
        first_write.notice,
        MessageNotice::Pending {
            retrying: false,
            ..
        }
    ));
    assert_eq!(replay.unwrap(), first_write);
    let first = first_write.receipt.clone();
    assert_eq!(consumed.load(std::sync::atomic::Ordering::Relaxed), 2);
    let occurrences = |events: Vec<crate::LedgerEvent>, keep: fn(&RunTransition) -> bool| {
        events
            .iter()
            .filter(|row| {
                keep(&row.entry.event.transition)
                    && (row.entry.event_id == first.id
                        || row.entry.causation_id.as_deref() == Some(first.id.as_str()))
            })
            .count()
    };
    assert_eq!(
        occurrences(
            storage.read_run_events(&lead.team()).await.unwrap(),
            |transition| matches!(transition, RunTransition::RecordMessage { .. })
        ),
        1
    );
    assert_eq!(
        occurrences(
            storage.read_run_events(&other.team()).await.unwrap(),
            |transition| matches!(transition, RunTransition::RegisterMessageNotice { .. })
        ),
        1
    );
    let writer = storage.begin_ledger_write().await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        let exact = storage
            .read_message(other.scope(), &first.id)
            .await
            .unwrap();
        let page = storage
            .message_inbox(other.scope(), None, None)
            .await
            .unwrap();
        assert_eq!(exact.body.as_deref(), Some("First cross-Team Message"));
        assert_eq!(page.messages[0].receipt, exact.receipt);
    })
    .await
    .expect("both reads must finish while the writer fence is held");
    assert_eq!(
        tokio::time::timeout(
            std::time::Duration::from_secs(3),
            storage.lookup_message(lead.scope(), &prepared.command_id),
        )
        .await
        .expect("lookup must finish while the writer fence is held")
        .unwrap(),
        MessageOutcome::Recorded(first_write.clone())
    );
    assert_eq!(
        storage
            .lookup_message(other.scope(), &prepared.command_id)
            .await
            .unwrap(),
        storage
            .lookup_message(other.scope(), "unknown")
            .await
            .unwrap(),
        "a foreign receipt must be indistinguishable from an unknown command"
    );
    writer.finish(Ok(())).await.unwrap();
    let checks = AtomicUsize::new(0);
    let reject_after_source = |_: &MessagePlacement| {
        (checks.fetch_add(1, Ordering::Relaxed) == 0)
            .then_some(())
            .ok_or(LedgerError::SeatBindingChanged)
    };
    let changed = MessageScope {
        confirm_live: &reject_after_source,
        ..other.scope()
    };
    assert!(matches!(
        storage.read_message(changed, &first.id).await,
        Err(MessageError::Source)
    ));
    checks.store(0, Ordering::Relaxed);
    assert!(matches!(
        storage.message_inbox(changed, None, None).await,
        Err(MessageError::Source)
    ));
    storage
        .seal_message(lead.scope(), &prepared.command_id)
        .await
        .unwrap();
    assert_eq!(
        storage
            .lookup_message(lead.scope(), &prepared.command_id)
            .await
            .unwrap(),
        MessageOutcome::Recorded(first_write.clone())
    );
    assert_eq!(
        storage
            .submit_message(lead.scope(), &prepared.command_id, "changed body")
            .await,
        Err(MessageError::Conflict)
    );
    assert_eq!(
        storage
            .submit_message(
                other.scope(),
                &prepared.command_id,
                "First cross-Team Message"
            )
            .await,
        Err(MessageError::OutcomeUnavailable)
    );
    for outsider in [&bystander, &foreign] {
        assert!(matches!(
            storage.read_message(outsider.scope(), &first.id).await,
            Err(MessageError::NotFound)
        ));
    }

    let second = send(&storage, &lead, route.clone(), "Second cross-Team Message").await;
    let first_page = storage
        .message_inbox(other.scope(), None, Some(1))
        .await
        .unwrap();
    assert_eq!(first_page.messages[0].receipt, second);
    let cursor = first_page.next.unwrap();
    let third = send(&storage, &lead, route.clone(), "Third cross-Team Message").await;
    let next_page = storage
        .message_inbox(other.scope(), Some(&cursor), Some(1))
        .await
        .unwrap();
    assert_eq!(next_page.messages[0].receipt, first);
    assert!(next_page.next.is_none());
    assert!(matches!(
        storage
            .message_inbox(bystander.scope(), Some(&cursor), None)
            .await,
        Err(MessageError::Page)
    ));
    assert_eq!(
        storage
            .message_inbox(other.scope(), None, Some(1))
            .await
            .unwrap()
            .messages[0]
            .receipt,
        third
    );

    // Simulate a restore that lost a body without losing its durable receipt.
    let original_body = "First cross-Team Message";
    let command = first.id.strip_prefix("message:").unwrap();
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let sequence = query!(&mut tx, |conn| {
        sqlx::query_scalar::<_, i64>("SELECT sequence FROM azami_messages WHERE command_id = $1")
            .bind(command)
            .fetch_one(conn)
    })
    .unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("DELETE FROM azami_message_bodies WHERE sequence = $1")
            .bind(sequence)
            .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert!(matches!(
        storage.read_message(other.scope(), &first.id).await,
        Err(MessageError::BodyMissing)
    ));
    assert!(matches!(
        storage.message_inbox(other.scope(), None, None).await,
        Err(MessageError::BodyMissing)
    ));
    assert!(matches!(
        storage.read_message(foreign.scope(), &first.id).await,
        Err(MessageError::NotFound)
    ));
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("INSERT INTO azami_message_bodies (body, sequence) VALUES ($1, $2)")
            .bind(original_body.as_bytes())
            .bind(sequence)
            .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    let expired = existing_prepare(&storage, &lead, route.clone(), "Try after expiry").await;
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_message_preparations SET deadline_ms = 1 WHERE command_id = $1")
            .bind(&expired.command_id)
            .execute(conn)
    })
    .unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_messages SET expires_ms = 1 WHERE recipient_team = $1")
            .bind(&other.placement.seat.run.0)
            .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(
        storage
            .lookup_message(lead.scope(), &expired.command_id)
            .await
            .unwrap(),
        MessageOutcome::Unavailable
    );
    assert_eq!(
        storage
            .submit_message(lead.scope(), &expired.command_id, "Try after expiry")
            .await,
        Err(MessageError::OutcomeUnavailable)
    );
    assert_eq!(
        storage
            .prepare_entry_message(
                entry,
                lead.scope().credential,
                MessageEntryIntent::Resume(expired.command_id.clone()),
                Sha256::digest(b"Try after expiry").into(),
                select,
                |_, (), id, _| Ok(id),
            )
            .await,
        Err(MessageError::OutcomeUnavailable)
    );
    assert!(
        storage
            .read_message(other.scope(), &first.id)
            .await
            .unwrap()
            .body
            .is_none()
    );
    assert_eq!(storage.sweep_messages().await.unwrap(), (1, 3));
    assert_eq!(
        storage
            .submit_message(lead.scope(), &expired.command_id, "Try after expiry")
            .await,
        Err(MessageError::OutcomeUnavailable)
    );
    assert_eq!(
        storage
            .lookup_message(lead.scope(), &prepared.command_id)
            .await
            .unwrap(),
        MessageOutcome::Recorded(first_write.clone())
    );
    assert!(
        storage
            .read_message(other.scope(), &first.id)
            .await
            .unwrap()
            .body
            .is_none()
    );

    sweep_full_batch(&storage, &lead, route.clone()).await;

    let unused = existing_prepare(&storage, &lead, route.clone(), "Seal first").await;
    storage
        .seal_message(lead.scope(), &unused.command_id)
        .await
        .unwrap();
    assert_eq!(
        storage
            .submit_message(lead.scope(), &unused.command_id, "Seal first")
            .await,
        Err(MessageError::OutcomeUnavailable)
    );
    let secret = "Bearer aSyntheticFixtureValue123456";
    let rejected = existing_prepare(&storage, &lead, route.clone(), secret).await;
    assert_eq!(
        storage
            .submit_message(lead.scope(), &rejected.command_id, secret)
            .await,
        Err(MessageError::Secret)
    );

    notice_reservations(&storage, &lead, &other, &prepared).await;
    placement_changes(&storage, &lead, &other, &bystander, &first, route.clone()).await;
    quotas(&storage, &lead, &other, route.clone()).await;
    let [closing, _] = seed_team(&storage, "run:closing", "owner", "node-a", 1).await;
    let closing_route = MessageRoute::TeamCoordinator(closing.team());
    let pending = existing_prepare(&storage, &lead, closing_route.clone(), "Before close").await;
    let committed = send(&storage, &lead, closing_route.clone(), "Commit first").await;
    storage
        .append_run_end(
            &NewLedgerEvent {
                event_id: "close-message-fixture".into(),
                occurred_at: 2,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: None,
                command_id: Some("close-message-fixture".into()),
                causation_id: None,
                event: RunEvent {
                    run: closing.team(),
                    transition: RunTransition::End,
                },
            },
            &SeatingActor::Operator {
                operator_id: "owner".into(),
            },
            None,
        )
        .await
        .unwrap();
    assert_eq!(
        storage
            .prepare_message(lead.scope(), closing_route, [0; 32])
            .await,
        Err(MessageError::DestinationUnavailable)
    );
    assert_eq!(
        storage
            .submit_message(lead.scope(), &pending.command_id, "Before close")
            .await,
        Err(MessageError::DestinationUnavailable)
    );
    assert_eq!(
        storage
            .read_message(lead.scope(), &committed.id)
            .await
            .unwrap()
            .body
            .as_deref(),
        Some("Commit first")
    );
    assert!(matches!(
        storage.read_message(closing.scope(), &committed.id).await,
        Err(MessageError::Source)
    ));
    assert_eq!(
        storage
            .prepare_message(
                closing.scope(),
                MessageRoute::OwnMember(MemberId("worker".into())),
                [0; 32]
            )
            .await,
        Err(MessageError::Source)
    );
    let before_revocation = existing_prepare(&storage, &lead, route, "No replacement").await;
    storage.revoke_worker_registration("node-b").await.unwrap();
    assert_eq!(
        storage
            .submit_message(
                lead.scope(),
                &before_revocation.command_id,
                "No replacement"
            )
            .await,
        Err(MessageError::DestinationUnavailable)
    );
    assert!(matches!(
        storage.read_message(other.scope(), &first.id).await,
        Err(MessageError::Source)
    ));
    assert!(matches!(
        storage
            .message_inbox(other.scope(), Some(&cursor), None)
            .await,
        Err(MessageError::Source)
    ));
    assert!(
        storage
            .read_message(lead.scope(), &first.id)
            .await
            .unwrap()
            .body
            .is_none()
    );
    notice_scan_restores_each_team_once(&storage).await;
    Box::pin(prepare_entry_message_with_multiple_teams(&storage)).await;
    announcement_contract(&storage).await;
    member_announcement_excludes_all_seats_on_the_same_binding(&storage).await;
    // Keep the rebind transaction futures off the stack of this shared contract.
    Box::pin(coordinator_notice_rebind_preserves_schedule(&storage)).await;
    Box::pin(rebind_writer_order(&storage)).await;
    // The announcement fixture leaves an unreadable Team on another pane.
    // It must not prevent short notices for the valid recipient binding.
    Box::pin(short_message_references(&storage)).await;
    Box::pin(announcement_notices_share_a_binding(&storage)).await;
}

async fn prepare_entry_message_with_multiple_teams(storage: &Storage) {
    const OWNER: &str = "replay-candidate-owner";
    let [lead, peer] = seed_team(storage, "run:replay-candidate-a", OWNER, "node-a", 1).await;
    let alternate = RunId("run:replay-candidate-b".into());
    let last = RunId("run:replay-candidate-c".into());
    for team in [&alternate, &last] {
        let seats = [&lead, &peer].map(|seat| Seat {
            placement: MemberPlacement {
                seat: ActiveMemberSeat {
                    run: team.clone(),
                    ..seat.placement.seat.clone()
                },
                event_id: format!("{}-{}", team.0, seat.placement.seat.role.0),
                ..seat.placement.clone()
            },
            binding: seat.binding.clone(),
            digest: seat.digest,
        });
        seed_team_seats(storage, team, OWNER, None, &seats).await;
    }

    let first = lead.team();
    let body = "A message for the selected Team";
    let mut prepared = Vec::new();
    for (scope, chosen, candidates, histories) in [
        (None, None, 3, 3),
        (None, Some(&first), 3, 4),
        (None, Some(&last), 3, 4),
        (Some(&first), Some(&first), 1, 1),
    ] {
        REPLAY_SAMPLE.replace(Some(ReplaySample::default()));
        let result = storage
            .prepare_entry_message(
                crate::MemberEntryQuery {
                    binding: &lead.binding,
                    team: scope,
                    team_name: None,
                    authorize: None,
                    allow_ended_coordinator: false,
                    infer_task: false,
                },
                lead.scope().credential,
                MessageEntryIntent::Fresh(
                    MessageRoute::OwnMember(peer.placement.seat.member.clone()).into(),
                ),
                Sha256::digest(body.as_bytes()).into(),
                |placements| {
                    assert_eq!(placements.len(), candidates);
                    let selected = chosen.ok_or("ambiguous senders")?;
                    let placement = placements
                        .into_iter()
                        .find(|placement| &placement.seat.run == selected)
                        .expect("the explicitly selected sender is among the verified seats");
                    Ok((placement, ()))
                },
                |placement, (), command, announcement| {
                    assert_eq!(Some(&placement.seat.run), chosen);
                    assert!(!announcement);
                    Ok(command)
                },
            )
            .await
            .unwrap();
        let sample = REPLAY_SAMPLE.take().unwrap();
        assert_eq!(sample.histories, histories);
        assert_eq!(sample.rows, histories * 3);
        if let Some(team) = chosen {
            prepared.push((team, result.unwrap()));
        } else {
            assert_eq!(result, Err("ambiguous senders"));
        }
    }
    for (team, command) in prepared {
        let receipt = storage
            .submit_message(
                MessageScope {
                    team,
                    ..lead.scope()
                },
                &command,
                body,
            )
            .await
            .unwrap();
        assert_eq!(&receipt.receipt.recipient.team, team);
        assert_eq!(receipt.receipt.recipient.member, peer.placement.seat.member);
    }
}

async fn member_announcement_excludes_all_seats_on_the_same_binding(storage: &Storage) {
    const OWNER: &str = "shared-seat-announcement-owner";
    const BODY: &[u8] = b"Announcement for other seats";
    let digest = Sha256::digest(BODY).into();
    worker(storage, "announcement-shared-seat-node", 46).await;
    let node = "announcement-shared-seat-node";
    let [lead, _] = seed_team(storage, "run:announcement-source", OWNER, node, 46).await;
    let [other, _] = seed_team(storage, "run:announcement-peer", OWNER, node, 46).await;
    let [alias, different_pane, different_session] = [
        ("alias", None, None),
        ("different-pane", Some("other-pane"), None),
        ("different-session", None, Some("other-session")),
    ]
    .map(|(suffix, pane, session)| Seat {
        placement: MemberPlacement {
            seat: ActiveMemberSeat {
                run: RunId(format!("run:announcement-{suffix}")),
                member: MemberId("second-lead".into()),
                ..lead.placement.seat.clone()
            },
            event_id: format!("announcement-{suffix}-placement"),
            ..lead.placement.clone()
        },
        binding: SeatBinding {
            pane_id: pane.unwrap_or(&lead.binding.pane_id).into(),
            session_id: session.unwrap_or(&lead.binding.session_id).into(),
            ..lead.binding.clone()
        },
        digest: lead.digest,
    });
    for seat in [&alias, &different_pane, &different_session] {
        seed_team_seats(
            storage,
            &seat.team(),
            OWNER,
            None,
            std::slice::from_ref(seat),
        )
        .await;
    }
    let id = storage
        .prepare_entry_message(
            crate::MemberEntryQuery {
                binding: &lead.binding,
                team: Some(&lead.placement.seat.run),
                team_name: None,
                authorize: None,
                allow_ended_coordinator: false,
                infer_task: false,
            },
            lead.scope().credential,
            MessageEntryIntent::Fresh(MessageDestination::AllCoordinators {
                response_limit: usize::MAX,
            }),
            digest,
            |placements| {
                let [source] = placements.try_into().map_err(|_| MessageError::Source)?;
                Ok((source, ()))
            },
            |_, (), id, announcement| {
                assert!(announcement);
                Ok::<_, MessageError>(id)
            },
        )
        .await
        .unwrap()
        .unwrap();
    let receipt = storage
        .submit_announcement(
            AnnouncementScope::Member(lead.scope()),
            &id,
            BODY,
            || Ok(()),
        )
        .await
        .unwrap();
    let short = azami_formation::ShortReference::from_message_id(&message_id(&id))
        .unwrap()
        .to_string();
    let MessageOutcome::Announcement(short_lookup) =
        storage.lookup_message(lead.scope(), &short).await.unwrap()
    else {
        panic!("recorded announcement must be reachable by its short reference");
    };
    assert_eq!(short_lookup, receipt);
    assert_eq!(short_lookup.command_id, id);
    assert_eq!(
        storage.lookup_message(other.scope(), &short).await,
        Err(MessageError::FullIdRequired)
    );
    let mut teams: Vec<_> = receipt
        .recipients
        .into_iter()
        .map(|recipient| recipient.endpoint.team)
        .collect();
    teams.sort_by(|left, right| left.0.cmp(&right.0));
    assert_eq!(
        teams,
        [
            different_pane.team(),
            different_session.team(),
            other.team()
        ]
    );
    let before = storage
        .message_inbox(other.scope(), None, None)
        .await
        .unwrap();
    let [original] = before.messages.as_slice() else {
        panic!("expected one committed announcement");
    };

    // Simulate a preparation made before matching bindings were excluded.
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let (_, _, sender) = source(&mut tx.0, lead.scope()).await.unwrap();
    let old = announcements::reserve(
        &mut tx,
        announcements::Sender::Member(sender),
        OWNER,
        None,
        digest,
        usize::MAX,
    )
    .await
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(
        storage
            .submit_announcement(AnnouncementScope::Member(lead.scope()), &old, BODY, || Ok(
                ()
            ))
            .await,
        Err(MessageError::DestinationChanged)
    );
    let after = storage
        .message_inbox(other.scope(), None, None)
        .await
        .unwrap();
    let [retained] = after.messages.as_slice() else {
        panic!("expected one announcement after rejecting the old preparation");
    };
    assert_eq!(retained.receipt, original.receipt);
    for excluded in [&lead, &alias] {
        assert!(
            storage
                .message_inbox(excluded.scope(), None, None)
                .await
                .unwrap()
                .messages
                .is_empty()
        );
    }
}

async fn announcement_notices_share_a_binding(storage: &Storage) {
    const OWNER: &str = "notice-binding-owner";
    const BODY: &str = "One announcement for a shared conversation";
    let node = "notice-binding-node";
    worker(storage, node, 49).await;
    let [first, _] = seed_team(storage, "run:notice-binding-a", OWNER, node, 49).await;
    let [second, third, distinct] = ["b", "c", "d"].map(|suffix| Seat {
        placement: MemberPlacement {
            seat: ActiveMemberSeat {
                run: RunId(format!("run:notice-binding-{suffix}")),
                ..first.placement.seat.clone()
            },
            event_id: format!("notice-binding-{suffix}-lead"),
            ..first.placement.clone()
        },
        binding: SeatBinding {
            pane_id: if suffix == "d" {
                "another-pane".into()
            } else {
                first.binding.pane_id.clone()
            },
            ..first.binding.clone()
        },
        digest: first.digest,
    });
    for seat in [&third, &second] {
        seed_team_seats(
            storage,
            &seat.team(),
            OWNER,
            None,
            std::slice::from_ref(seat),
        )
        .await;
    }

    let announce = async || {
        let id = storage
            .prepare_operator_announcement(
                OWNER,
                None,
                Sha256::digest(BODY.as_bytes()).into(),
                usize::MAX,
                Ok::<_, MessageError>,
            )
            .await
            .unwrap()
            .unwrap();
        let receipt = storage
            .submit_announcement(
                AnnouncementScope::Operator(OWNER),
                &id,
                BODY.as_bytes(),
                || Ok(()),
            )
            .await
            .unwrap();
        let lookup = storage
            .lookup_operator_announcement(OWNER, &id)
            .await
            .unwrap();
        let MessageOutcome::Announcement(looked_up) = lookup else {
            panic!("lookup must return the committed announcement");
        };
        assert_eq!(looked_up, receipt);
        receipt
    };

    let receipt = announce().await;
    let expected = [&first, &second, &third];
    assert_eq!(
        receipt
            .recipients
            .iter()
            .map(|r| &r.endpoint.team)
            .collect::<Vec<_>>(),
        expected
            .iter()
            .map(|seat| &seat.placement.seat.run)
            .collect::<Vec<_>>(),
    );
    assert!(matches!(&receipt.recipients[0].notice,
        MessageNotice::Pending { destination, .. } if destination == &first.binding));
    assert_eq!(
        receipt.recipients[1].notice,
        MessageNotice::State("not_registered")
    );
    assert_eq!(
        receipt.recipients[2].notice,
        MessageNotice::State("not_registered")
    );
    for seat in expected {
        let page = storage
            .message_inbox(seat.scope(), None, None)
            .await
            .unwrap();
        assert_eq!(page.messages.len(), 1);
        assert_eq!(page.messages[0].body.as_deref(), Some(BODY));
    }
    let notices = storage
        .message_notice_candidates(node, "generation")
        .await
        .unwrap();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].team, first.team());

    // Fill the first seat's eight pending slots using separate announcements.
    for _ in 1..8 {
        let receipt = announce().await;
        assert!(matches!(
            receipt.recipients[0].notice,
            MessageNotice::Pending { .. }
        ));
    }
    seed_team_seats(
        storage,
        &distinct.team(),
        OWNER,
        None,
        std::slice::from_ref(&distinct),
    )
    .await;
    let receipt = announce().await;
    assert_eq!(receipt.recipients.len(), 4);
    assert_eq!(
        receipt.recipients[0].notice,
        MessageNotice::State("skipped_capacity")
    );
    assert!(matches!(&receipt.recipients[1].notice,
        MessageNotice::Pending { destination, .. } if destination == &second.binding));
    assert_eq!(
        receipt.recipients[2].notice,
        MessageNotice::State("not_registered")
    );
    assert!(matches!(&receipt.recipients[3].notice,
        MessageNotice::Pending { destination, .. } if destination == &distinct.binding));
}

async fn announcement_contract(storage: &Storage) {
    const OWNER: &str = "announcement-owner";
    const BODY: &[u8] = b"Fixture announcement";
    let digest = Sha256::digest(BODY).into();
    let [first, _] = seed_team(storage, "run:announcement-a", OWNER, "node-a", 1).await;
    worker(storage, "announcement-node", 4).await;
    let [peer, _] = seed_team(storage, "run:announcement-b", OWNER, "announcement-node", 4).await;
    let start = async || {
        storage
            .prepare_operator_announcement(OWNER, None, digest, usize::MAX, Ok::<_, MessageError>)
            .await
            .and_then(std::convert::identity)
    };
    let submit = async |id: &str| {
        storage
            .submit_announcement(AnnouncementScope::Operator(OWNER), id, BODY, || Ok(()))
            .await
    };
    let id = start().await.unwrap();
    let committed = submit(&id).await.unwrap();
    let short = azami_formation::ShortReference::from_message_id(&message_id(&id))
        .unwrap()
        .to_string();
    assert_eq!(committed.command_id, id);
    let MessageOutcome::Announcement(short_lookup) = storage
        .lookup_operator_announcement(OWNER, &short)
        .await
        .unwrap()
    else {
        panic!("the original Operator must be able to look up the recorded announcement");
    };
    assert_eq!(short_lookup, committed);
    assert_eq!(
        storage
            .lookup_operator_announcement("other-operator", &short)
            .await,
        Err(MessageError::FullIdRequired)
    );
    assert_eq!(
        committed
            .recipients
            .iter()
            .map(|r| &r.endpoint.team)
            .collect::<Vec<_>>(),
        [&first.team(), &peer.team()]
    );
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let child: String = query!(tx, |conn| sqlx::query_scalar(
        "SELECT command_id FROM azami_messages WHERE source_operator = $1 AND announcement = 2"
    )
    .bind(OWNER)
    .fetch_one(conn))
    .unwrap();
    execute!(tx, |conn| sqlx::query(
        "UPDATE azami_messages SET expires_ms = 1 WHERE command_id = $1"
    )
    .bind(&id)
    .execute(conn))
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    let peer_record = storage
        .read_message(peer.scope(), &message_id(&child))
        .await
        .unwrap();
    assert_eq!(peer_record.receipt.source, MessageAuthor::Operator);
    assert_eq!(peer_record.body.as_deref(), Some("Fixture announcement"));
    assert_eq!(submit(&child).await, Err(MessageError::OutcomeUnavailable));
    assert_eq!(
        storage
            .prepare_operator_announcement(
                OWNER,
                Some(&child),
                digest,
                usize::MAX,
                Ok::<_, MessageError>
            )
            .await,
        Err(MessageError::OutcomeUnavailable)
    );
    assert_eq!(
        storage
            .lookup_operator_announcement(OWNER, &child)
            .await
            .unwrap(),
        MessageOutcome::Unavailable
    );
    assert_eq!(
        storage
            .lookup_operator_announcement("other-operator", &id)
            .await
            .unwrap(),
        MessageOutcome::Unavailable
    );

    let child_short = azami_formation::ShortReference::from_message_id(&message_id(&child))
        .unwrap()
        .to_string();
    assert_eq!(
        storage
            .lookup_operator_announcement(OWNER, &child_short)
            .await,
        Err(MessageError::FullIdRequired)
    );

    let limited = start().await.unwrap();
    let pending_short = azami_formation::ShortReference::from_message_id(&message_id(&limited))
        .unwrap()
        .to_string();
    assert_eq!(
        storage
            .lookup_operator_announcement(OWNER, &pending_short)
            .await,
        Err(MessageError::FullIdRequired)
    );
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let saved: i64 = query!(tx, |conn| sqlx::query_scalar(
        "SELECT bytes FROM azami_message_body_usage WHERE team = '' AND member = ''"
    )
    .fetch_one(conn))
    .unwrap();
    execute!(tx, |conn| sqlx::query(
        "UPDATE azami_message_body_usage SET bytes = $1 WHERE team = '' AND member = ''"
    )
    .bind(1_073_741_824 - BODY.len() as i64)
    .execute(conn))
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(submit(&limited).await, Err(MessageError::Capacity));
    assert_eq!(
        submit(&limited).await,
        Err(MessageError::OutcomeUnavailable)
    );
    let mut tx = storage.begin_ledger_write().await.unwrap();
    assert!(recorded(&mut tx.0, &limited).await.unwrap().is_none());
    assert!(preparation(&mut tx.0, &limited).await.unwrap().is_none());
    execute!(tx, |conn| sqlx::query(
        "UPDATE azami_message_body_usage SET bytes = $1 WHERE team = '' AND member = ''"
    )
    .bind(saved)
    .execute(conn))
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    let expired_during_submit = start().await.unwrap();
    // Observe the write before expiring it, then discard the refusal as if
    // the connection died after the writer committed the closure.
    let reply = storage
        .submit_announcement_with_expiry(
            AnnouncementScope::Operator(OWNER),
            &expired_during_submit,
            BODY,
            || Ok(()),
            async |tx, _| {
                assert!(
                    recorded(&mut tx.0, &expired_during_submit)
                        .await
                        .unwrap()
                        .is_some()
                );
                Ok(true)
            },
        )
        .await;
    assert_eq!(reply, Err(MessageError::AnnouncementExpired));
    drop(reply);
    assert_eq!(
        storage
            .lookup_operator_announcement(OWNER, &expired_during_submit)
            .await
            .unwrap(),
        MessageOutcome::Unavailable
    );
    assert_eq!(
        submit(&expired_during_submit).await,
        Err(MessageError::OutcomeUnavailable)
    );
    let mut tx = storage.begin_ledger_read().await.unwrap().0;
    assert!(
        recorded(&mut tx, &expired_during_submit)
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        preparation(&mut tx, &expired_during_submit)
            .await
            .unwrap()
            .is_none()
    );
    tx.complete(true).await.unwrap();

    let stale = start().await.unwrap();
    storage
        .append_run_end(
            &NewLedgerEvent {
                event_id: "announcement-end".into(),
                occurred_at: 2,
                source_at: None,
                actor: LedgerActor::default(),
                node_id: None,
                command_id: Some("announcement-end".into()),
                causation_id: None,
                event: RunEvent {
                    run: first.team(),
                    transition: RunTransition::End,
                },
            },
            &SeatingActor::Operator {
                operator_id: OWNER.into(),
            },
            None,
        )
        .await
        .unwrap();
    assert_eq!(submit(&stale).await, Err(MessageError::DestinationChanged));
    assert_eq!(submit(&stale).await, Err(MessageError::OutcomeUnavailable));
    let MessageOutcome::Announcement(current) = storage
        .lookup_operator_announcement(OWNER, &id)
        .await
        .unwrap()
    else {
        panic!("original Operator can reconcile after the first recipient Team ended");
    };
    assert_eq!(
        current
            .recipients
            .iter()
            .map(|r| &r.endpoint)
            .collect::<Vec<_>>(),
        committed
            .recipients
            .iter()
            .map(|r| &r.endpoint)
            .collect::<Vec<_>>()
    );

    let expired = start().await.unwrap();
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(tx, |conn| sqlx::query(
        "UPDATE azami_message_preparations SET deadline_ms = 1 WHERE command_id = $1"
    )
    .bind(&expired)
    .execute(conn))
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(
        submit(&expired).await,
        Err(MessageError::AnnouncementExpired)
    );
    assert_eq!(
        submit(&expired).await,
        Err(MessageError::OutcomeUnavailable)
    );

    for index in 0..32 {
        let name = (index % 2 == 0).then(|| TeamName::parse(&format!("cohort-{index}")).unwrap());
        seed_team_with_name(
            storage,
            &format!("run:cohort-{index:02}"),
            OWNER,
            "node-a",
            1,
            name,
        )
        .await;
    }
    assert_eq!(start().await, Err(MessageError::AudienceLimit));
    for index in 32..64 {
        seed_team(
            storage,
            &format!("run:cohort-{index:02}"),
            OWNER,
            "node-a",
            1,
        )
        .await;
    }
    // The 65th candidate must be detected before a candidate's history is read.
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(tx, |conn| sqlx::query(
        "UPDATE azami_ledger_events SET transition = '{}' WHERE event_id = 'run:cohort-00-lead'"
    )
    .execute(conn))
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(start().await, Err(MessageError::AudienceLimit));
}

async fn same_team_members_exchange_messages(storage: &Storage) {
    let [lead, sender, recipient] = seed_team_with_roles(
        storage,
        "run:peer",
        "owner",
        None,
        [
            ("lead", "node-a", 1),
            ("worker", "node-a", 1),
            ("peer", "node-a", 1),
        ],
    )
    .await;
    let notice = send(
        storage,
        &sender,
        MessageRoute::OwnMember(recipient.placement.seat.member.clone()),
        "Peer question",
    )
    .await;
    assert_eq!(notice.recipient.member, recipient.placement.seat.member);
    assert_eq!(
        storage
            .read_message(recipient.scope(), &notice.id)
            .await
            .unwrap()
            .body
            .as_deref(),
        Some("Peer question")
    );
    assert!(matches!(
        storage.read_message(lead.scope(), &notice.id).await,
        Err(MessageError::NotFound)
    ));
    for member in [
        sender.placement.seat.member.clone(),
        MemberId("missing".into()),
    ] {
        assert_eq!(
            storage
                .prepare_message(sender.scope(), MessageRoute::OwnMember(member), [0; 32])
                .await,
            Err(MessageError::DestinationUnavailable)
        );
    }
    let own = send(
        storage,
        &lead,
        MessageRoute::OwnMember(lead.placement.seat.member.clone()),
        "Coordinator note",
    )
    .await;
    assert_eq!(MessageAuthor::Member(own.recipient), own.source);
}

async fn swap(storage: &Storage, first: &Seat, second: &Seat, command: &str) -> [Seat; 2] {
    let operator = SeatingActor::Operator {
        operator_id: "owner".into(),
    };
    let entry = |event_id: String, transition| NewLedgerEvent {
        event_id,
        occurred_at: 2,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: None,
        command_id: Some(command.into()),
        causation_id: None,
        event: RunEvent {
            run: first.team(),
            transition,
        },
    };
    let mut tx = storage.begin_ledger_write().await.unwrap();
    append(
        tx.connection(),
        &entry(
            command.into(),
            RunTransition::SeatingPlanApplied { entries: 2 },
        ),
        Some(&operator),
        None,
        None,
    )
    .await
    .unwrap();
    let mut updated = Vec::new();
    for (from, to) in [(first, second), (second, first)] {
        let mut placement = from.placement.clone();
        let source = placement.seat.role.clone();
        placement.seat.role = to.placement.seat.role.clone();
        placement.event_id = format!("{command}-{}", placement.seat.member.0);
        append(
            tx.connection(),
            &entry(
                placement.event_id.clone(),
                RunTransition::ChangeSeat(SeatingChange::Reseat {
                    source,
                    destination: placement.seat.role.clone(),
                    member: placement.seat.member.clone(),
                    binding: from.binding.clone(),
                }),
            ),
            Some(&operator),
            None,
            None,
        )
        .await
        .unwrap();
        updated.push(Seat {
            placement,
            binding: from.binding.clone(),
            digest: from.digest,
        });
    }
    tx.finish(Ok(())).await.unwrap();
    updated.try_into().ok().unwrap()
}

async fn placement_changes(
    storage: &Storage,
    lead: &Seat,
    other: &Seat,
    bystander: &Seat,
    previous: &MessageReceipt,
    route: MessageRoute,
) {
    let pinned = existing_prepare(storage, lead, route.clone(), "Pinned to the old epoch").await;
    let notice = existing_prepare(storage, lead, route, "Optional notice before the move").await;
    let committed = storage
        .submit_message(
            lead.scope(),
            &notice.command_id,
            "Optional notice before the move",
        )
        .await
        .unwrap();
    assert!(matches!(
        committed.notice,
        MessageNotice::Pending {
            retrying: false,
            ..
        }
    ));
    let [moved, successor] = swap(storage, other, bystander, "fixture-move").await;
    let verify_old = |current: &MessagePlacement| {
        (current.epoch == other.placement.event_id && current.role == other.placement.seat.role)
            .then_some(())
            .ok_or(LedgerError::SeatBindingChanged)
    };
    let old = MessageScope {
        confirm_live: &verify_old,
        ..other.scope()
    };

    assert!(matches!(
        storage.read_message(old, &previous.id).await,
        Err(MessageError::Source)
    ));
    assert!(matches!(
        storage.read_message(successor.scope(), &previous.id).await,
        Err(MessageError::NotFound)
    ));
    assert_eq!(
        storage
            .read_message(moved.scope(), &previous.id)
            .await
            .unwrap()
            .receipt,
        *previous
    );

    let [returned, _] = swap(storage, &moved, &successor, "fixture-return").await;
    storage.sweep_messages().await.unwrap();
    let mut suppressed = committed;
    suppressed.notice = MessageNotice::State("suppressed");
    assert_eq!(
        storage
            .lookup_message(lead.scope(), &notice.command_id)
            .await
            .unwrap(),
        MessageOutcome::Recorded(suppressed.clone()),
    );
    let delivery = format!("delivery:{}", suppressed.receipt.id);
    let offers = storage
        .message_notice_candidates(&returned.binding.node_id, "after-seat-return")
        .await
        .unwrap();
    assert!(offers.iter().all(|offer| offer.delivery.0 != delivery));
    assert_eq!(
        storage
            .read_message(returned.scope(), &suppressed.receipt.id)
            .await
            .unwrap()
            .body
            .as_deref(),
        Some("Optional notice before the move")
    );
    assert_eq!(
        storage
            .submit_message(lead.scope(), &pinned.command_id, "Pinned to the old epoch")
            .await,
        Err(MessageError::DestinationChanged)
    );
    assert_eq!(
        storage
            .read_message(returned.scope(), &previous.id)
            .await
            .unwrap()
            .receipt,
        *previous
    );
    assert!(matches!(
        storage.read_message(old, &previous.id).await,
        Err(MessageError::Source)
    ));
    storage
        .seal_message(lead.scope(), &pinned.command_id)
        .await
        .unwrap();
}

async fn quotas(storage: &Storage, lead: &Seat, other: &Seat, route: MessageRoute) {
    // Fixture rows exercise the open caps without changing production limits.
    for (cap, team, member) in [
        (
            64_i64,
            lead.placement.seat.run.0.as_str(),
            lead.placement.seat.member.0.as_str(),
        ),
        (4096, "fixture-team", "fixture-member"),
    ] {
        let mut tx = storage.begin_ledger_write().await.unwrap();
        execute!(&mut tx, |conn| {
            sqlx::query("DELETE FROM azami_message_preparations").execute(conn)
        })
        .unwrap();
        execute!(&mut tx, |conn| {
            sqlx::query(
                "WITH RECURSIVE numbers(n) AS (
                     SELECT CAST(1 AS BIGINT) UNION ALL SELECT n + 1 FROM numbers WHERE n < $1
                 ) INSERT INTO azami_message_preparations (command_id, source_team, source_member, deadline_ms, intent)
                   SELECT 'fixture-' || CAST(n AS TEXT), $2, $3, 0, '{}' FROM numbers"
            ).bind(cap - 1).bind(team).bind(member).execute(conn)
        }).unwrap();
        tx.finish(Ok(())).await.unwrap();
        let last = existing_prepare(storage, lead, route.clone(), "Last slot").await;
        assert_eq!(
            storage
                .prepare_message(lead.scope(), route.clone(), [0; 32])
                .await,
            Err(MessageError::Capacity)
        );
        storage
            .seal_message(lead.scope(), &last.command_id)
            .await
            .unwrap();
        existing_prepare(storage, lead, route.clone(), "Freed slot").await;
    }
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("DELETE FROM azami_message_preparations").execute(conn)
    })
    .unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_message_body_usage SET bytes = 1073741823 WHERE team = '' AND member = ''")
            .execute(conn)
    }).unwrap();
    tx.finish(Ok(())).await.unwrap();

    let a = existing_prepare(storage, lead, route.clone(), "a").await;
    let b = existing_prepare(storage, lead, route.clone(), "b").await;
    let (a, b) = tokio::join!(
        storage.submit_message(lead.scope(), &a.command_id, "a"),
        storage.submit_message(lead.scope(), &b.command_id, "b"),
    );
    assert!(matches!(
        (a, b),
        (Ok(_), Err(MessageError::Capacity)) | (Err(MessageError::Capacity), Ok(_))
    ));
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_message_body_usage SET bytes = 0 WHERE team = '' AND member = ''")
            .execute(conn)
    })
    .unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query(
            "UPDATE azami_message_body_usage SET bytes = 67108864 WHERE team = $1 AND member = $2",
        )
        .bind(&other.placement.seat.run.0)
        .bind(&other.placement.seat.member.0)
        .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    let cap = existing_prepare(storage, lead, route.clone(), "Recipient full").await;
    let sealing = tokio::sync::Notify::new();
    let checks = AtomicUsize::new(0);
    let confirm = |_: &MessagePlacement| {
        if checks.fetch_add(1, Ordering::SeqCst) == 1 {
            sealing.notify_one();
        }
        Ok(())
    };
    let reject = storage.submit_message(
        MessageScope {
            confirm_live: &confirm,
            ..lead.scope()
        },
        &cap.command_id,
        "Recipient full",
    );
    let delayed = async {
        sealing.notified().await;
        let mut tx = storage.begin_ledger_write().await.unwrap();
        let server_bytes = query!(&mut tx, |conn| {
            sqlx::query_scalar::<_, i64>(
                "SELECT bytes FROM azami_message_body_usage WHERE team = '' AND member = ''",
            )
            .fetch_one(conn)
        })
        .unwrap();
        assert_eq!(
            server_bytes, 0,
            "recipient rejection must roll back the Server charge"
        );
        execute!(&mut tx, |conn| {
            sqlx::query(
                "UPDATE azami_message_body_usage SET bytes = 0 WHERE team = $1 AND member = $2",
            )
            .bind(&other.placement.seat.run.0)
            .bind(&other.placement.seat.member.0)
            .execute(conn)
        })
        .unwrap();
        execute!(&mut tx, |conn| {
            sqlx::query("UPDATE azami_messages SET accepted_ms = 1").execute(conn)
        })
        .unwrap();
        tx.finish(Ok(())).await.unwrap();
        storage
            .submit_message(lead.scope(), &cap.command_id, "Recipient full")
            .await
    };
    let (rejected, delayed) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(reject, delayed)
    })
    .await
    .expect("the rejected write must release its writer fence");
    assert_eq!(rejected, Err(MessageError::Capacity));
    assert_eq!(delayed, Err(MessageError::OutcomeUnavailable));
    assert_eq!(
        storage
            .lookup_message(lead.scope(), &cap.command_id)
            .await
            .unwrap(),
        MessageOutcome::Unavailable,
    );
    for _ in 0..20 {
        send(storage, lead, route.clone(), "Recent").await;
    }
    let throttled_route = route.clone();
    let throttled = existing_prepare(storage, lead, route, "Wait for capacity").await;
    assert!(matches!(
        storage
            .submit_message(lead.scope(), &throttled.command_id, "Wait for capacity")
            .await,
        Err(MessageError::Rate {
            retry_after_ms: 1..=60_000
        })
    ));
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_messages SET accepted_ms = 1").execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(
        storage
            .submit_message(lead.scope(), &throttled.command_id, "Wait for capacity")
            .await,
        Err(MessageError::OutcomeUnavailable),
    );
    send(storage, lead, throttled_route, "Wait for capacity").await;
}

async fn notice_scan_restores_each_team_once(storage: &Storage) {
    use crate::ledger::member_discovery_tests::counted;

    let node = "notice-scan-node";
    worker(storage, node, 3).await;
    let [a, _] = seed_team(storage, "run:notice-a", "owner", node, 3).await;
    let [b, _] = seed_team(storage, "run:notice-b", "owner", node, 3).await;
    let mut messages = Vec::new();
    for (source, recipient) in [(&b, &a), (&a, &b), (&b, &a)] {
        messages.push(
            send(
                storage,
                source,
                MessageRoute::TeamCoordinator(recipient.team()),
                "Notice",
            )
            .await
            .id,
        );
    }
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let deadline = database_time_ms(&mut tx).await.unwrap() + 300_000;
    for (offset, id) in messages.iter().enumerate() {
        execute!(&mut tx, |conn| {
            sqlx::query("UPDATE azami_message_notices SET deadline_ms = $1 WHERE delivery_id = $2")
                .bind(deadline + offset as i64)
                .bind(format!("delivery:{id}"))
                .execute(conn)
        })
        .unwrap();
    }
    tx.finish(Ok(())).await.unwrap();

    let (offers, restores) = counted(storage.message_notice_candidates(node, "generation")).await;
    let offers = offers.unwrap();
    assert_eq!(restores, 2);
    assert_eq!(
        offers
            .iter()
            .map(|offer| &offer.message_id)
            .collect::<Vec<_>>(),
        messages.iter().collect::<Vec<_>>()
    );
    assert!(offers.iter().all(|offer| offer.attempt == 1));
}

async fn notice_reservations(
    storage: &Storage,
    lead: &Seat,
    recipient: &Seat,
    prepared: &MessagePreparation,
) {
    let message = message_id(&prepared.command_id);
    let delivery = format!("delivery:{message}");
    let delivery_id = &delivery;
    let find_offer = |generation| async move {
        storage
            .message_notice_candidates(&recipient.binding.node_id, generation)
            .await
            .unwrap()
            .into_iter()
            .find(|candidate| &candidate.delivery.0 == delivery_id)
    };
    let first = find_offer("round-one").await.unwrap();
    assert_eq!(first.message_id, message);
    assert_eq!(first.destination, recipient.binding);
    let reserve =
        || storage.reserve_message_notice(&first, "round-one", (ORIGIN, &[66; 32]), || Ok(()));
    let (left, right) = tokio::join!(reserve(), reserve());
    assert_ne!(
        left.unwrap(),
        right.unwrap(),
        "only one first reservation can commit"
    );
    assert!(find_offer("round-one").await.is_none());
    let recovered = find_offer("round-two")
        .await
        .expect("unadmitted notice is rediscovered");
    assert_eq!(first.delivery, recovered.delivery);
    assert!(
        storage
            .reserve_message_notice(&recovered, "round-two", (ORIGIN, &[66; 32]), || Ok(()))
            .await
            .unwrap()
    );

    storage
        .retry_message_notice(
            &recovered.delivery,
            (&recipient.binding.node_id, "round-two"),
            recovered.attempt,
            true,
            (ORIGIN, &[66; 32]),
            || Ok(()),
        )
        .await
        .unwrap()
        .expect("unadmitted notice records the store failure");
    let MessageOutcome::Recorded(waiting) = storage
        .lookup_message(lead.scope(), &prepared.command_id)
        .await
        .unwrap()
    else {
        panic!("retry must preserve the Message receipt");
    };
    assert!(matches!(
        waiting.notice,
        MessageNotice::Pending {
            retrying: true,
            codex_thread_missing: true,
            ..
        }
    ));

    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |conn| {
        sqlx::query("UPDATE azami_message_notices SET deadline_ms = 1 WHERE delivery_id = $1")
            .bind(&delivery)
            .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    storage.sweep_messages().await.unwrap();
    assert!(find_offer("round-three").await.is_none());
    let MessageOutcome::Recorded(current) = storage
        .lookup_message(lead.scope(), &prepared.command_id)
        .await
        .unwrap()
    else {
        panic!("expiry must preserve the Message receipt");
    };
    assert_eq!(current.receipt.id, message);
    assert_eq!(
        current.notice,
        MessageNotice::State("expired_codex_thread_missing")
    );
}

async fn sweep_full_batch(storage: &Storage, lead: &Seat, route: MessageRoute) {
    let live = send(storage, lead, route.clone(), "keep this").await;
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let (_, _, source) = source(&mut tx.0, lead.scope()).await.unwrap();
    let body = "é".as_bytes();
    for index in 0..CLEANUP_BATCH + 2 {
        let command = format!("sweep-full-{index}");
        let intent = Intent {
            recipient: MessagePlacement {
                endpoint: MessageEndpoint {
                    team: RunId("run:sweep-fixture".into()),
                    member: MemberId(format!("recipient-{index}")),
                },
                ..source.clone()
            },
            source: source.clone(),
            route: route.clone(),
            name: None,
            digest: intent_digest(&command, Sha256::digest(body).into()),
        };
        let event = NewLedgerEvent {
            event_id: message_id(&command),
            occurred_at: 1,
            source_at: None,
            actor: LedgerActor::default(),
            node_id: None,
            command_id: Some(command.clone()),
            causation_id: None,
            event: RunEvent {
                run: lead.team(),
                transition: RunTransition::RecordMessage {
                    by: source.endpoint.member.clone(),
                },
            },
        };
        let sequence = append(tx.connection(), &event, None, None, None)
            .await
            .unwrap();
        record_command_range(tx.connection(), &command, &event.event.run, &[sequence])
            .await
            .unwrap();
        charge_body(&mut tx, &intent.recipient.endpoint, body.len() as i64)
            .await
            .unwrap();
        insert_message(
            &mut tx,
            sequence,
            MessageRecord {
                command: &command,
                now: 1,
                sender: SenderColumns::member(&intent.source.endpoint),
                recipient: &intent.recipient.endpoint,
                encoded: &encode(&intent).unwrap(),
                body,
                announcement: 0,
            },
        )
        .await
        .unwrap();
    }
    // Force a refund failure after expiry selection. The whole batch must
    // remain available when the transaction rolls back.
    execute!(&mut tx, |conn| {
        sqlx::query(
            "UPDATE azami_message_body_usage SET bytes = 0
                     WHERE team = 'run:sweep-fixture' AND member = 'recipient-0'",
        )
        .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(storage.sweep_messages().await, Err(MessageError::Storage));

    let mut tx = storage.begin_ledger_write().await.unwrap();
    let rows = query!(&mut tx, |conn| {
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM azami_message_bodies b
            JOIN azami_messages m ON b.sequence = m.sequence WHERE m.recipient_team = 'run:sweep-fixture'")
            .fetch_one(conn)
    }).unwrap();
    assert_eq!(rows, CLEANUP_BATCH + 2);
    assert_eq!(pending_sweep(&mut tx).await, CLEANUP_BATCH + 2);
    execute!(&mut tx, |conn| {
        sqlx::query(
            "UPDATE azami_message_body_usage SET bytes = $1
                     WHERE team = 'run:sweep-fixture' AND member = 'recipient-0'",
        )
        .bind(body.len() as i64)
        .execute(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    assert_eq!(
        storage.sweep_messages().await.unwrap(),
        (0, CLEANUP_BATCH as u64)
    );
    let mut tx = storage.begin_ledger_write().await.unwrap();
    assert_eq!(pending_sweep(&mut tx).await, 2);
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(storage.sweep_messages().await.unwrap(), (0, 2));
    assert_eq!(storage.sweep_messages().await.unwrap(), (0, 0));
    let mut tx = storage.begin_ledger_write().await.unwrap();
    assert_eq!(pending_sweep(&mut tx).await, 0);
    let outstanding = query!(&mut tx, |conn| {
        sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM azami_message_body_usage
            WHERE team = 'run:sweep-fixture' AND bytes <> 0",
        )
        .fetch_one(conn)
    })
    .unwrap();
    let total = query!(&mut tx, |conn| {
        sqlx::query_scalar::<_, i64>(
            "SELECT bytes FROM azami_message_body_usage WHERE team = '' AND member = ''",
        )
        .fetch_one(conn)
    })
    .unwrap();
    let bytes = query!(&mut tx, |conn| {
        sqlx::query_scalar::<_, i64>(
            "SELECT CAST(COALESCE(SUM(length(body)), 0) AS BIGINT) FROM azami_message_bodies",
        )
        .fetch_one(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(outstanding, 0);
    assert_eq!(total, bytes);

    assert_eq!(
        storage
            .read_message(lead.scope(), &live.id)
            .await
            .unwrap()
            .body
            .as_deref(),
        Some("keep this")
    );
}

async fn pending_sweep(tx: &mut LedgerWriteTx) -> i64 {
    let sql = format!("SELECT COUNT(*) FROM ({MESSAGE_SWEEP_BATCH}) AS batch");
    query!(tx, |conn| {
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(BODY_MS + 1)
            .bind(i64::MAX)
            .fetch_one(conn)
    })
    .unwrap()
}

#[tokio::test]
async fn sqlite_message_name_upgrade() {
    sqlite_message_upgrade_from(8).await;
}

#[tokio::test]
async fn sqlite_message_legacy_upgrade() {
    sqlite_message_upgrade_from(7).await;
}

async fn sqlite_message_upgrade_from(prefix: i64) {
    let directory = tempfile::tempdir().unwrap();
    let storage = Storage::connect(&format!(
        "sqlite://{}?mode=rwc",
        directory.path().join("ledger.sqlite").display(),
    ))
    .await
    .unwrap();
    message_name_upgrade(storage, prefix, 8).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_message_name_upgrade() {
    postgres_message_upgrade_from(
        4,
        "CREATE SCHEMA azami_message_after_names",
        "azami_message_after_names",
        "DROP SCHEMA azami_message_after_names CASCADE",
    )
    .await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_message_legacy_upgrade() {
    postgres_message_upgrade_from(
        3,
        "CREATE SCHEMA azami_message_before_names",
        "azami_message_before_names",
        "DROP SCHEMA azami_message_before_names CASCADE",
    )
    .await;
}

async fn postgres_message_upgrade_from(
    prefix: i64,
    create: &'static str,
    schema: &str,
    drop: &'static str,
) {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    let control = Storage::connect(&url).await.unwrap();
    let Pool::Postgres(control) = &control.pool else {
        unreachable!()
    };
    sqlx::query(create).execute(control).await.unwrap();
    let options = url
        .parse::<sqlx::postgres::PgConnectOptions>()
        .unwrap()
        .options([("search_path", schema)]);
    #[expect(
        clippy::disallowed_methods,
        reason = "Disposable migration test schema."
    )]
    let pool = sqlx::PgPool::connect_with(options).await.unwrap();
    message_name_upgrade(Storage::from_pool(Pool::Postgres(pool)), prefix, 4).await;
    sqlx::query(drop).execute(control).await.unwrap();
}

async fn message_name_upgrade(storage: Storage, through: i64, naming: i64) {
    use sqlx::migrate::Migrator;

    let shipped = match &storage.pool {
        Pool::Sqlite(_) => &crate::sqlite::MIGRATIONS,
        Pool::Postgres(_) => &crate::postgres::MIGRATIONS,
    };
    let prefix = Migrator {
        migrations: shipped
            .iter()
            .take_while(|migration| migration.version <= through)
            .cloned()
            .collect::<Vec<_>>()
            .into(),
        ..Migrator::DEFAULT
    };
    match &storage.pool {
        Pool::Sqlite(pool) => crate::sqlite::migrate_with(pool, &prefix, None)
            .await
            .unwrap(),
        Pool::Postgres(pool) => crate::postgres::migrate_with(pool, &prefix, None)
            .await
            .unwrap(),
    }

    // Seed the historical row with the columns available at this prefix.
    // Production pairing writes now reserve a digest in the newer registry.
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let result = query!(&mut tx, |conn| {
        sqlx::query_scalar::<_, String>(
            "INSERT INTO azami_worker_registrations (node_id, origin, worker_digest, pairing_expires_at_ms)
             VALUES ('node-upgrade', $1, $2, 0) RETURNING node_id"
        )
        .bind(ORIGIN)
        .bind(&[65_u8; 32][..])
        .fetch_one(conn)
    });
    assert_eq!(result.unwrap(), "node-upgrade");
    tx.finish(Ok(())).await.unwrap();
    let [lead, _] = seed_team(&storage, "run:legacy-team", "owner", "node-upgrade", 1).await;
    let before = storage.read_run_events(&lead.team()).await.unwrap();

    match &storage.pool {
        Pool::Sqlite(pool) => crate::sqlite::migrate_with(pool, shipped, None)
            .await
            .unwrap(),
        Pool::Postgres(pool) => crate::postgres::migrate_with(pool, shipped, None)
            .await
            .unwrap(),
    }
    let mut tx = storage.begin_ledger_read().await.unwrap();
    let applied = query!(&mut tx, |conn| {
        sqlx::query_as::<_, (i64, Vec<u8>)>(
            "SELECT version, checksum FROM _sqlx_migrations WHERE success ORDER BY version",
        )
        .fetch_all(conn)
    })
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert_eq!(applied.len(), shipped.iter().count());
    let name_index = usize::try_from(naming - 1).unwrap();
    assert_eq!(applied[name_index].0, naming);
    assert_eq!(applied[name_index + 1].0, naming + 1);
    assert_eq!(applied[name_index + 2].0, naming + 2);
    for ((version, checksum), migration) in applied.iter().zip(shipped.iter()) {
        assert_eq!(*version, migration.version);
        assert_eq!(checksum.as_slice(), migration.checksum.as_ref());
    }
    assert_eq!(storage.read_run_events(&lead.team()).await.unwrap(), before);
    let current = replay_team(before).unwrap().unwrap().0;
    assert_eq!(current.name(), Some(&v1::fixture_team_name(&lead.team().0)));
    assert!(!current.is_ended());

    let _reader = storage.register_ledger_reader().await.unwrap();
    let name = TeamName::parse("named-team").unwrap();
    let [target, _] = seed_team_with_name(
        &storage,
        "run:named-team",
        "owner",
        "node-upgrade",
        1,
        Some(name.clone()),
    )
    .await;
    let address = || MessageDestination::TeamName(name.clone());
    const BODY: &str = "Message from the retained Team";
    let prepare = || {
        storage.prepare_message(
            lead.scope(),
            address(),
            Sha256::digest(BODY.as_bytes()).into(),
        )
    };
    let old = prepare().await.unwrap();
    let actor = SeatingActor::Operator {
        operator_id: "owner".into(),
    };
    let temporary = TeamName::parse("temporary-name").unwrap();
    for (command_id, next) in [("use-temporary-name", &temporary), ("reuse-name", &name)] {
        storage
            .rename_team(
                crate::TeamRename {
                    run: &target.team(),
                    command_id,
                    occurred_at: 2,
                    name: next,
                    actor: &actor,
                    member: None,
                },
                || Ok(()),
            )
            .await
            .unwrap();
    }
    assert_eq!(
        storage
            .submit_message(lead.scope(), &old.command_id, BODY)
            .await,
        Err(MessageError::DestinationChanged)
    );
    let prepared = prepare().await.unwrap();
    assert_eq!(prepared.recipient.team, target.team());
    let receipt = storage
        .submit_message(lead.scope(), &prepared.command_id, BODY)
        .await
        .unwrap()
        .receipt;
    let incoming = storage
        .read_message(target.scope(), &receipt.id)
        .await
        .unwrap();
    assert_eq!(incoming.body.as_deref(), Some(BODY));

    let reply = send(
        &storage,
        &target,
        MessageRoute::TeamCoordinator(match incoming.receipt.source {
            MessageAuthor::Member(source) => source.team,
            MessageAuthor::Operator => panic!("expected the sending Member"),
        }),
        "Reply to the retained Team by ID",
    )
    .await;
    let received = storage.read_message(lead.scope(), &reply.id).await.unwrap();
    assert_eq!(
        received.body.as_deref(),
        Some("Reply to the retained Team by ID")
    );
}

async fn coordinator_notice_rebind_preserves_schedule(storage: &Storage) {
    use crate::{MemberRebind, RebindAuthority, ledger::append_worker_event_in_write};
    use azami_formation::{
        DeliveryHookEvidence, DeliveryId, DeliveryInputBinding, DeliveryReceiptRecord,
        DeliveryReceiptSource, DeliveryReceiptStage,
    };

    let node = "node-coordinator-rebind";
    worker(storage, node, 91).await;
    let [lead, member] = seed_team(storage, "run:rebound-notices", "owner", node, 91).await;
    let pending = send(storage, &member, MessageRoute::OwnCoordinator, "Pending").await;
    let expired = send(storage, &member, MessageRoute::OwnCoordinator, "Expired").await;
    let bodyless = send(storage, &member, MessageRoute::OwnCoordinator, "Bodyless").await;
    // Use a multibyte body at the Message size limit.
    let admitted_body = "é".repeat(azami_formation::message::MESSAGE_BODY_LIMIT / 2);
    let admitted = send(
        storage,
        &member,
        MessageRoute::OwnCoordinator,
        &admitted_body,
    )
    .await;
    let delivery = |message: &MessageReceipt| DeliveryId(format!("delivery:{}", message.id));
    let pending_id = delivery(&pending);
    let admitted_id = delivery(&admitted);
    let offers = storage
        .message_notice_candidates(node, "old-generation")
        .await
        .unwrap();
    let offer = offers
        .iter()
        .find(|offer| offer.delivery == pending_id)
        .unwrap();
    assert!(
        storage
            .reserve_message_notice(offer, "old-generation", (ORIGIN, &member.digest), || Ok(()))
            .await
            .unwrap()
    );
    let team = lead.team();
    let evidence = DeliveryHookEvidence {
        session_id: lead.binding.session_id.clone(),
        token_digest: [19; 32],
    };
    let fixture_event = |id: &str, delivery: &DeliveryId, transition| NewLedgerEvent {
        event_id: id.into(),
        occurred_at: 5,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: Some(lead.binding.node_id.clone()),
        command_id: Some(id.into()),
        causation_id: Some(delivery.0.clone()),
        event: RunEvent {
            run: team.clone(),
            transition,
        },
    };
    // Seed an elapsed retry so the handoff preserves its schedule without
    // waiting for a real database clock.
    let mut tx = storage.begin_ledger_write().await.unwrap();
    append_worker_event_in_write(
        &mut tx,
        &fixture_event(
            "elapsed-notice-retry",
            &pending_id,
            RunTransition::RetryMessageNotice {
                delivery: pending_id.clone(),
                generation: "old-generation".into(),
                attempt: 1,
                retry_at_ms: 1,
                codex_thread_missing: false,
            },
        ),
    )
    .await
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    let admitted_offer = offers
        .iter()
        .find(|offer| offer.delivery == admitted_id)
        .unwrap();
    assert!(
        storage
            .reserve_message_notice(
                admitted_offer,
                "old-generation",
                (ORIGIN, &member.digest),
                || Ok(())
            )
            .await
            .unwrap()
    );
    assert_eq!(
        storage
            .admitted_message_notice_body(&admitted_id, node)
            .await
            .unwrap(),
        None
    );
    let bind = fixture_event(
        &format!("worker-bind:{}:old-generation:1", admitted_id.0),
        &admitted_id,
        RunTransition::BindDeliverySession {
            delivery: admitted_id.clone(),
            evidence: azami_formation::DeliveryBindEvidence::native(
                evidence.clone(),
                Some("fixture-native-session".into()),
            ),
        },
    );
    storage
        .append_worker_delivery_evidence_for_offer(&bind, Some("old-generation"), || Ok(()))
        .await
        .unwrap();
    let mut tx = storage.begin_ledger_write().await.unwrap();
    let deadline: i64 = query!(&mut tx, |connection| sqlx::query_scalar::<_, i64>(
        "SELECT deadline_ms FROM azami_message_notices WHERE delivery_id = $1"
    )
    .bind(&admitted_id.0)
    .fetch_one(connection))
    .unwrap();
    tx.finish(Ok(())).await.unwrap();

    let admission = storage
        .append_delivery_input_with_credential(
            &admitted_id,
            &lead.binding.node_id,
            DeliveryInputBinding {
                generation: "old-generation",
                expected_session_id: &lead.binding.session_id,
                bind_event_id: &bind.event_id,
            },
            (600_000, 0),
            Some((ORIGIN, &member.digest)),
            |_| Ok(()),
        )
        .await
        .unwrap()
        .unwrap();
    let admitted_at = storage
        .read_run_events(&team)
        .await
        .unwrap()
        .into_iter()
        .find(|event| event.entry.event_id == admission.event_id)
        .unwrap()
        .entry
        .occurred_at;
    assert_eq!(
        admission.validity_ms,
        u64::try_from(deadline - admitted_at).unwrap()
    );

    assert_eq!(
        storage
            .admitted_message_notice_body(&admitted_id, node)
            .await
            .unwrap()
            .map(|(body, _)| body)
            .as_deref(),
        Some(admitted_body.as_str())
    );
    assert_eq!(
        storage
            .admitted_message_notice_body(&admitted_id, "different-node")
            .await
            .unwrap(),
        None
    );
    for (set_expiry, reset_expiry) in [
        (
            "UPDATE azami_message_notices SET deadline_ms = $1 WHERE delivery_id = $2",
            "SELECT deadline_ms FROM azami_message_notices WHERE delivery_id = $1",
        ),
        (
            "UPDATE azami_messages SET expires_ms = $1 WHERE command_id = (SELECT command_id FROM azami_message_notices WHERE delivery_id = $2)",
            "SELECT expires_ms FROM azami_messages WHERE command_id = (SELECT command_id FROM azami_message_notices WHERE delivery_id = $1)",
        ),
    ] {
        let mut tx = storage.begin_ledger_write().await.unwrap();
        let original: i64 = query!(&mut tx, |connection| sqlx::query_scalar::<_, i64>(
            sqlx::AssertSqlSafe(reset_expiry)
        )
        .bind(&admitted_id.0)
        .fetch_one(connection))
        .unwrap();
        let now = crate::ledger::database_time_ms(&mut tx).await.unwrap();
        execute!(&mut tx, |connection| sqlx::query(sqlx::AssertSqlSafe(
            set_expiry
        ))
        .bind(now + 10_000)
        .bind(&admitted_id.0)
        .execute(connection))
        .unwrap();
        tx.finish(Ok(())).await.unwrap();
        let (_, remaining) = storage
            .admitted_message_notice_body(&admitted_id, node)
            .await
            .unwrap()
            .unwrap();
        assert!(
            (1..=10_000).contains(&remaining),
            "unexpected private body lease {remaining}"
        );
        let mut tx = storage.begin_ledger_write().await.unwrap();
        execute!(&mut tx, |connection| sqlx::query(sqlx::AssertSqlSafe(
            set_expiry
        ))
        .bind(1_i64)
        .bind(&admitted_id.0)
        .execute(connection))
        .unwrap();
        tx.finish(Ok(())).await.unwrap();
        assert!(
            storage
                .admitted_message_notice_body(&admitted_id, node)
                .await
                .unwrap()
                .is_none()
        );
        let mut tx = storage.begin_ledger_write().await.unwrap();
        execute!(&mut tx, |connection| sqlx::query(sqlx::AssertSqlSafe(
            set_expiry
        ))
        .bind(original)
        .bind(&admitted_id.0)
        .execute(connection))
        .unwrap();
        tx.finish(Ok(())).await.unwrap();
    }
    let mut tx = storage.begin_ledger_write().await.unwrap();
    for (sql, arg) in [
        (
            "UPDATE azami_message_notices SET deadline_ms = 1 WHERE delivery_id = $1",
            delivery(&expired).0,
        ),
        (
            "DELETE FROM azami_message_bodies WHERE sequence IN (SELECT m.sequence FROM azami_messages m JOIN azami_message_notices n USING (command_id) WHERE n.delivery_id = $1)",
            delivery(&bodyless).0,
        ),
    ] {
        execute!(&mut tx, |connection| sqlx::query(sql)
            .bind(&arg)
            .execute(connection))
        .unwrap();
    }
    tx.finish(Ok(())).await.unwrap();

    let recipient = &lead.placement.seat.member;
    let destination = SeatBinding {
        session_id: "replacement".into(),
        ..lead.binding.clone()
    };
    assert!(matches!(
        storage
            .read_rebind_placement(&team, &RebindAuthority::Owner("another-owner"), recipient)
            .await,
        Err(LedgerError::RunActorRequired)
    ));
    let (before, _) = storage
        .read_rebind_placement(&team, &RebindAuthority::Owner("owner"), recipient)
        .await
        .unwrap();
    let retry = before.message_notice_attempt(&pending_id).unwrap();
    assert_eq!(retry.0, 2);
    let command = |command_id| MemberRebind {
        run: &team,
        member: recipient,
        previous_placement: &lead.placement.event_id,
        destination: &destination,
        binding_revision: "replacement-revision",
        command_id,
        occurred_at: 10,
    };
    assert!(matches!(
        storage
            .rebind_member(
                command("rejected-rebind"),
                RebindAuthority::Owner("owner"),
                async |_| Ok(((), Err(LedgerError::TargetSessionIneligible)))
            )
            .await,
        Err(LedgerError::TargetSessionIneligible)
    ));
    let authority = RebindAuthority::Owner("owner");
    let targets = [crate::RebindReferenceTarget {
        previous: lead.placement.event_id.clone(),
        node: destination.node_id.clone(),
        pane: destination.pane_id.clone(),
        session: destination.session_id.clone(),
        revision: "replacement-revision".into(),
        server_epoch: "fixture-epoch".into(),
    }];
    let expired = storage
        .save_rebind_references(&team, recipient, &authority, &targets)
        .await
        .unwrap()[0];
    assert_eq!(
        storage
            .read_rebind_reference(&team, recipient, &authority, expired)
            .await
            .unwrap()
            .binding(),
        destination
    );
    assert!(matches!(
        storage
            .read_rebind_reference(
                &team,
                recipient,
                &RebindAuthority::Owner("another-owner"),
                expired
            )
            .await,
        Err(LedgerError::TargetSessionIneligible)
    ));
    let mut tx = storage.begin_ledger_write().await.unwrap();
    execute!(&mut tx, |connection| sqlx::query(
        "UPDATE azami_rebind_references SET expires_ms = 0 WHERE reference = $1"
    )
    .bind(expired.to_string())
    .execute(connection))
    .unwrap();
    tx.finish(Ok(())).await.unwrap();
    assert!(matches!(
        storage
            .read_rebind_reference(&team, recipient, &authority, expired)
            .await,
        Err(LedgerError::TargetSessionIneligible)
    ));
    assert!(matches!(
        storage
            .rebind_member_with_reference(
                command("expired-reference"),
                RebindAuthority::Owner("owner"),
                Some(expired),
                crate::RebindDelivery::Native,
                async |_| -> Result<((), Result<(), LedgerError>), LedgerError> {
                    panic!("expired reference reached final verification")
                }
            )
            .await,
        Err(LedgerError::TargetSessionIneligible)
    ));
    let before = storage.read_run_events(&team).await.unwrap();
    assert!(!before.iter().any(|row| matches!(
        row.entry.event.transition,
        RunTransition::MemberRebound { .. }
    )));
    let reference = storage
        .save_rebind_references(&team, recipient, &authority, &targets)
        .await
        .unwrap()[0];
    assert_ne!(reference, expired);
    let outcome = storage
        .rebind_member_with_reference(
            command("confirmed-rebind"),
            authority,
            Some(reference),
            crate::RebindDelivery::Native,
            async |_| Ok(((), Ok(()))),
        )
        .await
        .unwrap();
    let rows = storage.read_run_events(&team).await.unwrap();
    let handoffs: Vec<_> = rows
        .iter()
        .filter_map(|row| match &row.entry.event.transition {
            RunTransition::RebindMessageNotice {
                delivery,
                predecessor,
                ..
            } => Some((delivery, predecessor)),
            _ => None,
        })
        .collect();
    let [(successor, predecessor)] = handoffs.as_slice() else {
        panic!("exactly one notice remains eligible");
    };
    assert_eq!(*predecessor, &pending_id);
    assert_eq!(
        outcome.projection.message_notice_attempt(successor),
        Some(retry)
    );
    assert_eq!(
        outcome.projection.message_notice_destination(successor),
        Some(&destination)
    );
    assert!(
        !storage
            .reserve_message_notice(offer, "stale-generation", (ORIGIN, &member.digest), || Ok(
                ()
            ))
            .await
            .unwrap()
    );
    let late = fixture_event(
        "late-original-notice-receipt",
        &admitted_id,
        RunTransition::RecordDeliveryReceipt {
            delivery: admitted_id.clone(),
            receipt: DeliveryReceiptRecord {
                event_id: "late-original-notice-receipt".into(),
                occurred_at: 5,
                source_at: None,
                stage: DeliveryReceiptStage::TurnStarted,
                source: DeliveryReceiptSource::AgentHook,
                after_run_end: false,
            },
            owned_evidence: None,
            hook_evidence: Some(DeliveryHookEvidence {
                session_id: "fixture-native-session".into(),
                ..evidence
            }),
        },
    );
    storage
        .append_worker_delivery_evidence_for_offer(&late, Some("old-generation"), || Ok(()))
        .await
        .unwrap();
    let current = Run::replay(
        &storage
            .read_run_events(&team)
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.entry.event)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert_eq!(current.delivery_receipts(&admitted_id).len(), 1);
    assert!(current.delivery_receipts(successor).is_empty());

    let reserve_and_bind = async |id: &DeliveryId, generation: &str, binding: &SeatBinding| {
        let offer = storage
            .message_notice_candidates(node, generation)
            .await
            .unwrap()
            .into_iter()
            .find(|offer| &offer.delivery == id)
            .unwrap();
        assert_eq!(offer.message_id, pending.id);
        assert_eq!(&offer.destination, binding);
        assert!(
            storage
                .reserve_message_notice(&offer, generation, (ORIGIN, &member.digest), || Ok(()))
                .await
                .unwrap()
        );
        let bind = fixture_event(
            &format!("worker-bind:{}:{generation}:{}", id.0, offer.attempt),
            id,
            RunTransition::BindDeliverySession {
                delivery: id.clone(),
                evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                    session_id: binding.session_id.clone(),
                    token_digest: [23; 32],
                    native_session_id: Some(generation.into()),
                },
            },
        );
        storage
            .append_worker_delivery_evidence_for_offer(&bind, Some(generation), || Ok(()))
            .await
            .unwrap();
        bind.event_id
    };
    let middle_bind = reserve_and_bind(successor, "middle-generation", &destination).await;
    let (_, current_event) = storage
        .read_rebind_placement(&team, &RebindAuthority::Owner("owner"), recipient)
        .await
        .unwrap();
    let final_destination = SeatBinding {
        session_id: "final-session".into(),
        ..destination.clone()
    };
    storage
        .rebind_member(
            MemberRebind {
                previous_placement: &current_event,
                destination: &final_destination,
                binding_revision: "final-revision",
                ..command("final-rebind")
            },
            RebindAuthority::Owner("owner"),
            async |_| Ok(((), Ok(()))),
        )
        .await
        .unwrap();
    let rows = storage.read_run_events(&team).await.unwrap();
    let final_id = rows
        .iter()
        .find_map(|row| match &row.entry.event.transition {
            RunTransition::RebindMessageNotice {
                delivery,
                predecessor,
                ..
            } if predecessor == *successor => Some(delivery.clone()),
            _ => None,
        })
        .unwrap();
    let final_bind = reserve_and_bind(&final_id, "final-generation", &final_destination).await;
    let admit = async |id: &DeliveryId, generation: &str, session: &str, bind: &str| {
        storage
            .append_delivery_input_admission(
                id,
                node,
                DeliveryInputBinding {
                    generation,
                    expected_session_id: session,
                    bind_event_id: bind,
                },
                (1_000, 0),
                || Ok(()),
            )
            .await
    };
    assert!(
        admit(
            successor,
            "middle-generation",
            &destination.session_id,
            &middle_bind
        )
        .await
        .is_err()
    );
    let admit_final = || {
        admit(
            &final_id,
            "final-generation",
            &final_destination.session_id,
            &final_bind,
        )
    };
    assert!(admit_final().await.unwrap().is_some());
    assert!(admit_final().await.is_err());
    let receipt_id = "final-notice-receipt";
    let receipt = fixture_event(
        receipt_id,
        &final_id,
        RunTransition::RecordDeliveryReceipt {
            delivery: final_id.clone(),
            receipt: DeliveryReceiptRecord {
                event_id: receipt_id.into(),
                occurred_at: 5,
                source_at: None,
                stage: DeliveryReceiptStage::TurnStarted,
                source: DeliveryReceiptSource::AgentHook,
                after_run_end: false,
            },
            owned_evidence: None,
            hook_evidence: Some(DeliveryHookEvidence {
                session_id: "final-generation".into(),
                token_digest: [23; 32],
            }),
        },
    );
    storage
        .append_worker_delivery_evidence_for_offer(&receipt, Some("final-generation"), || Ok(()))
        .await
        .unwrap();
    let rows = storage.read_run_events(&team).await.unwrap();
    let admissions: Vec<_> = rows
        .iter()
        .filter_map(|row| match &row.entry.event.transition {
            RunTransition::AdmitDeliveryInput { delivery, .. }
                if [&pending_id, *successor, &final_id].contains(&delivery) =>
            {
                Some(delivery.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(admissions, [final_id]);
    let pending_command = pending.id.strip_prefix("message:").unwrap();
    let MessageOutcome::Recorded(message) = storage
        .lookup_message(member.scope(), pending_command)
        .await
        .unwrap()
    else {
        panic!("the original Message must retain the notice receipt");
    };
    assert_eq!(message.receipt.id, pending.id);
    assert_eq!(message.notice, MessageNotice::State("turn_started"));

    storage.sweep_messages().await.unwrap();
    assert_eq!(
        storage
            .recorded_owner_rebind(&team, recipient, "owner", "confirmed-rebind")
            .await
            .unwrap()
            .projection
            .message_notice_attempt(successor),
        Some(retry)
    );
    assert!(matches!(
        storage
            .recorded_owner_rebind(&team, recipient, "another-owner", "confirmed-rebind")
            .await,
        Err(LedgerError::RunActorRequired)
    ));
    seed_team(storage, "run:private-rebind", "another-owner", node, 91).await;
    for command_id in ["unrecorded-command", "run:private-rebind-start"] {
        assert!(matches!(
            storage
                .recorded_owner_rebind(&team, recipient, "owner", command_id)
                .await,
            Err(LedgerError::CommitUnknown)
        ));
    }
    let (_, current_event) = storage
        .read_rebind_placement(&team, &RebindAuthority::Owner("owner"), recipient)
        .await
        .unwrap();
    storage.revoke_worker_registration(node).await.unwrap();
    assert!(matches!(
        storage
            .rebind_member(
                MemberRebind {
                    previous_placement: &current_event,
                    destination: &lead.binding,
                    ..command("revoked-node")
                },
                RebindAuthority::Owner("owner"),
                async |_| Ok(((), Ok(())))
            )
            .await,
        Err(LedgerError::TargetSessionIneligible)
    ));
}

async fn rebind_writer_order(storage: &Storage) {
    use crate::{
        MemberEntryQuery, MemberReadScope, MemberRebind, MemberWriteAdmission, RebindAuthority,
        RecordedMemberCommand,
    };
    use std::{sync::Arc, time::Duration};

    for (label, revoke_first, node, id) in [
        ("revoke-first", true, "node-revoke-first", 78),
        ("rebind-first", false, "node-rebind-first", 79),
    ] {
        worker(storage, node, id).await;
        let [lead, member] = seed_team_with_roles(
            storage,
            &format!("run:{label}"),
            "owner",
            None,
            [("lead", "node-a", 1), ("worker", node, id)],
        )
        .await;
        let team = lead.team();
        let query = MemberEntryQuery {
            binding: &lead.binding,
            team: Some(&team),
            team_name: None,
            authorize: None,
            allow_ended_coordinator: false,
            infer_task: false,
        };
        let consume = |placements: &[MemberPlacement]| {
            placements
                .iter()
                .any(|seat| seat.event_id == lead.placement.event_id)
                .then_some(())
                .ok_or(LedgerError::SeatBindingChanged)
        };
        let admission = || MemberWriteAdmission {
            query,
            credential: (ORIGIN, &lead.digest),
            consume: &consume,
            confirm_live: &|| Ok(()),
            commit_gate: None,
            record_outcome: &|_| {},
        };
        let changed = SeatBinding {
            session_id: "replacement".into(),
            ..member.binding.clone()
        };
        let command = |id, previous, destination| MemberRebind {
            run: &team,
            member: &member.placement.seat.member,
            previous_placement: previous,
            destination,
            binding_revision: "fixture",
            command_id: id,
            occurred_at: 5,
        };
        if revoke_first {
            storage.revoke_worker_registration(node).await.unwrap();
            assert!(matches!(
                storage
                    .rebind_member::<()>(
                        command(label, &member.placement.event_id, &changed),
                        RebindAuthority::Coordinator {
                            placement: &lead.placement,
                            admission: Some(admission())
                        },
                        async |_| panic!("revoked Node must be refused before confirmation")
                    )
                    .await,
                Err(LedgerError::TargetSessionIneligible)
            ));
            continue;
        }

        let confirm = async |_| Ok(((), Ok(())));
        storage
            .rebind_member(
                command(label, &member.placement.event_id, &changed),
                RebindAuthority::Coordinator {
                    placement: &lead.placement,
                    admission: Some(admission()),
                },
                confirm,
            )
            .await
            .unwrap();
        storage
            .rebind_member(
                command(
                    "rebind-to-original",
                    "member-rebind:rebind-first",
                    &member.binding,
                ),
                RebindAuthority::Coordinator {
                    placement: &lead.placement,
                    admission: Some(admission()),
                },
                confirm,
            )
            .await
            .unwrap();
        assert!(matches!(
            storage
                .read_member_entry_history(
                    &team,
                    MemberReadScope {
                        placement: &member.placement,
                        binding: &member.binding,
                        credential: (ORIGIN, &member.digest),
                        confirm_live: &|| Ok(()),
                        proof_access: None,
                    }
                )
                .await,
            Err(LedgerError::SeatBindingChanged)
        ));
        let mut writer = storage.begin_ledger_write().await.unwrap();
        let old_write = MemberWriteAdmission {
            query: MemberEntryQuery {
                binding: &member.binding,
                ..query
            },
            credential: (ORIGIN, &member.digest),
            consume: &|placements| {
                placements
                    .contains(&member.placement)
                    .then_some(())
                    .ok_or(LedgerError::SeatBindingChanged)
            },
            ..admission()
        };
        assert!(matches!(
            super::super::member_entry::admit_member_write_in_transaction(&mut writer, &old_write)
                .await,
            Err(LedgerError::SeatBindingChanged)
        ));
        writer.finish(Ok(())).await.unwrap();

        if let Pool::Postgres(pool) = &storage.pool {
            // A deferred trigger blocks PostgreSQL's real COMMIT, after the
            // guarded transaction has appended its command and placement.
            sqlx::raw_sql(
                "CREATE FUNCTION hold_rebind_commit() RETURNS trigger LANGUAGE plpgsql AS $$
                BEGIN PERFORM pg_advisory_xact_lock(19763); RETURN NEW; END $$;
                CREATE CONSTRAINT TRIGGER hold_rebind_commit AFTER INSERT ON azami_ledger_events
                DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
                WHEN (NEW.command_id = 'delayed-rebind') EXECUTE FUNCTION hold_rebind_commit();",
            )
            .execute(pool)
            .await
            .unwrap();
            let mut blocker = pool.begin().await.unwrap();
            sqlx::query("SELECT pg_advisory_xact_lock(19763)")
                .execute(&mut *blocker)
                .await
                .unwrap();
            let observations = Arc::new(tokio::sync::RwLock::new(()));
            let mut request = Box::pin(storage.rebind_member(
                command(
                    "delayed-rebind",
                    "member-rebind:rebind-to-original",
                    &changed,
                ),
                RebindAuthority::Coordinator {
                    placement: &lead.placement,
                    admission: Some(admission()),
                },
                async |_| Ok((Arc::clone(&observations).read_owned().await, Ok(()))),
            ));
            tokio::select! {
                result = &mut request => panic!("COMMIT must still be blocked: {}", result.is_ok()),
                result = tokio::time::timeout(Duration::from_secs(5), async {
                    loop {
                        let waiting: bool = sqlx::query_scalar(
                            "SELECT EXISTS (SELECT 1 FROM pg_locks WHERE locktype = 'advisory'
                             AND classid = 0 AND objid = 19763 AND NOT granted)"
                        ).fetch_one(pool).await.unwrap();
                        if waiting { break; }
                        tokio::task::yield_now().await;
                    }
                }) => { result.unwrap(); }
            }
            drop(request);
            assert!(
                observations.try_write().is_err(),
                "a disconnected request must keep the observation fenced"
            );
            blocker.rollback().await.unwrap();
            let _updated = tokio::time::timeout(Duration::from_secs(5), observations.write())
                .await
                .unwrap();
            storage
                .with_member_command_reconciliation(
                    query,
                    (ORIGIN, &lead.digest),
                    "delayed-rebind",
                    |record| {
                        assert!(matches!(
                            record,
                            Some((_, RecordedMemberCommand::Rebind { .. }))
                        ));
                        Ok(())
                    },
                )
                .await
                .unwrap();
            assert_eq!(
                storage
                    .read_run_events(&team)
                    .await
                    .unwrap()
                    .iter()
                    .filter(|row| { row.entry.command_id.as_deref() == Some("delayed-rebind") })
                    .count(),
                1
            );
        }

        storage.revoke_worker_registration(node).await.unwrap();
        let current = storage
            .read_rebind_placement(
                &team,
                &RebindAuthority::Coordinator {
                    placement: &lead.placement,
                    admission: None,
                },
                &member.placement.seat.member,
            )
            .await
            .unwrap();
        assert!(
            current
                .0
                .seat_binding(&member.placement.seat.member)
                .is_some()
        );
        assert!(
            storage
                .with_member_entry(
                    MemberEntryQuery {
                        binding: &member.binding,
                        ..query
                    },
                    (ORIGIN, &member.digest),
                    |_| Ok(())
                )
                .await
                .is_err()
        );
    }
}

#[tokio::test]
async fn sqlite_continuation_claims_pin_their_cross_team_scope() {
    let directory = tempfile::tempdir().unwrap();
    let database = directory.path().join("continuation.db");
    let storage = Storage::connect(&format!("sqlite://{}?mode=rwc", database.display()))
        .await
        .unwrap();
    continuation_contract(storage).await;
}

#[tokio::test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
async fn postgres_continuation_claims_pin_their_cross_team_scope() {
    let database = crate::PostgresDatabase::create().await.unwrap();
    let url = database.url().to_owned();
    let control = Storage::connect(&url).await.unwrap();
    let Pool::Postgres(pool) = &control.pool else {
        unreachable!()
    };
    sqlx::query("CREATE SCHEMA azami_continuation_fixture")
        .execute(pool)
        .await
        .unwrap();
    let options = url
        .parse::<sqlx::postgres::PgConnectOptions>()
        .unwrap()
        .options([("search_path", "azami_continuation_fixture")]);
    #[expect(clippy::disallowed_methods, reason = "isolated disposable schema")]
    let fixture = sqlx::PgPool::connect_with(options).await.unwrap();
    continuation_contract(Storage::from_pool(Pool::Postgres(fixture))).await;
    sqlx::query("DROP SCHEMA azami_continuation_fixture CASCADE")
        .execute(pool)
        .await
        .unwrap();
}

async fn continuation_contract(storage: Storage) {
    use azami_formation::{DeliveryDeferralReason, DeliveryId, DeliveryInputBinding};

    use crate::continuation::ContinuationUse;

    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    worker(&storage, "node", 1).await;
    worker(&storage, "other-node", 2).await;
    let digest = [65; 32];
    let credential = (ORIGIN, &digest);
    let branch = |id: &str| SeatBinding {
        node_id: "node".into(),
        pane_id: format!("pane-{id}"),
        session_id: format!("session-{id}"),
    };
    let (a, b, c, sender_binding) = (branch("a"), branch("b"), branch("c"), branch("sender"));
    for (team, bindings) in [
        ("run:one", vec![&a, &sender_binding]),
        ("run:two", vec![&a]),
        ("run:conflict", vec![&a, &b]),
        ("run:existing", vec![&b]),
    ] {
        let team = RunId(team.into());
        let seats: Vec<_> = bindings
            .iter()
            .zip(["lead", "worker"])
            .map(|(binding, role)| Seat {
                placement: MemberPlacement {
                    seat: ActiveMemberSeat {
                        run: team.clone(),
                        member: MemberId(role.into()),
                        role: RoleId(role.into()),
                        team_name: None,
                    },
                    event_id: format!("{}-{role}", team.0),
                    ended: false,
                    inferred_task: None,
                },
                binding: (*binding).clone(),
                digest,
            })
            .collect();
        seed_team_seats(&storage, &team, "owner", None, &seats).await;
    }
    let team = RunId("run:one".into());
    let seat = |name: &str, binding: &SeatBinding| Seat {
        placement: MemberPlacement {
            seat: ActiveMemberSeat {
                run: team.clone(),
                member: MemberId(name.into()),
                role: RoleId(name.into()),
                team_name: None,
            },
            event_id: format!("{}-{name}", team.0),
            ended: false,
            inferred_task: None,
        },
        binding: binding.clone(),
        digest,
    };
    let lead = seat("lead", &a);
    let sender = seat("worker", &sender_binding);
    let pending = send(
        &storage,
        &sender,
        MessageRoute::OwnCoordinator,
        "Still pending",
    )
    .await;
    let delivery = DeliveryId(format!("delivery:{}", pending.id));
    let offer = storage
        .message_notice_candidates("node", "old-generation")
        .await
        .unwrap()
        .into_iter()
        .find(|offer| offer.delivery == delivery)
        .unwrap();
    assert!(
        storage
            .reserve_message_notice(&offer, "old-generation", credential, || Ok(()))
            .await
            .unwrap()
    );
    let bind = NewLedgerEvent {
        event_id: format!("worker-bind:{}:old-generation:1", delivery.0),
        occurred_at: 6,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: Some("node".into()),
        command_id: Some(format!("worker-bind:{}:old-generation:1", delivery.0)),
        causation_id: Some(delivery.0.clone()),
        event: RunEvent {
            run: team.clone(),
            transition: RunTransition::BindDeliverySession {
                delivery: delivery.clone(),
                evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                    session_id: a.session_id.clone(),
                    token_digest: [29; 32],
                    native_session_id: Some("old-native".into()),
                },
            },
        },
    };
    storage
        .append_worker_delivery_evidence_for_offer(&bind, Some("old-generation"), || Ok(()))
        .await
        .unwrap();
    let outgoing = existing_prepare(
        &storage,
        &lead,
        MessageRoute::OwnMember(MemberId("worker".into())),
        "Old placement",
    )
    .await;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis()
        .try_into()
        .unwrap();
    let first = ContinuationUse {
        anchor: &a,
        destination: &b,
        generation: "generation",
        order: 2,
        prompt: "first",
        revision: "revision-b",
        scope_revision: "original-scope",
        expires_at_ms: now + 30_000,
        anchor_launch: "launch-a",
        anchor_transcript: "transcript-a",
        destination_launch: "launch-b",
        destination_transcript: "transcript-b",
    };
    let old = ContinuationUse {
        order: 1,
        prompt: "old",
        ..first
    };
    assert!(matches!(
        storage.plan_continuation((ORIGIN, &[66; 32]), &first).await,
        Err(LedgerError::WorkerCredentialRejected)
    ));
    let expired = ContinuationUse {
        expires_at_ms: now + 150,
        prompt: "expired",
        ..first
    };
    let expired_plan = storage
        .plan_continuation(credential, &expired)
        .await
        .unwrap();
    let before_expiry = storage.read_run_events(&team).await.unwrap();
    let writer = storage.begin_ledger_write().await.unwrap();
    let commit =
        storage.commit_continuation::<()>(credential, &expired, &expired_plan, now, async || {
            panic!("expired evidence must fail before final observation")
        });
    tokio::pin!(commit);
    let expires = std::time::UNIX_EPOCH
        + std::time::Duration::from_millis(u64::try_from(expired.expires_at_ms).unwrap());
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
    tokio::select! {
        biased;
        result = &mut commit => panic!("continuation completed with the writer held: {result:?}"),
        elapsed = tokio::time::timeout_at(deadline, async {
            while std::time::SystemTime::now() < expires {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
            }
        }) => elapsed.expect("the continuation must expire before the writer is released"),
    }
    writer.finish(Ok(())).await.unwrap();
    assert_eq!(
        tokio::time::timeout_at(deadline, commit).await.unwrap(),
        Err(LedgerError::TargetSessionIneligible)
    );
    assert_eq!(storage.read_run_events(&team).await.unwrap(), before_expiry);
    assert_eq!(
        storage
            .recorded_continuation(credential, &expired)
            .await
            .unwrap(),
        None
    );
    let old_plan = storage.plan_continuation(credential, &old).await.unwrap();
    let plan = storage.plan_continuation(credential, &first).await.unwrap();
    assert!(matches!(
        storage
            .commit_continuation(credential, &first, &plan, now, async || {
                ((), Err(LedgerError::TargetSessionIneligible))
            })
            .await,
        Err(LedgerError::TargetSessionIneligible)
    ));
    assert!(
        storage
            .recorded_continuation(credential, &first)
            .await
            .unwrap()
            .is_none()
    );
    let committing = tokio::sync::Notify::new();
    let finish = tokio::sync::Notify::new();
    let change = storage.commit_continuation(credential, &first, &plan, now, async || {
        committing.notify_one();
        finish.notified().await;
        ((), Ok(()))
    });
    let competing = async {
        committing.notified().await;
        let old_command =
            storage.submit_message(lead.scope(), &outgoing.command_id, "Old placement");
        let old_input = storage.append_delivery_input_admission(
            &delivery,
            "node",
            DeliveryInputBinding {
                generation: "old-generation",
                expected_session_id: &a.session_id,
                bind_event_id: &bind.event_id,
            },
            (1000, 0),
            || Ok(()),
        );
        let (old_command, old_input, ()) = tokio::join!(old_command, old_input, async {
            tokio::task::yield_now().await;
            finish.notify_one();
        });
        assert!(old_command.is_err(), "{old_command:?}");
        assert!(old_input.is_err());
    };
    let (outcome, ()) = tokio::join!(change, competing);
    let outcome = outcome.unwrap();
    assert!(matches!(
        storage
            .submit_message(lead.scope(), &outgoing.command_id, "Old placement")
            .await,
        Err(MessageError::Source)
    ));
    assert_eq!(outcome.teams.len(), 3);
    assert_eq!(outcome.teams.iter().filter(|team| team.moved).count(), 2);
    assert_eq!(
        storage
            .recorded_continuation(credential, &first)
            .await
            .unwrap(),
        Some(outcome)
    );
    assert!(matches!(
        storage
            .commit_continuation(credential, &old, &old_plan, now, async || ((), Ok(())))
            .await,
        Err(LedgerError::TargetSessionIneligible)
    ));
    let notices = storage
        .message_notice_candidates("node", "generation")
        .await
        .unwrap();
    assert_eq!(notices.len(), 4);
    let successor = notices
        .iter()
        .find(|notice| notice.message_id == pending.id)
        .unwrap();
    assert_ne!(successor.delivery, delivery);
    assert_eq!(successor.destination, b);
    assert_eq!(
        notices
            .iter()
            .filter(|notice| notice
                .continuation
                .as_ref()
                .is_some_and(|(_, moved)| *moved))
            .count(),
        2
    );

    let lead_id = MemberId("lead".into());
    let b_rows = storage.read_run_events(&team).await.unwrap();
    let b_placement = crate::placement_event_id(&b_rows, &lead_id).unwrap();
    // Simulate a Worker that lost its local history and now proposes A as
    // both endpoints. The persisted branch must not lead it to B's seats.
    for (launch, transcript) in [
        ("new-launch-a", "transcript-a"),
        ("launch-a", "replaced-transcript-a"),
    ] {
        let recreated = ContinuationUse {
            anchor: &a,
            destination: &a,
            anchor_launch: launch,
            destination_launch: launch,
            anchor_transcript: transcript,
            destination_transcript: transcript,
            generation: "new-worker-generation",
            order: 1,
            prompt: "recreated-anchor",
            revision: "new-observation-a",
            ..first
        };
        assert!(matches!(
            storage.plan_continuation(credential, &recreated).await,
            Err(LedgerError::TargetSessionIneligible)
        ));
        assert_eq!(
            storage
                .recorded_continuation(credential, &recreated)
                .await
                .unwrap(),
            None
        );
    }
    let replacement_target = ContinuationUse {
        anchor: &b,
        destination: &a,
        anchor_launch: "launch-b",
        anchor_transcript: "transcript-b",
        destination_launch: "launch-a",
        destination_transcript: "replaced-transcript-a",
        order: 3,
        prompt: "replacement-target",
        ..first
    };
    assert!(matches!(
        storage
            .plan_continuation(credential, &replacement_target)
            .await,
        Err(LedgerError::TargetSessionIneligible)
    ));
    assert_eq!(storage.read_run_events(&team).await.unwrap(), b_rows);
    let second = ContinuationUse {
        anchor: &b,
        destination: &c,
        anchor_launch: "launch-b",
        anchor_transcript: "transcript-b",
        destination_launch: "launch-c",
        destination_transcript: "transcript-c",
        order: 3,
        prompt: "second",
        revision: "revision-c",
        ..first
    };
    let second_plan = storage
        .plan_continuation(credential, &second)
        .await
        .unwrap();
    assert_eq!(second_plan.source(), &b);
    let outcome = storage
        .commit_continuation(credential, &second, &second_plan, now, async || {
            ((), Ok(()))
        })
        .await
        .unwrap();
    assert_eq!(outcome.teams.len(), 2);
    assert!(outcome.teams.iter().all(|team| team.moved));

    let late = ContinuationUse {
        order: 4,
        prompt: "late",
        ..first
    };
    let same = ContinuationUse {
        destination: &c,
        anchor: &c,
        anchor_launch: "launch-c",
        anchor_transcript: "transcript-c",
        order: 5,
        prompt: "same",
        ..second
    };
    let same_plan = storage.plan_continuation(credential, &same).await.unwrap();
    let late_plan = storage.plan_continuation(credential, &late).await.unwrap();
    assert!(
        storage
            .commit_continuation(credential, &same, &same_plan, now, async || {
                ((), Ok(()))
            })
            .await
            .unwrap()
            .teams
            .is_empty()
    );
    assert!(matches!(
        storage
            .commit_continuation(credential, &late, &late_plan, now, async || ((), Ok(())))
            .await,
        Err(LedgerError::TargetSessionIneligible)
    ));

    for (team, binding) in [
        ("run:one", &c),
        ("run:two", &c),
        ("run:conflict", &a),
        ("run:existing", &b),
    ] {
        let rows = storage.read_run_events(&RunId(team.into())).await.unwrap();
        let events: Vec<_> = rows.iter().map(|row| row.entry.event.clone()).collect();
        let run = Run::replay(&events).unwrap();
        let lead = MemberId("lead".into());
        assert_eq!(run.occupant(&RoleId("lead".into())), Some(&lead));
        assert_eq!(run.seat_binding(&lead), Some(binding));
    }

    let returned = ContinuationUse {
        anchor: &a,
        destination: &a,
        destination_launch: "launch-a",
        destination_transcript: "transcript-a",
        order: 6,
        prompt: "returned",
        revision: "revision-a",
        ..first
    };
    let return_plan = storage
        .plan_continuation(credential, &returned)
        .await
        .unwrap();
    storage
        .commit_continuation(credential, &returned, &return_plan, now, async || {
            ((), Ok(()))
        })
        .await
        .unwrap();
    let rows = storage.read_run_events(&team).await.unwrap();
    let new_placement = crate::placement_event_id(&rows, &lead_id).unwrap();
    assert_ne!(new_placement, lead.placement.event_id);
    let mut issue = NewLedgerEvent {
        event_id: "bearer-write-after-return".into(),
        occurred_at: now,
        source_at: None,
        actor: LedgerActor {
            member: Some(lead_id.clone()),
            role: Some(RoleId("lead".into())),
            session_id: Some(a.session_id.clone()),
            expected_placement_event: None,
        },
        node_id: Some("node".into()),
        command_id: Some("bearer-write-after-return".into()),
        causation_id: None,
        event: RunEvent {
            run: team.clone(),
            transition: RunTransition::IssueTask {
                by: lead_id.clone(),
                task: azami_formation::Task {
                    id: azami_formation::TaskId("task:bearer-write-after-return".into()),
                    member: MemberId("worker".into()),
                    summary: "Write through the current placement".into(),
                    touching: vec![],
                    acceptance: vec!["Only the current credential writes".into()],
                },
            },
        },
    };
    for expired in [&lead.placement.event_id, b_placement] {
        issue.actor.expected_placement_event = Some(expired.to_owned());
        assert_eq!(
            storage
                .append_task_delivery(&issue, &a, |_| Err(
                    DeliveryDeferralReason::WorkerUnavailable
                ))
                .await,
            Err(LedgerError::SeatBindingChanged),
        );
    }
    issue.actor.expected_placement_event = Some(new_placement.to_owned());
    storage
        .append_task_delivery(&issue, &a, |_| {
            Err(DeliveryDeferralReason::WorkerUnavailable)
        })
        .await
        .unwrap();
    assert!(
        storage
            .append_delivery_input_admission(
                &delivery,
                "node",
                DeliveryInputBinding {
                    generation: "old-generation",
                    expected_session_id: &a.session_id,
                    bind_event_id: &bind.event_id,
                },
                (1000, 0),
                || Ok(()),
            )
            .await
            .is_err()
    );
}

async fn same_pane_reconnect_contract(storage: Storage) {
    use std::collections::BTreeMap;

    use crate::reconnect::{ReconnectOutcome, ReconnectWrite, SourceState};
    use azami_formation::{DeliveryId, DeliveryInputBinding};

    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let node = "reconnect-node";
    worker(&storage, node, 55).await;
    let [lead, member] = seed_team(&storage, "run:reconnect", "owner", node, 55).await;
    let team = lead.team();
    let source = lead.binding.session_id.clone();
    let destination = SeatBinding {
        session_id: "current-claude".into(),
        ..lead.binding.clone()
    };
    let credential = (ORIGIN, &lead.digest);
    fn request<'a>(
        team: &'a RunId,
        command: &'a str,
        destination: &'a SeatBinding,
        sources: &'a BTreeMap<String, SourceState>,
    ) -> ReconnectWrite<'a> {
        ReconnectWrite {
            command,
            team: Some(team),
            destination,
            revision: "observation",
            sources,
            occurred_at: 7,
        }
    }
    let cannot_write = async || -> ((), Result<(), LedgerError>) {
        panic!("a rejected reconnect reached commitment")
    };
    let ended = BTreeMap::from([(source.clone(), SourceState::Ended)]);
    assert_eq!(
        storage
            .reconnect_member(
                credential,
                request(&team, "missing-history", &destination, &BTreeMap::new()),
                cannot_write,
            )
            .await
            .unwrap(),
        ReconnectOutcome::MissingHistory,
    );
    for state in [
        SourceState::Alive,
        SourceState::Unknown,
        SourceState::DifferentHerdr,
    ] {
        let sources = BTreeMap::from([(source.clone(), state)]);
        assert_eq!(
            storage
                .reconnect_member(
                    credential,
                    request(&team, "blocked", &destination, &sources),
                    cannot_write,
                )
                .await
                .unwrap(),
            ReconnectOutcome::Source(state),
        );
    }
    let other_pane = SeatBinding {
        pane_id: "other-pane".into(),
        ..destination.clone()
    };
    assert_eq!(
        storage
            .reconnect_member(
                credential,
                request(&team, "other-pane", &other_pane, &ended),
                cannot_write,
            )
            .await
            .unwrap(),
        ReconnectOutcome::NoPlacement,
    );

    // Preserve the ambiguity of two recorded seats in the same pane.
    let other_team = RunId("run:reconnect-other".into());
    let other_lead = Seat {
        placement: MemberPlacement {
            seat: ActiveMemberSeat {
                run: other_team.clone(),
                member: lead.placement.seat.member.clone(),
                role: lead.placement.seat.role.clone(),
                team_name: None,
            },
            event_id: format!("{}-lead", other_team.0),
            ended: false,
            inferred_task: None,
        },
        binding: SeatBinding {
            session_id: "other-recorded-claude".into(),
            ..lead.binding.clone()
        },
        digest: lead.digest,
    };
    seed_team_seats(&storage, &other_team, "owner", None, &[other_lead]).await;
    let both_ended = BTreeMap::from([
        (source.clone(), SourceState::Ended),
        ("other-recorded-claude".into(), SourceState::Ended),
    ]);
    assert_eq!(
        storage
            .reconnect_member(
                credential,
                ReconnectWrite {
                    team: None,
                    ..request(&team, "ambiguous", &destination, &both_ended)
                },
                cannot_write,
            )
            .await
            .unwrap(),
        ReconnectOutcome::Ambiguous(vec![team.clone(), other_team]),
    );

    let pending = send(&storage, &member, MessageRoute::OwnCoordinator, "Pending").await;
    let prior = send(
        &storage,
        &member,
        MessageRoute::OwnCoordinator,
        "Previously admitted",
    )
    .await;
    let prior = DeliveryId(format!("delivery:{}", prior.id));
    let pending = DeliveryId(format!("delivery:{}", pending.id));
    let offers = storage
        .message_notice_candidates(node, "old-generation")
        .await
        .unwrap();
    let offer = offers.iter().find(|offer| offer.delivery == prior).unwrap();
    assert!(
        storage
            .reserve_message_notice(offer, "old-generation", credential, || Ok(()))
            .await
            .unwrap()
    );
    let bind_id = format!("worker-bind:{}:old-generation:1", prior.0);
    let bind = NewLedgerEvent {
        event_id: bind_id.clone(),
        occurred_at: 5,
        source_at: None,
        actor: LedgerActor::default(),
        node_id: Some(node.into()),
        command_id: Some(bind_id),
        causation_id: Some(prior.0.clone()),
        event: RunEvent {
            run: team.clone(),
            transition: RunTransition::BindDeliverySession {
                delivery: prior.clone(),
                evidence: azami_formation::DeliveryBindEvidence::NativeHook {
                    session_id: source.clone(),
                    token_digest: [45; 32],
                    native_session_id: Some("original-claude".into()),
                },
            },
        },
    };
    storage
        .append_worker_delivery_evidence_for_offer(&bind, Some("old-generation"), || Ok(()))
        .await
        .unwrap();
    storage
        .append_delivery_input_with_credential(
            &prior,
            node,
            DeliveryInputBinding {
                generation: "old-generation",
                expected_session_id: &source,
                bind_event_id: &bind.event_id,
            },
            (600_000, 0),
            Some(credential),
            |_| Ok(()),
        )
        .await
        .unwrap()
        .unwrap();

    let (first, second) = tokio::join!(
        storage.reconnect_member(
            credential,
            request(&team, "reconnect-a", &destination, &both_ended),
            async || ((), Ok(()))
        ),
        storage.reconnect_member(
            credential,
            request(&team, "reconnect-b", &destination, &both_ended),
            async || ((), Ok(()))
        ),
    );
    let (first, second) = (first.unwrap(), second.unwrap());
    let moved = ReconnectOutcome::Moved {
        team: team.clone(),
        member: lead.placement.seat.member.clone(),
    };
    let command = if first == moved {
        assert_eq!(second, ReconnectOutcome::NoPlacement);
        "reconnect-a"
    } else {
        assert_eq!(first, ReconnectOutcome::NoPlacement);
        assert_eq!(second, moved);
        "reconnect-b"
    };
    // Simulate losing the reply. Lookup uses no old bindings or observation
    // generation, and the same command is private to the recorded placement.
    assert_eq!(
        storage
            .recorded_reconnect(credential, command, &destination)
            .await
            .unwrap(),
        Some(moved)
    );
    assert_eq!(
        storage
            .recorded_reconnect(credential, command, &other_pane)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        storage
            .recorded_reconnect(credential, &format!("{}-start", team.0), &destination)
            .await
            .unwrap(),
        None
    );
    let rows = storage.read_run_events(&team).await.unwrap();
    let successors: Vec<_> = rows
        .iter()
        .filter_map(|row| match &row.entry.event.transition {
            RunTransition::RebindMessageNotice { predecessor, .. } => Some(predecessor),
            _ => None,
        })
        .collect();
    assert_eq!(successors, [&pending]);
    assert_eq!(
        rows.iter()
            .filter(|row| matches!(
                row.entry.event.transition,
                RunTransition::MemberRebound { .. }
            ))
            .count(),
        1
    );
}

#[test]
fn sqlite_same_pane_reconnect_moves_one_placement_without_replaying_input() {
    run_message_contract(|| async {
        let directory = std::env::var_os("AZAMI_TEST_WORKER_SQLITE_DIR")
            .map_or_else(tempfile::tempdir, tempfile::tempdir_in)
            .unwrap();
        let path = directory.path().join("reconnect.db");
        let storage = Storage::connect(&format!("sqlite://{}?mode=rwc", path.display()))
            .await
            .unwrap();
        same_pane_reconnect_contract(storage).await;
    });
}

#[test]
#[ignore = "requires the disposable PostgreSQL service supplied by CI"]
fn postgres_same_pane_reconnect_moves_one_placement_without_replaying_input() {
    run_message_contract(|| async {
        let database = crate::PostgresDatabase::create().await.unwrap();
        let url = database.url().to_owned();
        let control = Storage::connect(&url).await.unwrap();
        let Pool::Postgres(pool) = &control.pool else {
            unreachable!()
        };
        sqlx::query("CREATE SCHEMA azami_same_pane_reconnect_fixture")
            .execute(pool)
            .await
            .unwrap();
        let options = url
            .parse::<sqlx::postgres::PgConnectOptions>()
            .unwrap()
            .options([("search_path", "azami_same_pane_reconnect_fixture")]);
        #[expect(clippy::disallowed_methods, reason = "isolated disposable schema")]
        let fixture = sqlx::PgPool::connect_with(options).await.unwrap();
        same_pane_reconnect_contract(Storage::from_pool(Pool::Postgres(fixture))).await;
        sqlx::query("DROP SCHEMA azami_same_pane_reconnect_fixture CASCADE")
            .execute(pool)
            .await
            .unwrap();
    });
}

#[derive(Default)]
struct ReplaySample {
    histories: usize,
    rows: usize,
    hold_micros: Option<u128>,
}

thread_local! {
    static REPLAY_SAMPLE: std::cell::RefCell<Option<ReplaySample>> = const { std::cell::RefCell::new(None) };
}

pub(crate) fn record_replay(rows: usize) {
    REPLAY_SAMPLE.with_borrow_mut(|sample| {
        if let Some(sample) = sample {
            sample.histories += 1;
            sample.rows += rows;
        }
    });
}

pub(crate) fn record_writer_hold(micros: u128) {
    REPLAY_SAMPLE.with_borrow_mut(|sample| {
        if let Some(sample) = sample {
            assert!(sample.hold_micros.replace(micros).is_none());
        }
    });
}

async fn replay_sample(label: &str, operation: impl Future<Output = ()>) {
    REPLAY_SAMPLE.replace(Some(ReplaySample::default()));
    operation.await;
    let sample = REPLAY_SAMPLE.take().unwrap();
    assert!(sample.histories > 0);
    println!(
        "replay_sample {label} histories={} rows={} hold_micros={}",
        sample.histories,
        sample.rows,
        sample.hold_micros.unwrap()
    );
}

#[test]
#[ignore = "performance trial uses a disposable long-history Ledger"]
fn sqlite_prepared_write_replay_trial() {
    run_message_contract(|| async {
        let url = std::env::var("AZAMI_REPLAY_TRIAL_SQLITE_URL").unwrap();
        Box::pin(prepared_write_replay_trial(
            Storage::connect(&url).await.unwrap(),
            std::env::var_os("AZAMI_REPLAY_TRIAL_SEED").is_some(),
        ))
        .await;
    });
}

#[test]
#[ignore = "performance trial requires a dedicated disposable database"]
fn postgres_prepared_write_replay_trial() {
    run_message_contract(|| async {
        if std::env::var_os("AZAMI_TEST_POSTGRES_ADMIN_URL").is_none() {
            // The paired performance experiment can reuse a pre-seeded database.
            let url = crate::test_postgres_url("AZAMI_TEST_POSTGRES_URL").unwrap();
            Box::pin(prepared_write_replay_trial(
                Storage::connect(&url).await.unwrap(),
                std::env::var_os("AZAMI_REPLAY_TRIAL_SEED").is_some(),
            ))
            .await;
        } else {
            let database = crate::PostgresDatabase::create().await.unwrap();
            Box::pin(prepared_write_replay_trial(
                Storage::connect(database.url()).await.unwrap(),
                true,
            ))
            .await;
        }
    });
}

async fn prepared_write_replay_trial(storage: Storage, seed: bool) {
    use crate::{MemberEntryQuery, MemberWriteAdmission, MemberWriteOutcome};
    use azami_formation::{Report, ReportId, ReportKind, Task, TaskId};
    use std::sync::Mutex;

    storage.migrate(MigrationMode::Explicit).await.unwrap();
    let _reader = storage.register_ledger_reader().await.unwrap();
    let name = TeamName::parse("long-history").unwrap();
    let team = RunId("run:replay".into());
    let issue = |id: &str| RunTransition::IssueTask {
        by: MemberId("lead".into()),
        task: Task {
            id: TaskId(id.into()),
            member: MemberId("worker".into()),
            summary: "Check the result".into(),
            touching: vec![],
            acceptance: vec!["Record the result".into()],
        },
    };
    let result = |task: &str| RunTransition::RecordReport {
        task: TaskId(task.into()),
        report: Report {
            id: ReportId(format!("result-{task}")),
            kind: ReportKind::Result,
            by: MemberId("worker".into()),
        },
    };
    let entry = |id: &str, seat: &Seat, transition| NewLedgerEvent {
        event_id: id.into(),
        occurred_at: 5,
        source_at: None,
        actor: LedgerActor {
            expected_placement_event: None,
            member: Some(seat.placement.seat.member.clone()),
            role: Some(seat.placement.seat.role.clone()),
            session_id: Some(seat.binding.session_id.clone()),
        },
        node_id: None,
        command_id: Some(id.into()),
        causation_id: None,
        event: RunEvent {
            run: team.clone(),
            transition,
        },
    };

    if seed {
        worker(&storage, "replay-node", 1).await;
        let [lead, member] = seed_team_with_name(
            &storage,
            &team.0,
            "owner",
            "replay-node",
            1,
            Some(name.clone()),
        )
        .await;
        for id in ["result-target", "close-target"] {
            storage
                .append_bound_member_command(&entry(id, &lead, issue(id)), &lead.binding)
                .await
                .unwrap();
        }
        storage
            .append_bound_member_report(
                &entry("seed-result", &member, result("close-target")),
                &member.binding,
                "Fixture Result",
            )
            .await
            .unwrap();
        let mut tx = storage.begin_ledger_write().await.unwrap();
        const FILL: &str = "WITH RECURSIVE ordinal(n) AS (
                VALUES (1) UNION ALL SELECT n + 1 FROM ordinal WHERE n < 19994
            )
            INSERT INTO azami_ledger_events (event_id, run_id, event_type, schema_version, occurred_at, transition)
            SELECT 'fill-' || n, $1, 'message_recorded', 1, 5,
                   '{\"message_recorded\":{\"by\":\"worker\"}}' FROM ordinal";
        assert_eq!(
            execute!(&mut tx, |conn| sqlx::query(FILL)
                .bind(&team.0)
                .execute(conn))
            .unwrap(),
            19_994
        );
        tx.finish(Ok(())).await.unwrap();
    }

    let seats = ["lead", "worker"].map(|role| Seat {
        placement: MemberPlacement {
            seat: ActiveMemberSeat {
                run: team.clone(),
                member: MemberId(role.into()),
                role: RoleId(role.into()),
                team_name: Some(name.clone()),
            },
            event_id: format!("{}-{role}", team.0),
            ended: false,
            inferred_task: None,
        },
        binding: SeatBinding {
            node_id: "replay-node".into(),
            pane_id: format!("{}-{role}", team.0),
            session_id: format!("session-{}-{role}", team.0),
        },
        digest: [65; 32],
    });
    let [lead, member] = &seats;
    let query = |seat: &Seat| MemberEntryQuery {
        binding: if seat.binding == lead.binding {
            &lead.binding
        } else {
            &member.binding
        },
        team: None,
        team_name: None,
        authorize: None,
        allow_ended_coordinator: false,
        infer_task: false,
    };
    let before = storage.read_run_events(&team).await.unwrap();
    assert_eq!(before.len(), 20_000);

    for (label, destination) in [
        (
            "message",
            MessageRoute::OwnMember(member.placement.seat.member.clone()).into(),
        ),
        ("message-named", MessageDestination::TeamName(name.clone())),
    ] {
        replay_sample(label, async {
            let reply: Result<(), &str> = storage
                .prepare_entry_message(
                    query(lead),
                    lead.scope().credential,
                    MessageEntryIntent::Fresh(destination),
                    [0; 32],
                    |seats| {
                        assert_eq!(seats.as_slice(), std::slice::from_ref(&lead.placement));
                        Ok((lead.placement.clone(), ()))
                    },
                    |_, (), _, announcement| {
                        assert!(!announcement);
                        Err("fixture rolls back after reservation")
                    },
                )
                .await
                .unwrap();
            assert_eq!(reply, Err("fixture rolls back after reservation"));
        })
        .await;
    }

    for (label, seat, transition) in [
        ("task", lead, issue("trial-task")),
        ("result", member, result("result-target")),
        (
            "close",
            lead,
            RunTransition::CloseTask {
                by: lead.placement.seat.member.clone(),
                task: TaskId("close-target".into()),
            },
        ),
    ] {
        replay_sample(label, async {
            let out = Mutex::new(None);
            let observe_outcome = |outcome| *out.lock().unwrap() = Some(outcome);
            let consume = |placements: &[MemberPlacement]| {
                assert_eq!(placements, std::slice::from_ref(&seat.placement));
                Ok(())
            };
            let admission = MemberWriteAdmission {
                query: query(seat),
                credential: seat.scope().credential,
                consume: &consume,
                confirm_live: &|| Err(LedgerError::MemberObservationUnavailable),
                commit_gate: None,
                record_outcome: &observe_outcome,
            };
            let proposed = entry(label, seat, transition);
            let result = match label {
                "task" => {
                    storage
                        .append_prepared_task_fenced_delivery(
                            &proposed,
                            |_, _| Ok(("trial-generation".into(), true)),
                            admission,
                        )
                        .await
                }
                "result" => {
                    storage
                        .append_prepared_member_report(&proposed, "Trial result", admission)
                        .await
                }
                _ => {
                    storage
                        .append_task_close_with_admission(
                            &proposed,
                            &seat.binding,
                            |_, _, _, _| unreachable!("fixture has no outstanding input"),
                            Some(admission),
                        )
                        .await
                }
            };
            assert!(matches!(
                result,
                Err(LedgerError::MemberObservationUnavailable)
            ));
            assert_eq!(*out.lock().unwrap(), Some(MemberWriteOutcome::RolledBack));
        })
        .await;
    }
    assert_eq!(storage.read_run_events(&team).await.unwrap(), before);
    let mut tx = storage.begin_ledger_write().await.unwrap();
    assert_eq!(
        query!(&mut tx, |conn| sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM azami_message_preparations"
        )
        .fetch_one(conn))
        .unwrap(),
        0
    );
    for command in ["task", "result", "close"] {
        assert!(
            recorded_range(tx.connection(), command)
                .await
                .unwrap()
                .is_none()
        );
    }
    tx.finish(Ok(())).await.unwrap();
}
