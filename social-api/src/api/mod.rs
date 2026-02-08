//! API module - HTTP handlers and routing

mod extractors;
pub mod handlers;
mod middleware;
pub mod responses;

use axum::{
    routing::{delete, get, post},
    Router,
};
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use crate::AppState;
use crate::domain::{ContentId, ContentType, TimeWindow, TopLikedItem, UserLikeItem};

/// OpenAPI documentation
#[derive(OpenApi)]
#[openapi(
    info(
        title = "Social API",
        version = "1.0.0",
        description = "BeInCrypto Social API - Likes microservice for content engagement",
        contact(
            name = "BeInCrypto Engineering",
            email = "engineering@beincrypto.com"
        ),
        license(
            name = "MIT"
        )
    ),
    servers(
        (url = "http://localhost:8080", description = "Local development"),
        (url = "https://api.beincrypto.com", description = "Production")
    ),
    tags(
        (name = "likes", description = "Like operations - create, delete, and query likes"),
        (name = "batch", description = "Batch operations for efficient bulk queries"),
        (name = "leaderboard", description = "Top liked content leaderboard"),
        (name = "streaming", description = "Real-time updates via Server-Sent Events"),
        (name = "health", description = "Health check endpoints"),
        (name = "monitoring", description = "Metrics and monitoring endpoints")
    ),
    paths(
        handlers::create_like,
        handlers::delete_like,
        handlers::get_like_count,
        handlers::get_like_status,
        handlers::get_user_likes,
        handlers::batch_get_counts,
        handlers::batch_get_statuses,
        handlers::get_top_liked,
        handlers::like_stream,
        handlers::health_live,
        handlers::health_ready,
        handlers::metrics,
    ),
    components(
        schemas(
            // Request types
            handlers::CreateLikeRequest,
            handlers::BatchCountsRequest,
            handlers::BatchStatusesRequest,
            handlers::BatchItem,
            // Response types
            responses::CreateLikeResponse,
            responses::DeleteLikeResponse,
            responses::GetCountResponse,
            responses::GetStatusResponse,
            responses::GetUserLikesResponse,
            responses::BatchCountsResponse,
            responses::BatchCountItem,
            responses::BatchStatusesResponse,
            responses::BatchStatusItem,
            responses::GetTopLikedResponse,
            responses::HealthReadyResponse,
            responses::HealthChecks,
            responses::HealthCheckResult,
            // Domain types
            ContentType,
            ContentId,
            TimeWindow,
            TopLikedItem,
            UserLikeItem,
        )
    ),
    modifiers(&SecurityAddon)
)]
pub struct ApiDoc;

/// Security scheme modifier for Bearer token auth
struct SecurityAddon;

impl utoipa::Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        if let Some(components) = openapi.components.as_mut() {
            components.add_security_scheme(
                "bearer_auth",
                utoipa::openapi::security::SecurityScheme::Http(
                    utoipa::openapi::security::Http::new(
                        utoipa::openapi::security::HttpAuthScheme::Bearer
                    )
                ),
            );
        }
    }
}

/// Build the application router with all routes
pub fn router(state: AppState) -> Router {
    let api_routes = Router::new()
        // Like operations
        .route("/likes", post(handlers::create_like))
        .route("/likes/:content_type/:content_id", delete(handlers::delete_like))
        .route("/likes/:content_type/:content_id/count", get(handlers::get_like_count))
        .route("/likes/:content_type/:content_id/status", get(handlers::get_like_status))
        .route("/likes/user", get(handlers::get_user_likes))
        // Batch operations
        .route("/likes/batch/counts", post(handlers::batch_get_counts))
        .route("/likes/batch/statuses", post(handlers::batch_get_statuses))
        // Leaderboard
        .route("/likes/top", get(handlers::get_top_liked))
        // SSE stream
        .route("/likes/stream", get(handlers::like_stream));

    let health_routes = Router::new()
        .route("/live", get(handlers::health_live))
        .route("/ready", get(handlers::health_ready));

    Router::new()
        .nest("/v1", api_routes)
        .nest("/health", health_routes)
        .route("/metrics", get(handlers::metrics))
        // Swagger UI
        .merge(SwaggerUi::new("/swagger-ui").url("/api-docs/openapi.json", ApiDoc::openapi()))
        .layer(middleware::request_logging())
        .layer(middleware::rate_limiting(state.clone()))
        .with_state(state)
}
