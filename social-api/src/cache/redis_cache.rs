//! Redis cache implementation
//!
//! Provides caching for:
//! - Like counts (hot path)
//! - Content validation results
//! - Rate limit counters
//!
//! Handles Redis unavailability gracefully by falling back to database.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::Result;
use deadpool_redis::{Config as RedisConfig, Pool, Runtime, Connection};
use redis::AsyncCommands;
use tracing::{debug, error, warn, instrument};

use crate::config::Config;
use crate::domain::{ContentId, ContentType, UserId};
use crate::metrics;

use super::SingleflightGroup;

/// Cache keys
pub struct CacheKeys;

impl CacheKeys {
    pub fn like_count(content_type: ContentType, content_id: ContentId) -> String {
        format!("like:count:{}:{}", content_type, content_id)
    }

    pub fn content_valid(content_type: ContentType, content_id: ContentId) -> String {
        format!("content:valid:{}:{}", content_type, content_id)
    }

    pub fn rate_limit_write(user_id: &UserId) -> String {
        format!("rate:write:{}", user_id)
    }

    pub fn rate_limit_read(ip: &str) -> String {
        format!("rate:read:{}", ip)
    }

    pub fn leaderboard(content_type: Option<ContentType>, window: &str) -> String {
        match content_type {
            Some(ct) => format!("leaderboard:{}:{}", ct, window),
            None => format!("leaderboard:all:{}", window),
        }
    }
}

/// Redis cache service with connection pooling and fallback handling
pub struct CacheService {
    pool: Pool,
    config: Arc<Config>,
    available: AtomicBool,
    singleflight: SingleflightGroup<Option<i64>>,
}

impl CacheService {
    pub async fn new(config: &Config) -> Result<Self> {
        let cfg = RedisConfig::from_url(&config.redis_url);
        let pool = cfg.create_pool(Some(Runtime::Tokio1))?;

        // Test connection
        let available = match pool.get().await {
            Ok(_) => {
                debug!("Redis connection established");
                true
            }
            Err(e) => {
                warn!(error = %e, "Redis unavailable, starting in degraded mode");
                false
            }
        };

        Ok(Self {
            pool,
            config: Arc::new(config.clone()),
            available: AtomicBool::new(available),
            singleflight: SingleflightGroup::new(),
        })
    }

    /// Get a connection from the pool, returning None if unavailable
    async fn get_conn(&self) -> Option<Connection> {
        match self.pool.get().await {
            Ok(conn) => {
                if !self.available.load(Ordering::Relaxed) {
                    self.available.store(true, Ordering::Relaxed);
                    warn!("Redis connection restored");
                }
                Some(conn)
            }
            Err(e) => {
                if self.available.load(Ordering::Relaxed) {
                    self.available.store(false, Ordering::Relaxed);
                    warn!(error = %e, "Redis connection lost");
                }
                metrics::record_cache_operation("get", "error");
                None
            }
        }
    }

    /// Check if Redis is currently available
    pub fn is_available(&self) -> bool {
        self.available.load(Ordering::Relaxed)
    }

    /// Close the cache connection pool
    pub async fn close(&self) {
        self.pool.close();
    }

    // ==================== Like Count Caching ====================

    /// Get like count from cache
    #[instrument(skip(self), fields(content_type = %content_type, content_id = %content_id))]
    pub async fn get_like_count(
        &self,
        content_type: ContentType,
        content_id: ContentId,
    ) -> Option<i64> {
        let mut conn = self.get_conn().await?;
        let key = CacheKeys::like_count(content_type, content_id);
        
        match conn.get::<_, Option<i64>>(&key).await {
            Ok(Some(count)) => {
                metrics::record_cache_operation("get_like_count", "hit");
                debug!(count, "Cache hit for like count");
                Some(count)
            }
            Ok(None) => {
                metrics::record_cache_operation("get_like_count", "miss");
                debug!("Cache miss for like count");
                None
            }
            Err(e) => {
                error!(error = %e, "Failed to get like count from cache");
                metrics::record_cache_operation("get_like_count", "error");
                None
            }
        }
    }

