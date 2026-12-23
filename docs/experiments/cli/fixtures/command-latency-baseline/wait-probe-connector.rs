#[derive(Clone)]
struct WaitProbeConnector<C>(C);

fn wait_probe_epoch_ns() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

impl<C> tower_service::Service<Uri> for WaitProbeConnector<C>
where
    C: tower_service::Service<Uri>,
    C::Future: Send + 'static,
{
    type Response = C::Response;
    type Error = C::Error;
    type Future = BoxFuture<'static, Result<C::Response, C::Error>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.0.poll_ready(cx)
    }

    fn call(&mut self, target: Uri) -> Self::Future {
        let probe = std::env::var_os("AZAMI_WAIT_PHASE_PROBE").is_some();
        let start = wait_probe_epoch_ns();
        let connection = self.0.call(target);
        Box::pin(async move {
            let result = connection.await;
            if probe {
                eprintln!(
                    "WAIT_PHASE connection {} {} {}",
                    start,
                    wait_probe_epoch_ns(),
                    u8::from(result.is_ok())
                );
            }
            result
        })
    }
}

impl Drop for ObservedBody {
    fn drop(&mut self) {
        if let Some((method, start)) = &self.wait_probe {
            eprintln!("WAIT_PHASE rpc {method} {start} {}", wait_probe_epoch_ns());
        }
    }
}
