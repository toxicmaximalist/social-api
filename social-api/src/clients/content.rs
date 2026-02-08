//! Content validation client
//!
//! Provides a unified interface for validating content across different content types.
//! Adding a new content type requires only configuration changes.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use async_trait::async_trait;
use reqwest::Client;
use serde::Deserialize;
use tracing::{debug, error, instrument, warn};

use crate::config::Config;
use crate::domain::{ContentId, ContentType, DomainError, DomainResult};
use crate::metrics;

use super::circuit_breaker::{CircuitBreaker, CircuitBreakerConfig};

/// Trait for content validators
#[async_trait]
pub trait ContentValidator: Send + Sync {
    /// Validate that content exists
    async fn validate(&self, content_id: ContentId) -> DomainResult<bool>;
    
    /// Get the content type this validator handles
    fn content_type(&self) -> ContentType;
}

/// Post API client (live BeInCrypto API)
pub struct PostApiClient {
    client: Client,
    base_url: String,
    circuit_breaker: CircuitBreaker,
}

impl PostApiClient {
    pub fn new(base_url: &str, config: &Config) -> Result<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(10))
            .build()?;

        let cb_config = CircuitBreakerConfig::new("post_api")
            .with_failure_threshold(config.circuit_breaker_failure_threshold)
            .with_recovery_timeout(Duration::from_secs(config.circuit_breaker_recovery_timeout_secs))
            .with_success_threshold(config.circuit_breaker_success_threshold);

        Ok(Self {
            client,
            base_url: base_url.trim_end_matches('/').to_string(),
            circuit_breaker: CircuitBreaker::new(cb_config),
        })
    }
}

#[derive(Debug, Deserialize)]
struct PostApiResponse {
    items: Vec<PostItem>,
}

#[derive(Debug, Deserialize)]
struct PostItem {
    id: String,
}

#[async_trait]
impl ContentValidator for PostApiClient {
    #[instrument(skip(self), fields(content_type = "post", content_id = %content_id))]
    async fn validate(&self, content_id: ContentId) -> DomainResult<bool> {
        if !self.circuit_breaker.allow_call() {
            warn!("Circuit breaker open for post API");
            return Err(DomainError::DependencyUnavailable {
                service: "post_api".to_string(),
            });
        }

        let url = format!("{}/post/{}", self.base_url, content_id);
        let start = std::time::Instant::now();

        let result = self.client.get(&url).send().await;

        let duration = start.elapsed().as_secs_f64();
        metrics::record_external_call_duration("post_api", "validate", duration);

        match result {
            Ok(response) => {
                if response.status().is_success() {
                    match response.json::<PostApiResponse>().await {
                        Ok(data) => {
                            let exists = !data.items.is_empty();
                            self.circuit_breaker.record_success();
                            metrics::record_external_call("post_api", "validate", "success");
                            debug!(exists, "Post validation result");
                            Ok(exists)
                        }
                        Err(e) => {
                            error!(error = %e, "Failed to parse post API response");
                            self.circuit_breaker.record_failure();
                            metrics::record_external_call("post_api", "validate", "error");
                            Err(DomainError::Internal("Failed to parse response".to_string()))
                        }
                    }
                } else {
                    self.circuit_breaker.record_failure();
                    metrics::record_external_call("post_api", "validate", "error");
                    Ok(false)
                }
            }
            Err(e) => {
                error!(error = %e, "Post API request failed");
                self.circuit_breaker.record_failure();
                metrics::record_external_call("post_api", "validate", "error");
                Err(DomainError::DependencyUnavailable {
                    service: "post_api".to_string(),
                })
            }
        }
    }

    fn content_type(&self) -> ContentType {
        ContentType::Post
    }
}

/// Mock content API client (for bonus_hunter and top_picks)
pub struct MockContentApiClient {
    client: Client,
    base_url: String,
    content_type: ContentType,
    circuit_breaker: CircuitBreaker,
}

impl MockContentApiClient {
    pub fn new(content_type: ContentType, base_url: &str, config: &Config) -> Result<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(10))
            .build()?;

        let service_name = format!("{}_api", content_type);
        let cb_config = CircuitBreakerConfig::new(&service_name)
            .with_failure_threshold(config.circuit_breaker_failure_threshold)
            .with_recovery_timeout(Duration::from_secs(config.circuit_breaker_recovery_timeout_secs))
            .with_success_threshold(config.circuit_breaker_success_threshold);

        Ok(Self {
            client,
            base_url: base_url.trim_end_matches('/').to_string(),
            content_type,
            circuit_breaker: CircuitBreaker::new(cb_config),
        })
    }
}

