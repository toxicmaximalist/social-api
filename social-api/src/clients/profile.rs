//! Profile API client for authentication

use std::time::Duration;

use anyhow::Result;
use reqwest::Client;
use serde::Deserialize;
use tracing::{debug, error, instrument};

use crate::config::Config;
use crate::domain::{AuthenticatedUser, DomainError, DomainResult, UserId};
use crate::metrics;

use super::circuit_breaker::{CircuitBreaker, CircuitBreakerConfig};

/// Profile API client
pub struct ProfileClient {
    client: Client,
    base_url: String,
    circuit_breaker: CircuitBreaker,
}

impl ProfileClient {
    pub fn new(config: &Config) -> Result<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(5))
            .build()?;

        let cb_config = CircuitBreakerConfig::new("profile_api")
            .with_failure_threshold(config.circuit_breaker_failure_threshold)
            .with_recovery_timeout(Duration::from_secs(config.circuit_breaker_recovery_timeout_secs))
            .with_success_threshold(config.circuit_breaker_success_threshold);

        Ok(Self {
            client,
            base_url: config.profile_api_url.trim_end_matches('/').to_string(),
            circuit_breaker: CircuitBreaker::new(cb_config),
        })
    }

    /// Validate a session token and return the authenticated user
    #[instrument(skip(self, token))]
    pub async fn validate_token(&self, token: &str) -> DomainResult<AuthenticatedUser> {
        if !self.circuit_breaker.allow_call() {
            return Err(DomainError::DependencyUnavailable {
                service: "profile_api".to_string(),
            });
        }

        let url = format!("{}/v1/auth/validate", self.base_url);
        let start = std::time::Instant::now();

        let result = self
            .client
            .get(&url)
            .header("Authorization", format!("Bearer {}", token))
            .send()
            .await;

        let duration = start.elapsed().as_secs_f64();
        metrics::record_external_call_duration("profile_api", "validate_token", duration);

        match result {
            Ok(response) => {
                let status = response.status();
                
                if status.is_success() {
                    match response.json::<ValidateResponse>().await {
                        Ok(data) if data.valid => {
                            self.circuit_breaker.record_success();
                            metrics::record_external_call("profile_api", "validate_token", "success");
                            debug!(user_id = %data.user_id, "Token validated successfully");
                            Ok(AuthenticatedUser {
                                user_id: UserId::new(data.user_id),
                                display_name: data.display_name,
                            })
                        }
                        Ok(_) => {
                            self.circuit_breaker.record_success();
                            metrics::record_external_call("profile_api", "validate_token", "invalid");
                            Err(DomainError::Unauthorized("Invalid token".to_string()))
                        }
                        Err(e) => {
                            error!(error = %e, "Failed to parse profile API response");
                            self.circuit_breaker.record_failure();
                            metrics::record_external_call("profile_api", "validate_token", "error");
                            Err(DomainError::Internal("Failed to parse response".to_string()))
                        }
                    }
                } else if status.as_u16() == 401 {
                    self.circuit_breaker.record_success();
                    metrics::record_external_call("profile_api", "validate_token", "unauthorized");
                    Err(DomainError::Unauthorized("Invalid token".to_string()))
                } else {
                    self.circuit_breaker.record_failure();
                    metrics::record_external_call("profile_api", "validate_token", "error");
                    Err(DomainError::DependencyUnavailable {
                        service: "profile_api".to_string(),
                    })
                }
            }
            Err(e) => {
                error!(error = %e, "Profile API request failed");
                self.circuit_breaker.record_failure();
                metrics::record_external_call("profile_api", "validate_token", "error");
                Err(DomainError::DependencyUnavailable {
                    service: "profile_api".to_string(),
                })
            }
        }
    }

    /// Check if the profile API is reachable (for health checks)
    pub async fn health_check(&self) -> bool {
        // Just check if we can connect
        let url = format!("{}/v1/auth/validate", self.base_url);
        
        match self.client.get(&url).send().await {
            Ok(response) => {
                // Any response (even 401) means the service is up
                response.status().as_u16() < 500
            }
            Err(_) => false,
        }
    }
}

#[derive(Debug, Deserialize)]
struct ValidateResponse {
    valid: bool,
    #[serde(default)]
    user_id: String,
    #[serde(default)]
    display_name: String,
}
