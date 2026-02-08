//! Circuit breaker implementation
//!
//! Implements the circuit breaker pattern for external service calls:
//! - Closed → Open: After 5 consecutive failures or >50% failure rate in 30s
//! - Open → Half-Open: After 30 seconds
//! - Half-Open → Closed: After 3 consecutive successes

use std::time::{Duration, Instant};

use parking_lot::RwLock;
use tracing::warn;

use crate::metrics;

/// Circuit breaker state
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitState {
    Closed = 0,
    HalfOpen = 1,
    Open = 2,
}

impl CircuitState {
    pub fn as_u8(&self) -> u8 {
        *self as u8
    }
}

/// Configuration for circuit breaker
#[derive(Debug, Clone)]
pub struct CircuitBreakerConfig {
    /// Number of consecutive failures to trip the circuit
    pub failure_threshold: u32,
    /// Failure rate threshold (0.0 - 1.0) within the window
    pub failure_rate_threshold: f64,
    /// Time window for failure rate calculation
    pub window_duration: Duration,
    /// Time to wait before attempting recovery
    pub recovery_timeout: Duration,
    /// Number of successful calls to close the circuit
    pub success_threshold: u32,
    /// Name of the service (for logging/metrics)
    pub service_name: String,
}

impl CircuitBreakerConfig {
    pub fn new(service_name: impl Into<String>) -> Self {
        Self {
            failure_threshold: 5,
            failure_rate_threshold: 0.5,
            window_duration: Duration::from_secs(30),
            recovery_timeout: Duration::from_secs(30),
            success_threshold: 3,
            service_name: service_name.into(),
        }
    }

    pub fn with_failure_threshold(mut self, threshold: u32) -> Self {
        self.failure_threshold = threshold;
        self
    }

    pub fn with_recovery_timeout(mut self, timeout: Duration) -> Self {
        self.recovery_timeout = timeout;
        self
    }

    pub fn with_success_threshold(mut self, threshold: u32) -> Self {
        self.success_threshold = threshold;
        self
    }
}

/// Circuit breaker state tracking
struct CircuitBreakerState {
    state: CircuitState,
    consecutive_failures: u32,
    consecutive_successes: u32,
    last_failure_time: Option<Instant>,
    opened_at: Option<Instant>,
    // Sliding window for failure rate
    total_calls: u32,
    failed_calls: u32,
    window_start: Instant,
}

impl CircuitBreakerState {
    fn new() -> Self {
        Self {
            state: CircuitState::Closed,
            consecutive_failures: 0,
            consecutive_successes: 0,
            last_failure_time: None,
            opened_at: None,
            total_calls: 0,
            failed_calls: 0,
            window_start: Instant::now(),
        }
    }
}

/// Circuit breaker for protecting against cascading failures
pub struct CircuitBreaker {
    config: CircuitBreakerConfig,
    state: RwLock<CircuitBreakerState>,
}

impl CircuitBreaker {
    pub fn new(config: CircuitBreakerConfig) -> Self {
        Self {
            config,
            state: RwLock::new(CircuitBreakerState::new()),
        }
    }

    /// Get the current circuit state
    pub fn state(&self) -> CircuitState {
        self.state.read().state
    }

