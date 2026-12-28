async fn run_cold_round(url: &str, backend: &str, route: &str) {
    let _storage = seed_sweep(url, backend, "spread").await;
    let (test_url, relay) = if route == "relay" {
        let (proxied, relay) = delayed_relay(url).await;
        (proxied, Some(relay))
    } else {
        (url.to_owned(), None)
    };
    let mut workers = [
        Worker::start(Path::new(&variable("TRIAL_BASELINE_WORKER")), &test_url),
        Worker::start(Path::new(&variable("TRIAL_SHARED_WORKER")), &test_url),
        Worker::start(&std::env::current_exe().unwrap(), &test_url),
    ];
    let mut comparison = None;
    for (arm, worker) in workers.iter_mut().enumerate() {
        let result = worker.request("sweep", "deferred", 0);
        assert_eq!(result["weight_before"], serde_json::json!([0, 0]));
        println!("cold-round,{backend},{route},{arm},{result}");
        let digest = result["cursor_digest"].clone();
        if let Some(expected) = &comparison {
            assert_eq!(&digest, expected);
        } else {
            comparison = Some(digest);
        }
    }
    for worker in &mut workers {
        worker.finish();
    }
    if let Some(relay) = relay {
        relay.abort();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "manual cold start full deferred sweep comparison"]
async fn shared_cold_round() {
    let backend = variable("TRIAL_BACKEND");
    let route = variable("TRIAL_ROUTE");
    experiment_database!(
        backend,
        database,
        run_cold_round(database.url(), &backend, &route)
    );
}
