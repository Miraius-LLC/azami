#[derive(Clone)]
struct MeasuredConnector<C>(C);

impl<C> tower_service::Service<Uri> for MeasuredConnector<C>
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
        let probe = std::env::var_os("AZAMI_READ_PROBE").is_some();
        let kind = if target.scheme_str() == Some("https") { "tls" } else { "tcp" };
        let start = std::time::Instant::now();
        let connection = self.0.call(target);
        Box::pin(async move {
            let result = connection.await;
            if probe {
                eprintln!("PROFILE_CONNECTION {kind} {} {}", start.elapsed().as_nanos(), result.is_ok());
            }
            result
        })
    }
}
