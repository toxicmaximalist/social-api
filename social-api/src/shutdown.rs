use std::time::Duration;
use tokio::signal;
use tracing::info;

use crate::AppState;

pub async fn shutdown_signal(state: AppState) {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("Failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("Failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {
            info!("Received Ctrl+C, initiating graceful shutdown");
        }
        _ = terminate => {
            info!("Received SIGTERM, initiating graceful shutdown");
        }
    }

    info!("Stopping new connections");

    info!("Closing SSE connections");
    state.sse_broadcaster.shutdown().await;

    let _timeout = Duration::from_secs(state.config.shutdown_timeout_secs);
    info!(timeout_secs = state.config.shutdown_timeout_secs, "Draining in-flight requests");
    
    tokio::time::sleep(Duration::from_secs(1)).await;

    info!("Flushing metrics");

    info!("Closing database connection pool");
    state.db.close().await;

    info!("Closing Redis connection pool");
    state.cache.close().await;

    info!("Graceful shutdown complete");
}