#[derive(Debug, Deserialize)]
struct MockContentResponse {
    id: String,
    exists: bool,
}

#[async_trait]
impl ContentValidator for MockContentApiClient {
    #[instrument(skip(self), fields(content_type = %self.content_type, content_id = %content_id))]
    async fn validate(&self, content_id: ContentId) -> DomainResult<bool> {
        let service_name = format!("{}_api", self.content_type);
        
        if !self.circuit_breaker.allow_call() {
            warn!(service = %service_name, "Circuit breaker open");
            return Err(DomainError::DependencyUnavailable { service: service_name });
        }

        let url = format!("{}/v1/content/{}", self.base_url, content_id);
        let start = std::time::Instant::now();

        let result = self.client.get(&url).send().await;

        let duration = start.elapsed().as_secs_f64();
        metrics::record_external_call_duration(&service_name, "validate", duration);

        match result {
            Ok(response) => {
                if response.status().is_success() {
                    match response.json::<MockContentResponse>().await {
                        Ok(data) => {
                            self.circuit_breaker.record_success();
                            metrics::record_external_call(&service_name, "validate", "success");
                            Ok(data.exists)
                        }
                        Err(e) => {
                            error!(error = %e, "Failed to parse mock API response");
                            self.circuit_breaker.record_failure();
                            metrics::record_external_call(&service_name, "validate", "error");
                            Err(DomainError::Internal("Failed to parse response".to_string()))
                        }
                    }
                } else if response.status().as_u16() == 404 {
                    self.circuit_breaker.record_success();
                    metrics::record_external_call(&service_name, "validate", "success");
                    Ok(false)
                } else {
                    self.circuit_breaker.record_failure();
                    metrics::record_external_call(&service_name, "validate", "error");
                    Err(DomainError::DependencyUnavailable { service: service_name })
                }
            }
            Err(e) => {
                error!(error = %e, service = %service_name, "API request failed");
                self.circuit_breaker.record_failure();
                metrics::record_external_call(&service_name, "validate", "error");
                Err(DomainError::DependencyUnavailable { service: service_name })
            }
        }
    }

    fn content_type(&self) -> ContentType {
        self.content_type
    }
}

/// Registry of content validators
/// 
/// This abstraction allows adding new content types through configuration only.
/// The registry maps content types to their validators.
pub struct ContentValidatorRegistry {
    validators: HashMap<ContentType, Arc<dyn ContentValidator>>,
}

impl ContentValidatorRegistry {
    pub fn new(config: &Config) -> Result<Self> {
        let mut validators: HashMap<ContentType, Arc<dyn ContentValidator>> = HashMap::new();

        // Register Post API
        let post_client = PostApiClient::new(&config.content_api_post_url, config)?;
        validators.insert(ContentType::Post, Arc::new(post_client));

        // Register Bonus Hunter API
        let bonus_hunter_client = MockContentApiClient::new(
            ContentType::BonusHunter,
            &config.content_api_bonus_hunter_url,
            config,
        )?;
        validators.insert(ContentType::BonusHunter, Arc::new(bonus_hunter_client));

        // Register Top Picks API
        let top_picks_client = MockContentApiClient::new(
            ContentType::TopPicks,
            &config.content_api_top_picks_url,
            config,
        )?;
        validators.insert(ContentType::TopPicks, Arc::new(top_picks_client));

        Ok(Self { validators })
    }

    /// Get the validator for a content type
    pub fn get(&self, content_type: ContentType) -> Option<&Arc<dyn ContentValidator>> {
        self.validators.get(&content_type)
    }

    /// Validate content exists
    #[instrument(skip(self), fields(content_type = %content_type, content_id = %content_id))]
    pub async fn validate(
        &self,
        content_type: ContentType,
        content_id: ContentId,
    ) -> DomainResult<bool> {
        let validator = self.get(content_type).ok_or_else(|| {
            DomainError::ContentTypeUnknown(content_type.to_string())
        })?;

        validator.validate(content_id).await
    }

    /// Check if a content type is supported
    pub fn is_supported(&self, content_type: ContentType) -> bool {
        self.validators.contains_key(&content_type)
    }
}
