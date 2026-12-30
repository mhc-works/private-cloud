//! JSON logs that write only allowlisted fields. Everything else is dropped, even if somebody passes it by mistake.
//! Events of other crates are dropped entirely, because their messages can contain content.

use std::fmt;

use serde_json::{Map, Value};
use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::{Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::{FormatTime, SystemTime};
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields, MakeWriter};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::registry::LookupSpan;

/// Fields that never carry content. `message` is always a fixed text.
const ALLOWED_FIELDS: [&str; 8] = [
    "message",
    "method",
    "route", // the pattern, never the path of the request
    "status",
    "duration_ms",
    "error_kind",      // fixed identifier, never the text of an error
    "source_location", // file and line of a panic
    "backup_target",   // `disk` or `s3`
];

pub fn subscriber<W>(writer: W) -> impl Subscriber + Send + Sync
where
    W: for<'writer> MakeWriter<'writer> + Send + Sync + 'static,
{
    let own_events = Targets::new().with_target(env!("CARGO_CRATE_NAME"), LevelFilter::INFO);
    tracing_subscriber::registry().with(
        tracing_subscriber::fmt::layer()
            .with_writer(writer)
            .log_internal_errors(false) // would print whole events to stderr
            .event_format(AllowlistedJson)
            .with_filter(own_events),
    )
}

struct AllowlistedJson;

impl<S, N> FormatEvent<S, N> for AllowlistedJson
where
    S: Subscriber + for<'span> LookupSpan<'span>,
    N: for<'writer> FormatFields<'writer> + 'static,
{
    fn format_event(
        &self,
        _context: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let mut timestamp = String::new();
        SystemTime.format_time(&mut Writer::new(&mut timestamp))?;

        let mut fields = AllowedFields(Map::new());
        event.record(&mut fields);
        let mut line = fields.0;
        line.insert("timestamp".into(), timestamp.into());
        line.insert("level".into(), event.metadata().level().as_str().into());
        writeln!(writer, "{}", Value::Object(line))
    }
}

struct AllowedFields(Map<String, Value>);

impl AllowedFields {
    fn insert(&mut self, field: &Field, value: impl Into<Value>) {
        if ALLOWED_FIELDS.contains(&field.name()) {
            self.0.insert(field.name().into(), value.into());
        }
    }
}

impl Visit for AllowedFields {
    fn record_u64(&mut self, field: &Field, value: u64) {
        self.insert(field, value);
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.insert(field, value);
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.insert(field, format!("{value:?}"));
    }
}
