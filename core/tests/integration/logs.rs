use std::sync::{Arc, LazyLock, Mutex};

use private_cloud_core::logging;
use serde_json::Value;

use crate::http::{send, unreachable_database};

const OWN_TARGET: &str = "private_cloud_core::test";

/// While only one subscriber exists, tracing asks the current thread whether an event is of interest and caches the
/// answer for all threads. A test without a log could then silence another test. A second subscriber prevents that.
static SECOND_SUBSCRIBER: LazyLock<tracing::Dispatch> =
    LazyLock::new(|| tracing::Dispatch::new(logging::subscriber(std::io::sink)));

#[derive(Clone, Default)]
pub struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for LogBuffer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl LogBuffer {
    /// Logs of the current thread go here until the guard is dropped.
    pub fn capture(&self) -> tracing::subscriber::DefaultGuard {
        LazyLock::force(&SECOND_SUBSCRIBER);
        let writer = self.clone();
        tracing::subscriber::set_default(logging::subscriber(move || writer.clone()))
    }

    pub fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

/// Removes the values that differ on every run, after checking that they are there.
fn stable_fields(line: &str) -> Value {
    let mut fields: Value = serde_json::from_str(line).unwrap();
    let object = fields.as_object_mut().unwrap();
    assert!(object.remove("timestamp").unwrap().is_string());
    object.remove("duration_ms");
    fields
}

#[test]
fn only_allowlisted_fields_are_written() {
    let log = LogBuffer::default();
    let guard = log.capture();
    let span = tracing::info_span!(target: OWN_TARGET, "span", name = "SECRET");
    let _entered = span.enter();
    tracing::info!(
        target: OWN_TARGET,
        method = "GET",
        path = "SECRET",
        query = "SECRET",
        headers = ?["SECRET"],
        user.name = %"SECRET",
        "request"
    );
    drop(guard);

    assert_eq!(
        stable_fields(&log.text()),
        serde_json::json!({"level": "INFO", "message": "request", "method": "GET"})
    );
}

#[test]
fn events_of_other_crates_are_dropped() {
    let log = LogBuffer::default();
    let _guard = log.capture();
    tracing::error!(target: "sqlx::query", "SECRET");
    assert_eq!(log.text(), "");
}

#[tokio::test]
async fn request_log_names_the_route_but_never_the_path_or_query() {
    let log = LogBuffer::default();
    let _guard = log.capture();
    send(unreachable_database(), "GET", "/SECRET?token=SECRET").await;
    send(unreachable_database(), "POST", "/status?token=SECRET").await;

    let text = log.text();
    let requests: Vec<Value> = text.lines().map(stable_fields).collect();
    let request = |method: &str, route: &str| {
        serde_json::json!({
            "level": "INFO", "message": "request", "method": method, "route": route, "status": 404
        })
    };
    assert_eq!(
        requests,
        [request("GET", "unknown"), request("POST", "/status")]
    );
}
