    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires a dedicated disposable PostgreSQL 19 cluster"]
    async fn postgres_writer_contention_probe() {
        use tracing_subscriber::prelude::*;
        let url = azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL").unwrap();
        let _scope = tracing::subscriber::set_default(tracing_subscriber::registry().with(WriterProbeLayer));
        member_report_contract(
            ServerFixture::with_database_url("writer-contention", Some(&url)), Addition::Vacant, None,
        ).await;
    }

    #[cfg(unix)]
    static WRITER_PROBE_ENABLED: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);

    #[cfg(unix)]
    struct WriterProbeLayer;

    #[cfg(unix)]
    #[derive(Default)]
    struct WriterProbeFields {
        command: String,
        rpc: String,
        wait_ns: u64,
        hold_ns: u64,
        complete: bool,
    }

    #[cfg(unix)]
    impl tracing::field::Visit for WriterProbeFields {
        fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            match field.name() {
                "probe_command" => self.command = value.to_owned(),
                "probe_rpc" => self.rpc = value.to_owned(),
                _ => {}
            }
        }
        fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
            match field.name() {
                "wait_ns" => self.wait_ns = value,
                "hold_ns" => self.hold_ns = value,
                _ => {}
            }
        }
        fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
            if field.name() == "complete" { self.complete = value; }
        }
    }

    #[cfg(unix)]
    impl<S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>>
        tracing_subscriber::Layer<S> for WriterProbeLayer
    {
        fn on_new_span(
            &self, attrs: &tracing::span::Attributes<'_>, id: &tracing::Id,
            ctx: tracing_subscriber::layer::Context<'_, S>,
        ) {
            if attrs.metadata().name() == "ledger_api" {
                let mut fields = WriterProbeFields::default();
                attrs.record(&mut fields);
                ctx.span(id).unwrap().extensions_mut().insert(fields);
            }
        }
        fn on_event(
            &self, event: &tracing::Event<'_>, ctx: tracing_subscriber::layer::Context<'_, S>,
        ) {
            if event.metadata().target() != "ledger_lock_probe"
                || !WRITER_PROBE_ENABLED.load(std::sync::atomic::Ordering::Relaxed) { return; }
            let mut fields = WriterProbeFields::default();
            event.record(&mut fields);
            let (command, rpc) = ctx.event_scope(event)
                .and_then(|mut scope| scope.find_map(|span| {
                    span.extensions().get::<WriterProbeFields>()
                        .map(|tag| (tag.command.clone(), tag.rpc.clone()))
                }))
                .unwrap_or_else(|| ("background".into(), "untagged".into()));
            eprintln!("LOCK_SAMPLE {} {} {} {} {}", if command.is_empty() { "background" } else { &command },
                rpc, fields.wait_ns, fields.hold_ns, fields.complete);
        }
    }