    /// Set like count in cache
    #[instrument(skip(self), fields(content_type = %content_type, content_id = %content_id, count = count))]
    pub async fn set_like_count(
        &self,
        content_type: ContentType,
        content_id: ContentId,
        count: i64,
    ) {
        let Some(mut conn) = self.get_conn().await else {
            return;
        };
        
        let key = CacheKeys::like_count(content_type, content_id);
        let ttl = self.config.cache_ttl_like_counts_secs;

        if let Err(e) = conn
            .set_ex::<_, _, ()>(&key, count, ttl)
            .await
        {
            error!(error = %e, "Failed to set like count in cache");
            metrics::record_cache_operation("set_like_count", "error");
        } else {
            metrics::record_cache_operation("set_like_count", "success");
        }
    }

    /// Increment like count atomically in cache
    #[instrument(skip(self), fields(content_type = %content_type, content_id = %content_id))]
    pub async fn increment_like_count(
        &self,
        content_type: ContentType,
        content_id: ContentId,
    ) -> Option<i64> {
        let mut conn = self.get_conn().await?;
        let key = CacheKeys::like_count(content_type, content_id);

        match conn.incr::<_, _, i64>(&key, 1).await {
            Ok(count) => {
                // Refresh TTL
                let ttl = self.config.cache_ttl_like_counts_secs;
                let _ = conn.expire::<_, ()>(&key, ttl as i64).await;
                metrics::record_cache_operation("incr_like_count", "success");
                Some(count)
            }
            Err(e) => {
                error!(error = %e, "Failed to increment like count in cache");
                metrics::record_cache_operation("incr_like_count", "error");
                None
            }
        }
    }

    /// Decrement like count atomically in cache
    #[instrument(skip(self), fields(content_type = %content_type, content_id = %content_id))]
    pub async fn decrement_like_count(
        &self,
        content_type: ContentType,
        content_id: ContentId,
    ) -> Option<i64> {
        let mut conn = self.get_conn().await?;
        let key = CacheKeys::like_count(content_type, content_id);

        // Use Lua script to decrement but not go below 0
        let script = redis::Script::new(
            r#"
            local current = redis.call('GET', KEYS[1])
            if current == false then
                return nil
            end
            local new_val = math.max(tonumber(current) - 1, 0)
            redis.call('SET', KEYS[1], new_val)
            redis.call('EXPIRE', KEYS[1], ARGV[1])
            return new_val
            "#
        );

        let ttl = self.config.cache_ttl_like_counts_secs;
        
        match script.key(&key).arg(ttl).invoke_async::<_, Option<i64>>(&mut *conn).await {
            Ok(count) => {
                metrics::record_cache_operation("decr_like_count", "success");
                count
            }
            Err(e) => {
                error!(error = %e, "Failed to decrement like count in cache");
                metrics::record_cache_operation("decr_like_count", "error");
                None
            }
        }
    }

    /// Get multiple like counts from cache
    #[instrument(skip(self, items), fields(item_count = items.len()))]
    pub async fn get_like_counts_batch(
        &self,
        items: &[(ContentType, ContentId)],
    ) -> Vec<Option<i64>> {
        if items.is_empty() {
            return vec![];
        }

        let Some(mut conn) = self.get_conn().await else {
            return vec![None; items.len()];
        };

        let keys: Vec<String> = items
            .iter()
            .map(|(ct, ci)| CacheKeys::like_count(*ct, *ci))
            .collect();

        match conn.mget::<_, Vec<Option<i64>>>(&keys).await {
            Ok(counts) => {
                let hits = counts.iter().filter(|c| c.is_some()).count();
                metrics::record_cache_operation("mget_like_count", "hit");
                debug!(hits, total = items.len(), "Batch cache result");
                counts
            }
            Err(e) => {
                error!(error = %e, "Failed to get batch like counts from cache");
                metrics::record_cache_operation("mget_like_count", "error");
                vec![None; items.len()]
            }
        }
    }

    // ==================== Content Validation Caching ====================

    /// Get content validation result from cache
    pub async fn get_content_valid(
        &self,
        content_type: ContentType,
        content_id: ContentId,
    ) -> Option<bool> {
        let mut conn = self.get_conn().await?;
        let key = CacheKeys::content_valid(content_type, content_id);

        match conn.get::<_, Option<String>>(&key).await {
            Ok(Some(val)) => {
                metrics::record_cache_operation("get_content_valid", "hit");
                Some(val == "1")
            }
            Ok(None) => {
                metrics::record_cache_operation("get_content_valid", "miss");
                None
            }
            Err(e) => {
                error!(error = %e, "Failed to get content validation from cache");
                metrics::record_cache_operation("get_content_valid", "error");
                None
            }
        }
    }

