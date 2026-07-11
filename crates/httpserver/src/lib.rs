use std::time::Duration;

use axum::{
    extract::Request,
    http::{HeaderName, HeaderValue, StatusCode},
    middleware::Next,
    response::IntoResponse,
    routing::get,
    Router,
};
use tokio::net::TcpListener;
use tower_http::{
    catch_panic::CatchPanicLayer,
    limit::RequestBodyLimitLayer,
    timeout::{RequestBodyTimeoutLayer, TimeoutLayer},
    trace::TraceLayer,
};
use tracing::Instrument;

pub struct Config {
    port: u16,
    read_timeout: Duration,
    write_timeout: Duration,
    shutdown_timeout: Duration,
    request_body_size_limit_bytes: usize,
}

impl Config {
    pub fn builder() -> ConfigBuilder {
        ConfigBuilder::default()
    }
}

pub struct ConfigBuilder {
    port: u16,
    read_timeout: Duration,
    write_timeout: Duration,
    shutdown_timeout: Duration,
    request_body_size_limit_bytes: usize,
}

impl Default for ConfigBuilder {
    fn default() -> Self {
        Self {
            port: Self::DEFAULT_PORT,
            read_timeout: Self::DEFAULT_READ_TIMEOUT,
            write_timeout: Self::DEFAULT_WRITE_TIMEOUT,
            shutdown_timeout: Self::DEFAULT_SHUTDOWN_TIMEOUT,
            request_body_size_limit_bytes: Self::DEFAULT_REQUEST_BODY_SIZE_LIMIT_BYTES,
        }
    }
}

impl ConfigBuilder {
    pub const DEFAULT_PORT: u16 = 8080;
    pub const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(30);
    pub const DEFAULT_WRITE_TIMEOUT: Duration = Duration::from_secs(30);
    pub const DEFAULT_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(30);
    pub const DEFAULT_REQUEST_BODY_SIZE_LIMIT_BYTES: usize = 2 * 1024 * 1024;

    pub fn port(mut self, port: u16) -> Self {
        self.port = port;
        self
    }

    pub fn read_timeout(mut self, timeout: Duration) -> Self {
        self.read_timeout = timeout;
        self
    }

    pub fn write_timeout(mut self, timeout: Duration) -> Self {
        self.write_timeout = timeout;
        self
    }

    pub fn shutdown_timeout(mut self, timeout: Duration) -> Self {
        self.shutdown_timeout = timeout;
        self
    }

    pub fn request_body_size_limit_bytes(mut self, limit: usize) -> Self {
        self.request_body_size_limit_bytes = limit;
        self
    }

    pub fn build(self) -> Config {
        Config {
            port: self.port,
            read_timeout: self.read_timeout,
            write_timeout: self.write_timeout,
            shutdown_timeout: self.shutdown_timeout,
            request_body_size_limit_bytes: self.request_body_size_limit_bytes,
        }
    }
}

pub struct Server {
    listener: TcpListener,
    router: Router,
    shutdown_timeout: Duration,
}

impl Server {
    pub fn local_addr(&self) -> Result<std::net::SocketAddr, std::io::Error> {
        self.listener.local_addr()
    }

    pub async fn new(config: Config, router: Router) -> Result<Self, std::io::Error> {
        let listener = TcpListener::bind(format!("0.0.0.0:{}", config.port)).await?;
        Ok(Self {
            listener,
            router: Router::new()
                .route("/health", get(health))
                .merge(router)
                .layer(RequestBodyLimitLayer::new(config.request_body_size_limit_bytes))
                .layer(RequestBodyTimeoutLayer::new(config.read_timeout))
                .layer(TimeoutLayer::with_status_code(
                    StatusCode::REQUEST_TIMEOUT,
                    config.write_timeout,
                ))
                .layer(CatchPanicLayer::custom(handle_panic))
                .layer(TraceLayer::new_for_http())
                .layer(axum::middleware::from_fn(trace_id)),
            shutdown_timeout: config.shutdown_timeout,
        })
    }

    pub async fn run(self) -> Result<(), std::io::Error> {
        self.run_until(shutdown_signal()).await
    }

