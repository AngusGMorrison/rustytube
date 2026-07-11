use axum::http::StatusCode;
use axum::Router;
use httpserver::{Config, Server};

async fn spawn_server(
    config: Config,
    router: Router,
) -> (std::net::SocketAddr, tokio::task::JoinHandle<Result<(), std::io::Error>>) {
    let server = Server::new(config, router).await.unwrap();
    let addr = server.local_addr().unwrap();
    let task = tokio::spawn(server.run());
    (addr, task)
}

// tracing-test's per-test writer doesn't reach tasks spawned inside axum/hyper.
// Instead we register a global subscriber once (via set_global_default) that
// writes to a process-wide Mutex buffer — every spawned task sees the same global
// dispatcher, so no events are missed.
//
// Tests in this binary run in parallel, so the buffer contains interleaved output
// from all concurrent tests. Each test must search for a value that is unique to
// that test run (e.g. a per-run UUID), never for a fixed string that another test
// could also produce.
mod subscriber {
    use std::io::Write;
    use std::sync::Mutex;
    use tracing_subscriber::fmt::MakeWriter;

    static BUFFER: Mutex<Vec<u8>> = Mutex::new(Vec::new());

    #[derive(Clone)]
    pub struct GlobalWriter;

    impl Write for GlobalWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            BUFFER.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> MakeWriter<'a> for GlobalWriter {
        type Writer = Self;

        fn make_writer(&'a self) -> Self::Writer {
            GlobalWriter
        }
    }

    pub fn init() {
        static INIT: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        INIT.get_or_init(|| {
            let _ = tracing_subscriber::fmt()
                .with_writer(GlobalWriter)
                .with_ansi(false)
                .with_env_filter(tracing_subscriber::EnvFilter::new("debug"))
                .try_init();
        });
    }

    pub fn captured() -> String {
        String::from_utf8_lossy(&BUFFER.lock().unwrap()).to_string()
    }
}

mod tracing_tests {
    use super::*;

    #[tokio::test]
    async fn requests_emit_span_containing_trace_id() {
        subscriber::init();

        let trace_id = uuid::Uuid::new_v4().to_string();

        let config = Config::builder().port(0).build();
        let (addr, task) = spawn_server(config, Router::new()).await;

        reqwest::Client::new()
            .get(format!("http://{addr}/health"))
            .header("trace-id", &trace_id)
            .send()
            .await
            .unwrap();

        task.abort();

        let logs = subscriber::captured();
        assert!(logs.contains(&trace_id), "logs:\n{logs}");
    }

    #[tokio::test]
    async fn logs_carry_the_request_uri() {
        subscriber::init();

        // Nothing else in the stack logs the raw request URI, so this string
        // showing up in the captured logs can only have come from TraceLayer's
        // span.
        let request_id = uuid::Uuid::new_v4().to_string();
        let config = Config::builder().port(0).build();
        let (addr, task) = spawn_server(config, Router::new()).await;

        reqwest::get(format!("http://{addr}/health?request={request_id}"))
            .await
            .unwrap();

        task.abort();

        let logs = subscriber::captured();
        assert!(logs.contains(&request_id), "logs:\n{logs}");
    }
}

mod health_tests {
    use super::*;

    #[tokio::test]
    async fn returns_200() {
        let config = Config::builder().port(0).build();
        let (addr, task) = spawn_server(config, Router::new()).await;

        let response = reqwest::get(format!("http://{addr}/health"))
            .await
            .unwrap();

        task.abort();

        assert_eq!(response.status(), reqwest::StatusCode::OK);
    }

    #[tokio::test]
    async fn rejects_non_get_methods() {
        let config = Config::builder().port(0).build();
        let (addr, task) = spawn_server(config, Router::new()).await;

        let response = reqwest::Client::new()
            .post(format!("http://{addr}/health"))
            .send()
            .await
            .unwrap();

        task.abort();

        assert_eq!(response.status(), reqwest::StatusCode::METHOD_NOT_ALLOWED);
    }
}

mod router_merge_tests {
    use super::*;
    use axum::routing::get;

    async fn custom() -> StatusCode {
        StatusCode::OK
    }

    #[tokio::test]
    async fn serves_routes_from_the_caller_supplied_router() {
        let config = Config::builder().port(0).build();
        let router = Router::new().route("/custom", get(custom));
        let (addr, task) = spawn_server(config, router).await;

        let response = reqwest::get(format!("http://{addr}/custom"))
            .await
            .unwrap();

        task.abort();

        assert_eq!(response.status(), reqwest::StatusCode::OK);
    }
}

