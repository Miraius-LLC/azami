#[derive(Clone, Default)]
struct CloseSql(std::sync::Arc<std::sync::Mutex<(usize, usize)>>);

#[derive(Default)]
struct CloseFields {
    tagged: bool,
    statement: bool,
    notice_lookup: bool,
}

impl tracing::field::Visit for CloseFields {
    fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}

    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        if field.name() == "close_measurement" {
            self.tagged = value;
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        match field.name() {
            "summary" => self.statement = true,
            "db.statement" => {
                self.notice_lookup = value.contains("d.started_ms IS NOT NULL")
                    && value.contains("FROM azami_direct_deliveries d JOIN azami_messages m");
            }
            _ => (),
        }
    }
}

struct CloseRpc;

impl<S> tracing_subscriber::Layer<S> for CloseSql
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
{
    fn on_new_span(
        &self,
        attrs: &tracing::span::Attributes<'_>,
        id: &tracing::Id,
        context: tracing_subscriber::layer::Context<'_, S>,
    ) {
        if attrs.metadata().name() == "ledger_api" {
            let mut fields = CloseFields::default();
            attrs.record(&mut fields);
            if fields.tagged {
                context.span(id).unwrap().extensions_mut().insert(CloseRpc);
            }
        }
    }

    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        context: tracing_subscriber::layer::Context<'_, S>,
    ) {
        if event.metadata().target() != "sqlx::query"
            || !context.event_scope(event).is_some_and(|mut scope| {
                scope.any(|span| span.extensions().get::<CloseRpc>().is_some())
            })
        {
            return;
        }
        let mut fields = CloseFields::default();
        event.record(&mut fields);
        let mut counts = self.0.lock().unwrap();
        counts.0 += usize::from(fields.statement);
        counts.1 += usize::from(fields.notice_lookup);
    }
}

#[tokio::test]
#[ignore = "measurement-only fixture"]
async fn postgres_team_close_receipt_signal_trial() {
    use tracing_subscriber::prelude::*;
    let counts = CloseSql::default();
    tracing_subscriber::registry().with(counts.clone()).init();
    for round in 0..5 {
        let database = azami_storage::PostgresDatabase::create().await.unwrap();
        Fixture::with_renderers(database.url(), None, Some(|_, _| Some("Advance".into())))
            .await
            .run(async |fixture| {
                for handoff in [
                    ClosureHandoff::Receipt,
                    ClosureHandoff::Unconfirmed,
                    ClosureHandoff::Disconnect,
                ] {
                    let elapsed = close_with_handoff(fixture, handoff, round).await;
                    let (exchanges, status_reads) = std::mem::take(&mut *counts.0.lock().unwrap());
                    assert!(exchanges > 0 && status_reads > 0);
                    println!(
                        "SAMPLE\t{handoff:?}\t{round}\t{:.3}\t{exchanges}\t{status_reads}",
                        elapsed.as_secs_f64() * 1_000.0
                    );
                }
            })
            .await;
    }
}