    async fn run_until(
        self,
        shutdown: impl std::future::Future<Output = ()> + Send + 'static,
    ) -> Result<(), std::io::Error> {
        let addr = self.listener.local_addr()?;
        tracing::info!(%addr, "serving requests");

        let shutdown_timeout = self.shutdown_timeout;
        let (drain_tx, drain_rx) = tokio::sync::oneshot::channel::<()>();

        let serve = axum::serve(self.listener, self.router)
            .with_graceful_shutdown(async move {
                shutdown.await;
                tracing::info!("draining connections");
                let _ = drain_tx.send(());
            });

        tokio::select! {
            result = serve => result?,
            _ = async {
                let _ = drain_rx.await;
                tokio::time::sleep(shutdown_timeout).await;
                tracing::warn!("shutdown drain timeout exceeded, forcing close");
            } => {}
        }

        tracing::info!("server shutdown complete");
        Ok(())
    }
}

static TRACE_ID_HEADER: HeaderName = HeaderName::from_static("trace-id");

async fn trace_id(req: Request, next: Next) -> axum::response::Response {
    let trace_id = req
        .headers()
        .get(&TRACE_ID_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(String::from)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

    let span = tracing::info_span!("request", trace_id = %trace_id);

    let mut response = next.run(req).instrument(span).await;

    response.headers_mut().insert(
        TRACE_ID_HEADER.clone(),
        HeaderValue::try_from(trace_id).expect("trace ID is always a valid header value"),
    );

    response
}

fn handle_panic(err: Box<dyn std::any::Any + Send + 'static>) -> axum::response::Response {
    let message = err
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| err.downcast_ref::<&str>().copied())
        .unwrap_or("unknown panic payload");

    tracing::error!(%message, "request handler panicked");

    StatusCode::INTERNAL_SERVER_ERROR.into_response()
}

async fn health() -> StatusCode {
    StatusCode::OK
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install CTRL+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => tracing::info!("received SIGINT"),
        _ = terminate => tracing::info!("received SIGTERM"),
    }
}

#[cfg(test)]
mod config_builder_tests {
    use super::*;

    mod port_tests {
        use super::*;

        #[test]
        fn uses_the_default_when_no_value_supplied() {
            let config = Config::builder().build();
            assert_eq!(config.port, ConfigBuilder::DEFAULT_PORT);
        }

        #[test]
        fn sets_the_port() {
            let config = Config::builder().port(9090).build();
            assert_eq!(config.port, 9090);
        }
    }

    mod read_timeout_tests {
        use super::*;

        #[test]
        fn uses_the_default_when_no_value_supplied() {
            let config = Config::builder().build();
            assert_eq!(config.read_timeout, ConfigBuilder::DEFAULT_READ_TIMEOUT);
        }

        #[test]
        fn sets_the_read_timeout() {
            let timeout = Duration::from_secs(10);
            let config = Config::builder().read_timeout(timeout).build();
            assert_eq!(config.read_timeout, timeout);
        }
    }

    mod write_timeout_tests {
        use super::*;

        #[test]
        fn uses_the_default_when_no_value_supplied() {
            let config = Config::builder().build();
            assert_eq!(config.write_timeout, ConfigBuilder::DEFAULT_WRITE_TIMEOUT);
        }

        #[test]
        fn sets_the_write_timeout() {
            let timeout = Duration::from_secs(10);
            let config = Config::builder().write_timeout(timeout).build();
            assert_eq!(config.write_timeout, timeout);
        }
    }

    mod shutdown_timeout_tests {
        use super::*;

        #[test]
        fn uses_the_default_when_no_value_supplied() {
            let config = Config::builder().build();
            assert_eq!(config.shutdown_timeout, ConfigBuilder::DEFAULT_SHUTDOWN_TIMEOUT);
        }

        #[test]
        fn sets_the_shutdown_timeout() {
            let timeout = Duration::from_secs(60);
            let config = Config::builder().shutdown_timeout(timeout).build();
            assert_eq!(config.shutdown_timeout, timeout);
        }
    }

    mod request_body_size_limit_bytes_tests {
        use super::*;

        #[test]
        fn uses_the_default_when_no_value_supplied() {
            let config = Config::builder().build();
            assert_eq!(config.request_body_size_limit_bytes, ConfigBuilder::DEFAULT_REQUEST_BODY_SIZE_LIMIT_BYTES);
        }

        #[test]
        fn sets_the_request_body_size_limit_bytes() {
            let limit = 1024;
            let config = Config::builder().request_body_size_limit_bytes(limit).build();
            assert_eq!(config.request_body_size_limit_bytes, limit);
        }
    }
}