    /// Check if a call should be allowed
    pub fn allow_call(&self) -> bool {
        let mut state = self.state.write();

        match state.state {
            CircuitState::Closed => true,
            CircuitState::Open => {
                // Check if we should transition to half-open
                if let Some(opened_at) = state.opened_at {
                    if opened_at.elapsed() >= self.config.recovery_timeout {
                        self.transition_to(&mut state, CircuitState::HalfOpen);
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            }
            CircuitState::HalfOpen => true,
        }
    }

    /// Record a successful call
    pub fn record_success(&self) {
        let mut state = self.state.write();
        
        state.consecutive_failures = 0;
        state.consecutive_successes += 1;
        
        // Update sliding window
        self.maybe_reset_window(&mut state);
        state.total_calls += 1;

        match state.state {
            CircuitState::HalfOpen => {
                if state.consecutive_successes >= self.config.success_threshold {
                    self.transition_to(&mut state, CircuitState::Closed);
                }
            }
            CircuitState::Closed => {
                // Reset window stats periodically
            }
            CircuitState::Open => {
                // Shouldn't happen, but reset anyway
            }
        }
    }

    /// Record a failed call
    pub fn record_failure(&self) {
        let mut state = self.state.write();
        
        state.consecutive_failures += 1;
        state.consecutive_successes = 0;
        state.last_failure_time = Some(Instant::now());

        // Update sliding window
        self.maybe_reset_window(&mut state);
        state.total_calls += 1;
        state.failed_calls += 1;

        match state.state {
            CircuitState::Closed => {
                // Check consecutive failure threshold
                if state.consecutive_failures >= self.config.failure_threshold {
                    self.transition_to(&mut state, CircuitState::Open);
                    return;
                }

                // Check failure rate threshold
                if state.total_calls >= 10 {
                    let failure_rate = state.failed_calls as f64 / state.total_calls as f64;
                    if failure_rate >= self.config.failure_rate_threshold {
                        self.transition_to(&mut state, CircuitState::Open);
                    }
                }
            }
            CircuitState::HalfOpen => {
                // Any failure in half-open trips back to open
                self.transition_to(&mut state, CircuitState::Open);
            }
            CircuitState::Open => {
                // Already open
            }
        }
    }

    fn transition_to(&self, state: &mut CircuitBreakerState, new_state: CircuitState) {
        let old_state = state.state;
        if old_state == new_state {
            return;
        }

        warn!(
            service = %self.config.service_name,
            from = ?old_state,
            to = ?new_state,
            "Circuit breaker state transition"
        );

        state.state = new_state;
        
        match new_state {
            CircuitState::Open => {
                state.opened_at = Some(Instant::now());
            }
            CircuitState::HalfOpen => {
                state.consecutive_successes = 0;
            }
            CircuitState::Closed => {
                state.opened_at = None;
                state.consecutive_failures = 0;
                state.consecutive_successes = 0;
                // Reset window
                state.total_calls = 0;
                state.failed_calls = 0;
                state.window_start = Instant::now();
            }
        }

        metrics::set_circuit_breaker_state(&self.config.service_name, new_state.as_u8());
    }

    fn maybe_reset_window(&self, state: &mut CircuitBreakerState) {
        if state.window_start.elapsed() >= self.config.window_duration {
            state.total_calls = 0;
            state.failed_calls = 0;
            state.window_start = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_circuit_breaker_opens_on_consecutive_failures() {
        let cb = CircuitBreaker::new(
            CircuitBreakerConfig::new("test")
                .with_failure_threshold(3)
        );

        assert_eq!(cb.state(), CircuitState::Closed);
        assert!(cb.allow_call());

        cb.record_failure();
        assert_eq!(cb.state(), CircuitState::Closed);
        
        cb.record_failure();
        assert_eq!(cb.state(), CircuitState::Closed);
        
        cb.record_failure();
        assert_eq!(cb.state(), CircuitState::Open);
        assert!(!cb.allow_call());
    }

    #[test]
    fn test_circuit_breaker_success_resets_failures() {
        let cb = CircuitBreaker::new(
            CircuitBreakerConfig::new("test")
                .with_failure_threshold(3)
        );

        cb.record_failure();
        cb.record_failure();
        cb.record_success(); // Reset
        cb.record_failure();
        cb.record_failure();
        
        assert_eq!(cb.state(), CircuitState::Closed);
    }

    #[test]
    fn test_circuit_breaker_half_open_to_closed() {
        let cb = CircuitBreaker::new(
            CircuitBreakerConfig::new("test")
                .with_failure_threshold(1)
                .with_recovery_timeout(Duration::from_millis(10))
                .with_success_threshold(2)
        );

        // Trip to open
        cb.record_failure();
        assert_eq!(cb.state(), CircuitState::Open);

        // Wait for recovery timeout
        std::thread::sleep(Duration::from_millis(20));

        // Should transition to half-open
        assert!(cb.allow_call());
        assert_eq!(cb.state(), CircuitState::HalfOpen);

        // Successful calls should close
        cb.record_success();
        assert_eq!(cb.state(), CircuitState::HalfOpen);
        
        cb.record_success();
        assert_eq!(cb.state(), CircuitState::Closed);
    }

    #[test]
    fn test_circuit_breaker_half_open_failure_reopens() {
        let cb = CircuitBreaker::new(
            CircuitBreakerConfig::new("test")
                .with_failure_threshold(1)
                .with_recovery_timeout(Duration::from_millis(10))
        );

        // Trip to open
        cb.record_failure();
        assert_eq!(cb.state(), CircuitState::Open);

        // Wait for recovery timeout
        std::thread::sleep(Duration::from_millis(20));

        // Transition to half-open
        cb.allow_call();
        assert_eq!(cb.state(), CircuitState::HalfOpen);

        // Failure should reopen
        cb.record_failure();
        assert_eq!(cb.state(), CircuitState::Open);
    }
}
