use std::{
    fmt::{self, Write as _},
    sync::Arc,
};

use axum::{
    Router,
    extract::{Request, State},
    http::{Method, StatusCode, header},
    middleware::{self, Next},
    response::Response,
    routing::get,
};
use prometheus_client::{
    encoding::{EncodeLabelSet, EncodeLabelValue, LabelValueEncoder, text},
    metrics::{counter::Counter, family::Family},
    registry::Registry,
};

#[derive(Clone, Debug, Hash, PartialEq, Eq, EncodeLabelSet)]
struct ReadinessLabels {
    outcome: ReadinessOutcome,
}

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
enum ReadinessOutcome {
    Ready,
    Unavailable,
}

impl EncodeLabelValue for ReadinessOutcome {
    fn encode(&self, encoder: &mut LabelValueEncoder<'_>) -> fmt::Result {
        encoder.write_str(match self {
            Self::Ready => "ready",
            Self::Unavailable => "unavailable",
        })
    }
}

struct ProbeCounters {
    ready: Counter,
    unavailable: Counter,
}

impl ProbeCounters {
    fn register(registry: &mut Registry, name: &str, description: &str) -> Self {
        let family = Family::<ReadinessLabels, Counter>::default();
        let ready = family.get_or_create_owned(&ReadinessLabels {
            outcome: ReadinessOutcome::Ready,
        });
        let unavailable = family.get_or_create_owned(&ReadinessLabels {
            outcome: ReadinessOutcome::Unavailable,
        });
        registry.register(name, description, family);
        Self { ready, unavailable }
    }

    fn record(&self, ready: bool) {
        let counter = if ready {
            &self.ready
        } else {
            &self.unavailable
        };
        counter.inc();
    }
}

pub(super) struct Metrics {
    registry: Registry,
    readiness: ProbeCounters,
    ledger: ProbeCounters,
}

impl Metrics {
    pub(super) fn new() -> Self {
        let mut registry = Registry::with_prefix("azami");
        let readiness = ProbeCounters::register(
            &mut registry,
            "server_readiness_checks",
            "Completed HTTP GET readiness checks by outcome",
        );
        let ledger = ProbeCounters::register(
            &mut registry,
            "server_ledger_checks",
            "Completed ledger reachability checks by outcome",
        );
        Self {
            registry,
            readiness,
            ledger,
        }
    }

    pub(super) fn record_ledger_check(&self, reachable: bool) {
        self.ledger.record(reachable);
    }
}

pub(super) fn with_metrics(probes: Router, metrics: Arc<Metrics>) -> Router {
    probes
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(&metrics),
            observe_readiness,
        ))
        .merge(
            Router::new()
                .route("/metrics", get(scrape))
                .with_state(metrics),
        )
}

async fn observe_readiness(
    State(metrics): State<Arc<Metrics>>,
    request: Request,
    next: Next,
) -> Response {
    let is_readiness_check = request.method() == Method::GET && request.uri().path() == "/readyz";
    let response = next.run(request).await;
    if is_readiness_check {
        metrics.readiness.record(response.status().is_success());
    }
    response
}

async fn scrape(
    State(metrics): State<Arc<Metrics>>,
) -> Result<([(header::HeaderName, &'static str); 1], String), StatusCode> {
    let mut body = String::new();
    text::encode(&mut body, &metrics.registry).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((
        [(
            header::CONTENT_TYPE,
            "application/openmetrics-text; version=1.0.0; charset=utf-8",
        )],
        body,
    ))
}
