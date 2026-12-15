    #[cfg(unix)]
    #[test]
    fn census_inventory() {
        fn emit(command: &clap::Command, prefix: &str) {
            let path = if prefix.is_empty() {
                command.get_name().to_owned()
            } else {
                format!("{prefix} {}", command.get_name())
            };
            if command.has_subcommands() {
                for child in command.get_subcommands() {
                    emit(child, &path);
                }
            } else {
                println!("INVENTORY {} {}", command.is_hide_set(), path);
            }
        }
        emit(&azami_cli::command_definition(), "");
    }

    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires the disposable PostgreSQL census fixture"]
    async fn census_probe() {
        use tracing_subscriber::prelude::*;
        let url = azami_storage::test_postgres_url("AZAMI_TEST_POSTGRES_ROUND_TRIPS_URL").unwrap();
        let _scope = tracing::subscriber::set_default(tracing_subscriber::registry().with(CensusLayer));
        member_report_contract(ServerFixture::with_database_url("census", Some(&url)), Addition::Vacant, None).await;
    }

    #[cfg(unix)]
    struct CensusLayer;

    #[cfg(unix)]
    #[derive(Default)]
    struct CensusFields {
        sample: String,
        sql: String,
        rows: u64,
    }

    #[cfg(unix)]
    impl tracing::field::Visit for CensusFields {
        fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            match field.name() {
                "census_sample" => self.sample = value.to_owned(),
                "summary" => self.sql = value.split_ascii_whitespace().next().unwrap_or("other").to_owned(),
                _ => {}
            }
        }
        fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
            if field.name() == "rows" { self.rows = value; }
        }
    }

    #[cfg(unix)]
    impl<S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>> tracing_subscriber::Layer<S> for CensusLayer {
        fn on_new_span(&self, attributes: &tracing::span::Attributes<'_>, id: &tracing::Id, context: tracing_subscriber::layer::Context<'_, S>) {
            if attributes.metadata().name() == "ledger_api" {
                let mut fields = CensusFields::default();
                attributes.record(&mut fields);
                if !fields.sample.is_empty() {
                    context.span(id).unwrap().extensions_mut().insert(fields);
                }
            }
        }

        fn on_event(&self, event: &tracing::Event<'_>, context: tracing_subscriber::layer::Context<'_, S>) {
            let target = event.metadata().target();
            if !["sqlx::query", "census_history", "census_lock"].contains(&target) { return; }
            let sample = context.event_scope(event).and_then(|mut scope| scope.find_map(|span| {
                span.extensions().get::<CensusFields>().map(|fields| fields.sample.clone())
            }));
            if let Some(sample) = sample {
                let mut fields = CensusFields::default();
                event.record(&mut fields);
                let sql = if fields.sql.is_empty() { "-" } else { &fields.sql };
                eprintln!("SERVER {sample} {target} {sql} {}", fields.rows);
            }
        }
    }