mod body_limit_tests {
    use super::*;
    use axum::body::Bytes;
    use axum::routing::post;

    async fn upload(_body: Bytes) -> StatusCode {
        StatusCode::OK
    }

    #[tokio::test]
    async fn rejects_bodies_larger_than_the_configured_limit() {
        let config = Config::builder()
            .port(0)
            .request_body_size_limit_bytes(10)
            .build();
        let router = Router::new().route("/upload", post(upload));
        let (addr, task) = spawn_server(config, router).await;

        let response = reqwest::Client::new()
            .post(format!("http://{addr}/upload"))
            .body(vec![0u8; 11])
            .send()
            .await
            .unwrap();

        task.abort();

        assert_eq!(response.status(), reqwest::StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[tokio::test]
    async fn accepts_bodies_within_the_configured_limit() {
        let config = Config::builder()
            .port(0)
            .request_body_size_limit_bytes(10)
            .build();
        let router = Router::new().route("/upload", post(upload));
        let (addr, task) = spawn_server(config, router).await;

        let response = reqwest::Client::new()
            .post(format!("http://{addr}/upload"))
            .body(vec![0u8; 10])
            .send()
            .await
            .unwrap();

        task.abort();

        assert_eq!(response.status(), reqwest::StatusCode::OK);
    }
}

mod read_timeout_tests {
    use super::*;
    use axum::body::Bytes;
    use axum::routing::post;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    async fn upload(_body: Bytes) -> StatusCode {
        StatusCode::OK
    }

    #[tokio::test]
    async fn returns_400_when_the_body_is_not_fully_received_in_time() {
        let config = Config::builder()
            .port(0)
            .read_timeout(Duration::from_millis(100))
            .build();
        let router = Router::new().route("/upload", post(upload));
        let (addr, task) = spawn_server(config, router).await;

        let mut stream = TcpStream::connect(addr).await.unwrap();
        // Declares a 20-byte body but only ever sends 5, and never closes the
        // gap — the server must give up waiting for the rest.
        let request = "POST /upload HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 20\r\nConnection: close\r\n\r\nhello";
        stream.write_all(request.as_bytes()).await.unwrap();

        let mut response = Vec::new();
        tokio::time::timeout(Duration::from_secs(1), stream.read_to_end(&mut response))
            .await
            .unwrap()
            .unwrap();

        task.abort();

        let response = String::from_utf8_lossy(&response);
        assert!(
            response.starts_with("HTTP/1.1 400"),
            "response:\n{response}"
        );
        assert!(
            response.contains("data was not received within the designated timeout"),
            "response:\n{response}"
        );
    }
}

mod write_timeout_tests {
    use super::*;
    use axum::routing::get;
    use std::time::Duration;

    async fn slow() -> StatusCode {
        tokio::time::sleep(Duration::from_secs(1)).await;
        StatusCode::OK
    }

    #[tokio::test]
    async fn returns_the_configured_status_when_the_handler_exceeds_the_write_timeout() {
        let config = Config::builder()
            .port(0)
            .write_timeout(Duration::from_millis(50))
            .build();
        let router = Router::new().route("/slow", get(slow));
        let (addr, task) = spawn_server(config, router).await;

        let response = reqwest::get(format!("http://{addr}/slow")).await.unwrap();

        task.abort();

        assert_eq!(response.status(), reqwest::StatusCode::REQUEST_TIMEOUT);
    }
}

mod panic_handling_tests {
    use super::*;
    use axum::routing::get;

    async fn boom() -> StatusCode {
        panic!("boom")
    }

    #[tokio::test]
    async fn returns_500_and_preserves_the_trace_id_header_when_a_handler_panics() {
        subscriber::init();

        let trace_id = uuid::Uuid::new_v4().to_string();
        let config = Config::builder().port(0).build();
        let router = Router::new().route("/boom", get(boom));
        let (addr, task) = spawn_server(config, router).await;

        let response = reqwest::Client::new()
            .get(format!("http://{addr}/boom"))
            .header("trace-id", &trace_id)
            .send()
            .await
            .unwrap();

        task.abort();

        assert_eq!(response.status(), reqwest::StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(
            response.headers().get("trace-id").unwrap(),
            trace_id.as_str(),
        );

        let logs = subscriber::captured();
        assert!(
            logs.contains("request handler panicked") && logs.contains(&trace_id),
            "logs:\n{logs}"
        );
    }
}
