use anyhow::Result;
use metrics::{counter, gauge, histogram, describe_counter, describe_gauge, describe_histogram};
use metrics_exporter_prometheus::{PrometheusBuilder, PrometheusHandle};
use std::sync::OnceLock;

static PROMETHEUS_HANDLE: OnceLock<PrometheusHandle> = OnceLock::new();

pub fn init() -> Result<()> {
    let handle = PrometheusBuilder::new()
        .install_recorder()?;
    
    PROMETHEUS_HANDLE.set(handle).ok();

    describe_counter!(
        "social_api_http_requests_total",
        "Total number of HTTP requests"
    );
    describe_histogram!(
        "social_api_http_request_duration_seconds",
        "HTTP request duration in seconds"
    );
    describe_counter!(
        "social_api_cache_operations_total",
        "Total number of cache operations"
    );
    describe_counter!(
        "social_api_external_calls_total",
        "Total number of external service calls"
    );
    describe_histogram!(
        "social_api_external_call_duration_seconds",
        "External service call duration in seconds"
    );
    describe_gauge!(
        "social_api_circuit_breaker_state",
        "Circuit breaker state (0=closed, 1=half-open, 2=open)"
    );
    describe_gauge!(
        "social_api_db_pool_connections",
        "Database connection pool state"
    );
    describe_gauge!(
        "social_api_sse_connections_active",
        "Number of active SSE connections"
    );
    describe_counter!(
        "social_api_likes_total",
        "Total number of like operations"
    );

    Ok(())
}

pub fn render() -> String {
    PROMETHEUS_HANDLE
        .get()
        .map(|h| h.render())
        .unwrap_or_default()
}

pub fn record_http_request(method: &str, path: &str, status: u16) {
    counter!(
        "social_api_http_requests_total",
        "method" => method.to_string(),
        "path" => path.to_string(),
        "status" => status.to_string()
    )
    .increment(1);
}

pub fn record_http_duration(method: &str, path: &str, duration_secs: f64) {
    histogram!(
        "social_api_http_request_duration_seconds",
        "method" => method.to_string(),
        "path" => path.to_string()
    )
    .record(duration_secs);
}

pub fn record_cache_operation(operation: &str, result: &str) {
    counter!(
        "social_api_cache_operations_total",
        "operation" => operation.to_string(),
        "result" => result.to_string()
    )
    .increment(1);
}

pub fn record_external_call(service: &str, method: &str, status: &str) {
    counter!(
        "social_api_external_calls_total",
        "service" => service.to_string(),
        "method" => method.to_string(),
        "status" => status.to_string()
    )
    .increment(1);
}

pub fn record_external_call_duration(service: &str, method: &str, duration_secs: f64) {
    histogram!(
        "social_api_external_call_duration_seconds",
        "service" => service.to_string(),
        "method" => method.to_string()
    )
    .record(duration_secs);
}

pub fn set_circuit_breaker_state(service: &str, state: u8) {
    gauge!(
        "social_api_circuit_breaker_state",
        "service" => service.to_string()
    )
    .set(state as f64);
}

pub fn set_db_pool_connections(state: &str, count: u32) {
    gauge!(
        "social_api_db_pool_connections",
        "state" => state.to_string()
    )
    .set(count as f64);
}

pub fn set_sse_connections(count: u64) {
    gauge!("social_api_sse_connections_active").set(count as f64);
}

pub fn record_like_operation(content_type: &str, operation: &str) {
    counter!(
        "social_api_likes_total",
        "content_type" => content_type.to_string(),
        "operation" => operation.to_string()
    )
    .increment(1);
}
