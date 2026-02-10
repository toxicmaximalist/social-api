//! Middleware for logging and rate limiting

use axum::http::{Response, StatusCode};
use tower_http::trace::TraceLayer;

use crate::cache::CacheKeys;
use crate::AppState;

pub fn request_logging() -> TraceLayer<tower_http::classify::SharedClassifier<tower_http::classify::ServerErrorsAsFailures>> {
    TraceLayer::new_for_http()
}

pub fn rate_limiting(_state: AppState) -> tower::layer::util::Identity {
    // Rate limiting is handled per-endpoint in the handlers
    // This is a placeholder for potential global rate limiting
    tower::layer::util::Identity::new()
}

pub async fn check_write_rate_limit(
    state: &AppState,
    user_id: &str,
) -> Result<RateLimitInfo, StatusCode> {
    let key = CacheKeys::rate_limit_write(&crate::domain::UserId::new(user_id));
    let (allowed, remaining, reset_at) = state
        .cache
        .check_rate_limit(&key, state.config.rate_limit_write_per_minute, 60)
        .await;

    let info = RateLimitInfo {
        limit: state.config.rate_limit_write_per_minute,
        remaining,
        reset_at,
    };

    if allowed {
        Ok(info)
    } else {
        Err(StatusCode::TOO_MANY_REQUESTS)
    }
}

pub async fn check_read_rate_limit(
    state: &AppState,
    ip: &str,
) -> Result<RateLimitInfo, StatusCode> {
    let key = CacheKeys::rate_limit_read(ip);
    let (allowed, remaining, reset_at) = state
        .cache
        .check_rate_limit(&key, state.config.rate_limit_read_per_minute, 60)
        .await;

    let info = RateLimitInfo {
        limit: state.config.rate_limit_read_per_minute,
        remaining,
        reset_at,
    };

    if allowed {
        Ok(info)
    } else {
        Err(StatusCode::TOO_MANY_REQUESTS)
    }
}

#[derive(Debug, Clone)]
pub struct RateLimitInfo {
    pub limit: u32,
    pub remaining: u32,
    pub reset_at: u64,
}

impl RateLimitInfo {
    pub fn add_headers<B>(&self, response: &mut Response<B>) {
        let headers = response.headers_mut();
        headers.insert("X-RateLimit-Limit", self.limit.into());
        headers.insert("X-RateLimit-Remaining", self.remaining.into());
        headers.insert("X-RateLimit-Reset", self.reset_at.into());
    }
}
