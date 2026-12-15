    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires a dedicated disposable PostgreSQL database"]
    async fn idle_history_probe() {
        use tracing_subscriber::prelude::*;
        let url = azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL").unwrap();
        let _scope = tracing::subscriber::set_default(tracing_subscriber::registry().with(IdleLayer));
        member_report_contract(ServerFixture::with_database_url("idle-history", Some(&url)), Addition::Vacant, None).await;
    }

    #[cfg(unix)]
    static IDLE_MEASURING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    #[cfg(unix)]
    struct IdleLayer;

    #[cfg(unix)]
    #[derive(Default)]
    struct IdleFields {
        label: String,
        sql: String,
        rows: u64,
        bytes: u64,
        cpu: u64,
    }

    #[cfg(unix)]
    impl tracing::field::Visit for IdleFields {
        fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            match field.name() {
                "probe_loop" => self.label = value.into(),
                "summary" => self.sql = value.split_ascii_whitespace().next().unwrap_or("other").into(),
                _ => {}
            }
        }
        fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
            match field.name() {
                "rows" | "rows_returned" => self.rows = value,
                "data_bytes" => self.bytes = value,
                "cpu_ns" => self.cpu = value,
                _ => {}
            }
        }
    }

    #[cfg(unix)]
    impl<S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>> tracing_subscriber::Layer<S> for IdleLayer {
        fn on_new_span(&self, attrs: &tracing::span::Attributes<'_>, id: &tracing::Id, ctx: tracing_subscriber::layer::Context<'_, S>) {
            if attrs.metadata().name() == "idle_loop" {
                let mut fields = IdleFields::default();
                attrs.record(&mut fields);
                ctx.span(id).unwrap().extensions_mut().insert(fields);
            }
        }

        fn on_event(&self, event: &tracing::Event<'_>, ctx: tracing_subscriber::layer::Context<'_, S>) {
            if !IDLE_MEASURING.load(std::sync::atomic::Ordering::Relaxed) { return; }
            let target = event.metadata().target();
            if !["sqlx::query", "idle_history", "idle_cpu"].contains(&target) { return; }
            let mut fields = IdleFields::default();
            event.record(&mut fields);
            let label = ctx.event_scope(event).and_then(|mut scope| scope.find_map(|span| {
                span.extensions().get::<IdleFields>().map(|fields| fields.label.clone())
            })).unwrap_or_else(|| "unattributed".into());
            match target {
                "sqlx::query" => eprintln!("IDLE_SQL {label} {} {}", if fields.sql.is_empty() { "other" } else { &fields.sql }, fields.rows),
                "idle_history" => eprintln!("IDLE_HISTORY {label} {} {}", fields.rows, fields.bytes),
                "idle_cpu" => eprintln!("IDLE_CPU {label} {}", fields.cpu),
                _ => unreachable!(),
            }
        }
    }
