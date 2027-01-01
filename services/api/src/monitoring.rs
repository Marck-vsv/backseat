//! Numbers for Prometheus. No label ever carries an address, a room code, a name or an id.

use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{MatchedPath, Request};
use axum::http::header;
use axum::middleware::Next;
use axum::response::Response;
use axum::routing::get;
use backseat_api_types::Client;
use metrics::{counter, gauge, histogram};
use metrics_exporter_prometheus::{Matcher, PrometheusBuilder, PrometheusHandle};
use tokio::net::TcpListener;

const ROOMS: &str = "backseat_rooms_open";
const PARTICIPANTS: &str = "backseat_participants";
const STREAMS: &str = "backseat_streams_active";
const JOINS: &str = "backseat_joins_total";
const JOIN_FAILURES: &str = "backseat_join_failures_total";
const REQUESTS: &str = "backseat_http_requests_total";
const DURATION: &str = "backseat_http_request_duration_seconds";

const BUCKETS: [f64; 11] = [
    0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5,
];
const UPKEEP_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
pub(crate) enum Refusal {
    WrongCode,
    RateLimited,
}

/// Only once per process, and before [`crate::serve`], which counts the rooms already open.
pub fn install() -> Result<PrometheusHandle, String> {
    let handle = builder().install_recorder().map_err(|e| e.to_string())?;
    start_from_zero();
    Ok(handle)
}

fn builder() -> PrometheusBuilder {
    // Without buckets it would be a summary, which cannot be aggregated.
    PrometheusBuilder::new()
        .set_buckets_for_metric(Matcher::Full(DURATION.into()), &BUCKETS)
        .expect("there are buckets")
}

/// Prometheus misses the first increment of a series that did not exist before it.
fn start_from_zero() {
    gauge!(ROOMS).set(0);
    for client in [Client::App, Client::Browser] {
        gauge!(PARTICIPANTS, "client" => name(client)).set(0);
        counter!(JOINS, "client" => name(client)).absolute(0);
    }
    for refusal in [Refusal::WrongCode, Refusal::RateLimited] {
        counter!(JOIN_FAILURES, "reason" => reason(refusal)).absolute(0);
    }
}

pub async fn serve(listener: TcpListener, handle: PrometheusHandle) -> Result<(), String> {
    let renderer = handle.clone();
    let render = async move || {
        let kind = "text/plain; version=0.0.4; charset=utf-8";
        ([(header::CONTENT_TYPE, kind)], renderer.render())
    };
    let router = Router::new().route("/metrics", get(render));
    let upkeep = async {
        let mut interval = tokio::time::interval(UPKEEP_INTERVAL);
        loop {
            interval.tick().await;
            handle.run_upkeep();
        }
    };
    tokio::select! {
        result = axum::serve(listener, router) => result.map_err(|e| e.to_string()),
        () = upkeep => Ok(()),
    }
}

pub(crate) async fn measure(request: Request, next: Next) -> Response {
    let route = request.extensions().get::<MatchedPath>();
    // Never the path itself: it may have anything in it.
    let route = route.map_or("unmatched".into(), |route| route.as_str().to_owned());
    let start = Instant::now();
    let response = next.run(request).await;
    histogram!(DURATION, "route" => route.clone()).record(start.elapsed());
    let status = response.status().as_str().to_owned();
    counter!(REQUESTS, "route" => route, "status" => status).increment(1);
    response
}

pub(crate) fn room_opened() {
    gauge!(ROOMS).increment(1);
}

pub(crate) fn rooms_closed(count: usize) {
    gauge!(ROOMS).decrement(count as f64);
}

pub(crate) fn joined(client: Client) {
    gauge!(PARTICIPANTS, "client" => name(client)).increment(1);
    counter!(JOINS, "client" => name(client)).increment(1);
}

pub(crate) fn left(client: Client) {
    gauge!(PARTICIPANTS, "client" => name(client)).decrement(1);
}

pub(crate) fn refused(refusal: Refusal) {
    counter!(JOIN_FAILURES, "reason" => reason(refusal)).increment(1);
}

/// `None` when nobody knows, which the graph shows as a gap.
pub(crate) fn streams(count: Option<u32>) {
    gauge!(STREAMS).set(count.map_or(f64::NAN, f64::from));
}

fn name(client: Client) -> &'static str {
    match client {
        Client::App => "app",
        Client::Browser => "web",
    }
}

fn reason(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::WrongCode => "wrong_code",
        Refusal::RateLimited => "rate_limited",
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Runs `test` with its own numbers, and a way to read the lines of them.
    pub(crate) fn with_metrics(test: impl FnOnce(&dyn Fn(&str) -> String)) {
        let recorder = builder().build_recorder();
        let handle = recorder.handle();
        metrics::with_local_recorder(&recorder, || {
            start_from_zero();
            test(&|series| {
                let text = handle.render();
                let value = text
                    .lines()
                    .find_map(|line| line.strip_prefix(series)?.strip_prefix(' '));
                value
                    .unwrap_or_else(|| panic!("no {series} in\n{text}"))
                    .into()
            });
        });
    }

    #[test]
    fn everything_starts_from_zero() {
        with_metrics(|value| {
            for series in [
                "backseat_rooms_open",
                r#"backseat_participants{client="app"}"#,
                r#"backseat_participants{client="web"}"#,
                r#"backseat_joins_total{client="app"}"#,
                r#"backseat_joins_total{client="web"}"#,
                r#"backseat_join_failures_total{reason="wrong_code"}"#,
                r#"backseat_join_failures_total{reason="rate_limited"}"#,
            ] {
                assert_eq!(value(series), "0", "{series}");
            }
        });
    }

    #[test]
    fn an_unknown_number_of_streams_is_not_zero() {
        with_metrics(|value| {
            streams(Some(2));
            assert_eq!(value("backseat_streams_active"), "2");
            streams(None);
            assert_eq!(value("backseat_streams_active"), "NaN");
        });
    }
}
