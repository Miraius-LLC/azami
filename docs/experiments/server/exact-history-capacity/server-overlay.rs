// Included temporarily at the end of apps/server/src/lib.rs.
const PROBE_TEAM_SIZES: [i32; 9] = [37700, 19000, 10000, 5000, 4000, 2000, 1300, 700, 300];

async fn memory_probe_seed(storage: Arc<Storage>) -> io::Result<()> {
    use azami_application::{InitialSeating, RunLifecycle};
    use azami_formation::{
        FormationDefinition, MemberId, RoleId, RunId, RunStart, SeatBinding, SeatingActor,
        SeatingChange,
    };
    use azami_storage::SeatingCommand;
    let _reader = storage
        .register_ledger_reader()
        .await
        .map_err(io::Error::other)?;
    let origin = "http://127.0.0.1:1";
    storage
        .create_worker_pairing("memory-node", origin, &[3; 32], Duration::from_secs(60))
        .await
        .map_err(io::Error::other)?;
    storage
        .redeem_worker_pairing(origin, &[3; 32], &[4; 32])
        .await
        .map_err(io::Error::other)?;
    let lifecycle = RunLifecycle::new(Arc::clone(&storage));
    let actor = SeatingActor::Operator {
        operator_id: "operator".into(),
    };
    let definition = FormationDefinition::from_toml(
        "version = 1\nid = 'memory'\ncoordinator = 'lead'\n[[roles]]\nid = 'lead'\n",
    )
    .map_err(io::Error::other)?;
    for (index, size) in PROBE_TEAM_SIZES.into_iter().enumerate() {
        let run = RunId(format!("run:memory-{index}"));
        let member = MemberId(format!("member-{index}"));
        lifecycle
            .start_with_seating(
                &SeatingCommand {
                    run: &run,
                    command_id: &format!("memory-seed-{index}"),
                    occurred_at: 1_700_000_000_000,
                    actor: &actor,
                },
                InitialSeating {
                    start: RunStart {
                        definition: definition.clone(),
                        definition_digest: "probe".into(),
                        azami_version: "probe".into(),
                        policy_version: "1".into(),
                        enrolled_create: None,
                    },
                    operator_id: "operator".into(),
                    communication_tag: None,
                    source_run: None,
                    seats: vec![SeatingChange::Add {
                        role: RoleId("lead".into()),
                        member: member.clone(),
                        binding: SeatBinding {
                            node_id: "memory-node".into(),
                            pane_id: format!("pane-{index}"),
                            session_id: format!("session-{index}"),
                            window_id: None,
                        },
                    }],
                },
                |_| true,
            )
            .await
            .map_err(io::Error::other)?;
        storage
            .memory_probe_fill(&run, &member, size - 2)
            .await
            .map_err(io::Error::other)?;
    }
    Ok(())
}

async fn memory_probe_collect(storage: Arc<Storage>, directory: std::path::PathBuf) {
    let request = directory.join("storage.request");
    let temporary = directory.join("storage.tmp");
    let output = directory.join("storage.tsv");
    let mut last = String::new();
    loop {
        tokio::time::sleep(Duration::from_millis(250)).await;
        let Ok(command) = std::fs::read_to_string(&request) else {
            continue;
        };
        if command == last {
            continue;
        }
        last = command;
        let label = last.trim();
        let (events, slack, chunks) = storage.memory_probe_stats();
        let line = format!("{label}\t{events}\t{slack}\t{chunks}\n");
        if std::fs::write(&temporary, line).is_ok() {
            let _ = std::fs::rename(&temporary, &output);
        }
    }
}
