    #[derive(Clone, Default)]
    struct RoundTripSql(std::sync::Arc<std::sync::Mutex<RoundTripSqlCounts>>);

    #[derive(Default)]
    struct RoundTripSqlCounts {
        statements: usize,
        begins: usize,
        completions: usize,
    }

    #[derive(Default)]
    struct RoundTripFields {
        tagged: bool,
        kind: String,
    }

    impl tracing::field::Visit for RoundTripFields {
        fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}

        fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
            if field.name() == "round_trip_fixture" {
                self.tagged = value;
            }
        }

        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            if field.name() == "summary" {
                self.kind = value.split_ascii_whitespace().next().unwrap_or_default().to_owned();
            }
        }
    }

    struct RoundTripRequest;

    impl<S> tracing_subscriber::Layer<S> for RoundTripSql
    where
        S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
    {
        fn on_new_span(
            &self, attrs: &tracing::span::Attributes<'_>, id: &tracing::Id,
            context: tracing_subscriber::layer::Context<'_, S>,
        ) {
            if attrs.metadata().name() == "ledger_api" {
                let mut fields = RoundTripFields::default();
                attrs.record(&mut fields);
                if fields.tagged {
                    context.span(id).unwrap().extensions_mut().insert(RoundTripRequest);
                }
            }
        }

        fn on_event(&self, event: &tracing::Event<'_>, context: tracing_subscriber::layer::Context<'_, S>) {
            if event.metadata().target() != "sqlx::query"
                || !context.event_scope(event).is_some_and(|mut scope| {
                    scope.any(|span| span.extensions().get::<RoundTripRequest>().is_some())
                })
            {
                return;
            }
            let mut fields = RoundTripFields::default();
            event.record(&mut fields);
            if fields.kind.is_empty() {
                return;
            }
            let mut counts = self.0.lock().unwrap();
            counts.statements += 1;
            match fields.kind.as_str() {
                "BEGIN" => counts.begins += 1,
                "COMMIT" | "ROLLBACK" => counts.completions += 1,
                _ => {}
            }
        }
    }
