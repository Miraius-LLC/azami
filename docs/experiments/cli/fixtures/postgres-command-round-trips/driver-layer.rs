    #[cfg(unix)]
    struct CensusDriver;

    #[cfg(unix)]
    #[derive(Default)]
    struct CensusFields {
        tag: String,
        pid: u64,
        sequence: u64,
        kind: u64,
    }

    #[cfg(unix)]
    impl tracing::field::Visit for CensusFields {
        fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            if field.name() == "census" { self.tag = value.to_owned(); }
        }
        fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
            match field.name() {
                "pid" => self.pid = value,
                "sequence" => self.sequence = value,
                "kind" => self.kind = value,
                _ => {}
            }
        }
    }

    #[cfg(unix)]
    impl<S> tracing_subscriber::Layer<S> for CensusDriver
    where S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a> {
        fn on_new_span(&self, attrs: &tracing::span::Attributes<'_>, id: &tracing::Id,
            context: tracing_subscriber::layer::Context<'_, S>) {
            if attrs.metadata().name() == "ledger_api" {
                let mut fields = CensusFields::default();
                attrs.record(&mut fields);
                if !fields.tag.is_empty() {
                    context.span(id).unwrap().extensions_mut().insert(fields);
                }
            }
        }
        fn on_event(&self, event: &tracing::Event<'_>, context: tracing_subscriber::layer::Context<'_, S>) {
            if event.metadata().target() == "census_driver" {
                let mut record = CensusFields::default();
                event.record(&mut record);
                if let Some(tag) = context.event_scope(event).and_then(|mut scope| scope.find_map(|span| {
                    span.extensions().get::<CensusFields>().map(|fields| fields.tag.clone())
                })) {
                    println!("CENSUS_DRIVER {tag} {} {} {}", record.pid, record.sequence, record.kind as u8 as char);
                }
            }
        }
    }