    /// Set content validation result in cache
    pub async fn set_content_valid(
        &self,
        content_type: ContentType,
        content_id: ContentId,
        valid: bool,
    ) {
        let Some(mut conn) = self.get_conn().await else {
            return;
        };

        let key = CacheKeys::content_valid(content_type, content_id);
        let val = if valid { "1" } else { "0" };
        let ttl = self.config.cache_ttl_content_validation_secs;

        if let Err(e) = conn.set_ex::<_, _, ()>(&key, val, ttl).await {
            error!(error = %e, "Failed to set content validation in cache");
            metrics::record_cache_operation("set_content_valid", "error");
        } else {
            metrics::record_cache_operation("set_content_valid", "success");
        }
    }

    // ==================== Rate Limiting ====================

    /// Check and increment rate limit counter. Returns (allowed, remaining, reset_at)
    pub async fn check_rate_limit(
        &self,
        key: &str,
        limit: u32,
        window_secs: u64,
    ) -> (bool, u32, u64) {
        let Some(mut conn) = self.get_conn().await else {
            // If Redis is unavailable, allow the request (fail open)
            return (true, limit, 0);
        };

        // Use Lua script for atomic check-and-increment with sliding window
        let script = redis::Script::new(
            r#"
            local key = KEYS[1]
            local limit = tonumber(ARGV[1])
            local window = tonumber(ARGV[2])
            local now = tonumber(ARGV[3])
            
            -- Get current count and TTL
            local count = redis.call('GET', key)
            local ttl = redis.call('TTL', key)
            
            if count == false then
                -- First request in window
                redis.call('SETEX', key, window, 1)
                return {1, limit - 1, now + window}
            end
            
            count = tonumber(count)
            
            if count >= limit then
                -- Rate limited
                local reset = now + math.max(ttl, 0)
                return {0, 0, reset}
            end
            
            -- Increment counter
            redis.call('INCR', key)
            local remaining = limit - count - 1
            local reset = now + math.max(ttl, 0)
            return {1, remaining, reset}
            "#
        );

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();

        match script
            .key(key)
            .arg(limit)
            .arg(window_secs)
            .arg(now)
            .invoke_async::<_, Vec<i64>>(&mut *conn)
            .await
        {
            Ok(result) if result.len() == 3 => {
                let allowed = result[0] == 1;
                let remaining = result[1] as u32;
                let reset_at = result[2] as u64;
                (allowed, remaining, reset_at)
            }
            Ok(_) => {
                error!("Unexpected rate limit script response");
                (true, limit, 0)
            }
            Err(e) => {
                error!(error = %e, "Rate limit check failed");
                // Fail open
                (true, limit, 0)
            }
        }
    }

    // ==================== Leaderboard ====================

    /// Update leaderboard sorted set
    pub async fn update_leaderboard(
        &self,
        content_type: Option<ContentType>,
        window: &str,
        content_id: ContentId,
        count: i64,
    ) {
        let Some(mut conn) = self.get_conn().await else {
            return;
        };

        let key = CacheKeys::leaderboard(content_type, window);
        
        if let Err(e) = conn.zadd::<_, _, _, ()>(&key, content_id.to_string(), count).await {
            error!(error = %e, "Failed to update leaderboard");
        }
    }

    /// Get top items from leaderboard
    pub async fn get_leaderboard(
        &self,
        content_type: Option<ContentType>,
        window: &str,
        limit: usize,
    ) -> Option<Vec<(String, i64)>> {
        let mut conn = self.get_conn().await?;
        let key = CacheKeys::leaderboard(content_type, window);

        match conn
            .zrevrange_withscores::<_, Vec<(String, i64)>>(&key, 0, (limit - 1) as isize)
            .await
        {
            Ok(items) => Some(items),
            Err(e) => {
                error!(error = %e, "Failed to get leaderboard from cache");
                None
            }
        }
    }
}