#[cfg(test)]
mod handle_panic_tests {
    use super::*;

    mod string_payload_tests {
        use super::*;

        #[test]
        fn returns_500() {
            let response = handle_panic(Box::new(String::from("boom")));
            assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        }
    }

    mod str_payload_tests {
        use super::*;

        #[test]
        fn returns_500() {
            let response = handle_panic(Box::new("boom"));
            assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        }
    }

    mod unknown_payload_tests {
        use super::*;

        #[test]
        fn returns_500() {
            let response = handle_panic(Box::new(42u32));
            assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        }
    }
}

#[cfg(test)]
mod trace_id_tests {
    use super::*;
    use axum::body::Body;
    use tower::ServiceExt;

    fn app() -> Router {
        Router::new()
            .route("/", get(|| async { StatusCode::OK }))
            .layer(axum::middleware::from_fn(trace_id))
    }

    #[tokio::test]
    async fn assigns_a_uuid_when_no_trace_id_header_is_present() {
        let response = app()
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .unwrap();

        let value = response.headers().get(&TRACE_ID_HEADER).unwrap();
        uuid::Uuid::parse_str(value.to_str().unwrap())
            .expect("trace ID should be a valid UUID");
    }

    #[tokio::test]
    async fn adopts_the_header_value_when_a_trace_id_header_is_present() {
        let response = app()
            .oneshot(
                Request::builder()
                    .uri("/")
                    .header(&TRACE_ID_HEADER, "my-trace-id")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(
            response.headers().get(&TRACE_ID_HEADER).unwrap(),
            "my-trace-id",
        );
    }
}

#[cfg(test)]
mod local_addr_tests {
    use super::*;

    #[tokio::test]
    async fn reports_the_actual_bound_port_when_configured_with_port_zero() {
        let config = Config::builder().port(0).build();
        let server = Server::new(config, Router::new()).await.unwrap();

        assert_ne!(server.local_addr().unwrap().port(), 0);
    }
}

#[cfg(test)]
mod run_until_tests {
    use super::*;

    async fn slow() -> StatusCode {
        tokio::time::sleep(Duration::from_millis(200)).await;
        StatusCode::OK
    }

    async fn hangs() -> StatusCode {
        std::future::pending::<()>().await;
        StatusCode::OK
    }

    #[tokio::test]
    async fn waits_for_an_in_flight_request_to_complete_before_returning() {
        let config = Config::builder()
            .port(0)
            .shutdown_timeout(Duration::from_secs(5))
            .build();
        let router = Router::new().route("/slow", get(slow));
        let server = Server::new(config, router).await.unwrap();
        let addr = server.local_addr().unwrap();

        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        let run_task = tokio::spawn(server.run_until(async move {
            let _ = shutdown_rx.await;
        }));

        let request_task =
            tokio::spawn(async move { reqwest::get(format!("http://{addr}/slow")).await });

        // Give the request time to reach the handler before shutdown begins.
        tokio::time::sleep(Duration::from_millis(20)).await;
        let _ = shutdown_tx.send(());

        let response = request_task.await.unwrap().unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::OK);

        run_task.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn forces_the_connection_closed_after_the_shutdown_timeout_elapses() {
        let shutdown_timeout = Duration::from_millis(100);
        let config = Config::builder()
            .port(0)
            .shutdown_timeout(shutdown_timeout)
            .build();
        let router = Router::new().route("/hangs", get(hangs));
        let server = Server::new(config, router).await.unwrap();
        let addr = server.local_addr().unwrap();

        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        let run_task = tokio::spawn(server.run_until(async move {
            let _ = shutdown_rx.await;
        }));

        // Start a request that never completes on its own, so the only way
        // `run_until` can return is via the forced-close path.
        let _request_task =
            tokio::spawn(async move { reqwest::get(format!("http://{addr}/hangs")).await });

        // Give the request time to reach the handler before shutdown begins.
        tokio::time::sleep(Duration::from_millis(20)).await;

        let start = std::time::Instant::now();
        let _ = shutdown_tx.send(());

        run_task.await.unwrap().unwrap();

        let elapsed = start.elapsed();
        assert!(
            elapsed >= shutdown_timeout,
            "run_until returned before the drain timeout elapsed: {elapsed:?}"
        );
        assert!(
            elapsed < shutdown_timeout * 5,
            "run_until took much longer than the configured drain timeout: {elapsed:?}"
        );
    }
}
