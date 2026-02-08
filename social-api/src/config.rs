use anyhow::{Context, Result};
use std::env;

#[derive(Debug, Clone)]
pub struct Config {
    // Required
    pub database_url: String,
    pub redis_url: String,
    pub http_port: u16,
    pub content_api_post_url: String,
    pub content_api_bonus_hunter_url: String,
    pub content_api_top_picks_url: String,
    pub profile_api_url: String,

    // Optional with defaults
    pub log_level: String,
    pub rust_log: String,
    pub db_max_connections: u32,
    pub db_min_connections: u32,
    pub db_acquire_timeout_secs: u64,
    pub redis_pool_size: u32,
    pub rate_limit_write_per_minute: u32,
    pub rate_limit_read_per_minute: u32,
    pub cache_ttl_like_counts_secs: u64,
    pub cache_ttl_content_validation_secs: u64,
    pub cache_ttl_user_status_secs: u64,
    pub circuit_breaker_failure_threshold: u32,
    pub circuit_breaker_recovery_timeout_secs: u64,
    pub circuit_breaker_success_threshold: u32,
    pub shutdown_timeout_secs: u64,
    pub sse_heartbeat_interval_secs: u64,
    pub leaderboard_refresh_interval_secs: u64,
}

impl Config {
    pub fn from_env() -> Result<Self> {
        Ok(Self {
            // Required
            database_url: env::var("DATABASE_URL")
                .context("DATABASE_URL is required")?,
            redis_url: env::var("REDIS_URL")
                .context("REDIS_URL is required")?,
            http_port: env::var("HTTP_PORT")
                .context("HTTP_PORT is required")?
                .parse()
                .context("HTTP_PORT must be a valid port number")?,
            content_api_post_url: env::var("CONTENT_API_POST_URL")
                .context("CONTENT_API_POST_URL is required")?,
            content_api_bonus_hunter_url: env::var("CONTENT_API_BONUS_HUNTER_URL")
                .context("CONTENT_API_BONUS_HUNTER_URL is required")?,
            content_api_top_picks_url: env::var("CONTENT_API_TOP_PICKS_URL")
                .context("CONTENT_API_TOP_PICKS_URL is required")?,
            profile_api_url: env::var("PROFILE_API_URL")
                .context("PROFILE_API_URL is required")?,

            // optionals
            log_level: env::var("LOG_LEVEL").unwrap_or_else(|_| "info".to_string()),
            rust_log: env::var("RUST_LOG").unwrap_or_else(|_| "social_api=debug".to_string()),
            db_max_connections: env::var("DB_MAX_CONNECTIONS")
                .unwrap_or_else(|_| "20".to_string())
                .parse()
                .unwrap_or(20),
            db_min_connections: env::var("DB_MIN_CONNECTIONS")
                .unwrap_or_else(|_| "5".to_string())
                .parse()
                .unwrap_or(5),
            db_acquire_timeout_secs: env::var("DB_ACQUIRE_TIMEOUT_SECS")
                .unwrap_or_else(|_| "5".to_string())
                .parse()
                .unwrap_or(5),
            redis_pool_size: env::var("REDIS_POOL_SIZE")
                .unwrap_or_else(|_| "10".to_string())
                .parse()
                .unwrap_or(10),
            rate_limit_write_per_minute: env::var("RATE_LIMIT_WRITE_PER_MINUTE")
                .unwrap_or_else(|_| "30".to_string())
                .parse()
                .unwrap_or(30),
            rate_limit_read_per_minute: env::var("RATE_LIMIT_READ_PER_MINUTE")
                .unwrap_or_else(|_| "1000".to_string())
                .parse()
                .unwrap_or(1000),
            cache_ttl_like_counts_secs: env::var("CACHE_TTL_LIKE_COUNTS_SECS")
                .unwrap_or_else(|_| "300".to_string())
                .parse()
                .unwrap_or(300),
            cache_ttl_content_validation_secs: env::var("CACHE_TTL_CONTENT_VALIDATION_SECS")
                .unwrap_or_else(|_| "3600".to_string())
                .parse()
                .unwrap_or(3600),
            cache_ttl_user_status_secs: env::var("CACHE_TTL_USER_STATUS_SECS")
                .unwrap_or_else(|_| "60".to_string())
                .parse()
                .unwrap_or(60),
            circuit_breaker_failure_threshold: env::var("CIRCUIT_BREAKER_FAILURE_THRESHOLD")
                .unwrap_or_else(|_| "5".to_string())
                .parse()
                .unwrap_or(5),
            circuit_breaker_recovery_timeout_secs: env::var("CIRCUIT_BREAKER_RECOVERY_TIMEOUT_SECS")
                .unwrap_or_else(|_| "30".to_string())
                .parse()
                .unwrap_or(30),
            circuit_breaker_success_threshold: env::var("CIRCUIT_BREAKER_SUCCESS_THRESHOLD")
                .unwrap_or_else(|_| "3".to_string())
                .parse()
                .unwrap_or(3),
            shutdown_timeout_secs: env::var("SHUTDOWN_TIMEOUT_SECS")
                .unwrap_or_else(|_| "30".to_string())
                .parse()
                .unwrap_or(30),
            sse_heartbeat_interval_secs: env::var("SSE_HEARTBEAT_INTERVAL_SECS")
                .unwrap_or_else(|_| "15".to_string())
                .parse()
                .unwrap_or(15),
            leaderboard_refresh_interval_secs: env::var("LEADERBOARD_REFRESH_INTERVAL_SECS")
                .unwrap_or_else(|_| "60".to_string())
                .parse()
                .unwrap_or(60),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_missing_required() {
        env::remove_var("DATABASE_URL");
        
        let result = Config::from_env();
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("DATABASE_URL"));
    }
}
