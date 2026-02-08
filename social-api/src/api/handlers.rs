//! HTTP request handlers

use std::convert::Infallible;
use std::time::Duration;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse,
    },
    Json,
};
use futures::stream::{self, Stream, StreamExt};
use serde::Deserialize;
use tokio_stream::wrappers::BroadcastStream;
use tracing::instrument;
use utoipa::ToSchema;

use crate::api::extractors::{parse_content_id, parse_content_type, Auth};
use crate::api::middleware::check_write_rate_limit;
use crate::api::responses::*;
use crate::domain::{
    ContentId, ContentType, DomainError, DomainResult, LikeCursor, 
    TimeWindow, TopLikedItem,
};
use crate::metrics as app_metrics;
use crate::repository::LikeRepository;
use crate::AppState;

// ==================== Request Types ====================

/// Request body for creating a like
#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateLikeRequest {
    /// Content type (post, bonus_hunter, or top_picks)
    #[schema(example = "bonus_hunter")]
    pub content_type: String,
    /// Content ID (UUID)
    #[schema(example = "a1b2c3d4-e5f6-7890-abcd-ef1234567890")]
    pub content_id: String,
}

/// Request body for batch like counts
#[derive(Debug, Deserialize, ToSchema)]
pub struct BatchCountsRequest {
    /// List of content items to get counts for (max 100)
    pub items: Vec<BatchItem>,
}

/// Request body for batch like statuses
#[derive(Debug, Deserialize, ToSchema)]
pub struct BatchStatusesRequest {
    /// List of content items to get statuses for (max 100)
    pub items: Vec<BatchItem>,
}

/// A content item reference for batch operations
#[derive(Debug, Deserialize, ToSchema)]
pub struct BatchItem {
    /// Content type (post, bonus_hunter, or top_picks)
    #[schema(example = "bonus_hunter")]
    pub content_type: String,
    /// Content ID (UUID)
    #[schema(example = "a1b2c3d4-e5f6-7890-abcd-ef1234567890")]
    pub content_id: String,
}

#[derive(Debug, Deserialize)]
pub struct GetUserLikesQuery {
    pub content_type: Option<String>,
    pub cursor: Option<String>,
    #[serde(default = "default_limit")]
    pub limit: usize,
}

fn default_limit() -> usize {
    20
}

#[derive(Debug, Deserialize)]
pub struct GetTopLikedQuery {
    pub content_type: Option<String>,
    #[serde(default = "default_window")]
    pub window: String,
    #[serde(default = "default_top_limit")]
    pub limit: usize,
}

fn default_window() -> String {
    "7d".to_string()
}

fn default_top_limit() -> usize {
    10
}

#[derive(Debug, Deserialize)]
pub struct StreamQuery {
    pub content_type: String,
    pub content_id: String,
}

// ==================== Like Operations ====================

/// Create a like for content
///
/// Creates a like for the specified content item. Requires authentication.
/// The like is idempotent - if already liked, returns the existing like info.
#[utoipa::path(
    post,
    path = "/v1/likes",
    tag = "likes",
    request_body = CreateLikeRequest,
    responses(
        (status = 201, description = "Like created successfully", body = CreateLikeResponse),
        (status = 401, description = "Unauthorized - invalid or missing token"),
        (status = 404, description = "Content not found"),
        (status = 429, description = "Rate limited")
    ),
    security(
        ("bearer_auth" = [])
    )
)]
#[instrument(skip(state, auth))]
pub async fn create_like(
    State(state): State<AppState>,
    auth: Auth,
    Json(req): Json<CreateLikeRequest>,
) -> Result<impl IntoResponse, DomainError> {
    let user = auth.0;

    // Check rate limit
    if let Err(_) = check_write_rate_limit(&state, user.user_id.as_str()).await {
        return Err(DomainError::RateLimited { retry_after: 60 });
    }

    // Parse and validate content type
    let content_type = parse_content_type(&req.content_type)?;
    let content_id = parse_content_id(&req.content_id)?;

    // Check cache for content validation first
    let content_valid = if let Some(cached) = state.cache.get_content_valid(content_type, content_id).await {
        cached
    } else {
        // Validate content exists via external API
        let valid = state.content_validator.validate(content_type, content_id).await?;
        state.cache.set_content_valid(content_type, content_id, valid).await;
        valid
    };

    if !content_valid {
        return Err(DomainError::ContentNotFound {
            content_type: content_type.to_string(),
            content_id: content_id.to_string(),
        });
    }

    // Create the like
    let (like, already_existed, count) = state
        .like_repository
        .create_like(&user.user_id, content_type, content_id)
        .await?;

    // Update cache
    if !already_existed {
        state.cache.set_like_count(content_type, content_id, count).await;
        
        // Broadcast SSE event
        state.sse_broadcaster.broadcast_like(content_type, content_id, &user.user_id, count);
        
        // Record metric
        app_metrics::record_like_operation(content_type.as_str(), "like");
    }

    let response = CreateLikeResponse {
        liked: true,
        already_existed,
        count,
        liked_at: like.created_at,
    };

    Ok((StatusCode::CREATED, Json(response)))
}

/// Remove a like from content
///
/// Removes the authenticated user's like from the specified content.
/// The operation is idempotent - if not liked, returns success with was_liked=false.
#[utoipa::path(
    delete,
    path = "/v1/likes/{content_type}/{content_id}",
    tag = "likes",
    params(
        ("content_type" = String, Path, description = "Content type (post, bonus_hunter, top_picks)"),
        ("content_id" = String, Path, description = "Content ID (UUID)")
    ),
    responses(
        (status = 200, description = "Like removed successfully", body = DeleteLikeResponse),
        (status = 401, description = "Unauthorized - invalid or missing token"),
        (status = 429, description = "Rate limited")
    ),
    security(
        ("bearer_auth" = [])
    )
)]
#[instrument(skip(state, auth))]
pub async fn delete_like(
    State(state): State<AppState>,
    auth: Auth,
    Path((content_type_str, content_id_str)): Path<(String, String)>,
) -> Result<impl IntoResponse, DomainError> {
    let user = auth.0;

    // Check rate limit
    if let Err(_) = check_write_rate_limit(&state, user.user_id.as_str()).await {
        return Err(DomainError::RateLimited { retry_after: 60 });
    }

    let content_type = parse_content_type(&content_type_str)?;
    let content_id = parse_content_id(&content_id_str)?;

    // Delete the like (idempotent - no error if not found)
    let (was_liked, count) = state
        .like_repository
        .delete_like(&user.user_id, content_type, content_id)
        .await?;

    // Update cache
    if was_liked {
        state.cache.set_like_count(content_type, content_id, count).await;
        
        // Broadcast SSE event
        state.sse_broadcaster.broadcast_unlike(content_type, content_id, &user.user_id, count);
        
        // Record metric
        app_metrics::record_like_operation(content_type.as_str(), "unlike");
    }

    let response = DeleteLikeResponse {
        liked: false,
        was_liked,
        count,
    };

    Ok(Json(response))
}

/// Get like count for content
///
/// Returns the total like count for the specified content item.
/// This endpoint is public and does not require authentication.
#[utoipa::path(
    get,
    path = "/v1/likes/{content_type}/{content_id}/count",
    tag = "likes",
    params(
        ("content_type" = String, Path, description = "Content type (post, bonus_hunter, top_picks)"),
        ("content_id" = String, Path, description = "Content ID (UUID)")
    ),
    responses(
        (status = 200, description = "Like count retrieved", body = GetCountResponse),
        (status = 400, description = "Invalid content type or ID")
    )
)]
#[instrument(skip(state))]
pub async fn get_like_count(
    State(state): State<AppState>,
    Path((content_type_str, content_id_str)): Path<(String, String)>,
) -> Result<impl IntoResponse, DomainError> {
    let content_type = parse_content_type(&content_type_str)?;
    let content_id = parse_content_id(&content_id_str)?;

    // Try cache first
    let count = if let Some(cached) = state.cache.get_like_count(content_type, content_id).await {
        cached
    } else {
        // Fall back to database
        let count = state.like_repository.get_like_count(content_type, content_id).await?;
        state.cache.set_like_count(content_type, content_id, count).await;
        count
    };

    let response = GetCountResponse {
        content_type,
        content_id,
        count,
    };

    Ok(Json(response))
}

/// Get like status for content
///
/// Returns whether the authenticated user has liked the specified content.
#[utoipa::path(
    get,
    path = "/v1/likes/{content_type}/{content_id}/status",
    tag = "likes",
    params(
        ("content_type" = String, Path, description = "Content type (post, bonus_hunter, top_picks)"),
        ("content_id" = String, Path, description = "Content ID (UUID)")
    ),
    responses(
        (status = 200, description = "Like status retrieved", body = GetStatusResponse),
        (status = 400, description = "Invalid content type or ID"),
        (status = 401, description = "Unauthorized - invalid or missing token")
    ),
    security(
        ("bearer_auth" = [])
    )
)]
#[instrument(skip(state, auth))]
pub async fn get_like_status(
    State(state): State<AppState>,
    auth: Auth,
    Path((content_type_str, content_id_str)): Path<(String, String)>,
) -> Result<impl IntoResponse, DomainError> {
    let user = auth.0;
    let content_type = parse_content_type(&content_type_str)?;
    let content_id = parse_content_id(&content_id_str)?;

    let liked_at = state
        .like_repository
        .get_like_status(&user.user_id, content_type, content_id)
        .await?;

    let response = GetStatusResponse {
        liked: liked_at.is_some(),
        liked_at,
    };

    Ok(Json(response))
}

/// Get user's likes with pagination
///
/// Returns a paginated list of content items liked by the authenticated user.
/// Supports cursor-based pagination for stable results.
#[utoipa::path(
    get,
    path = "/v1/likes/user",
    tag = "likes",
    params(
        ("content_type" = Option<String>, Query, description = "Filter by content type"),
        ("cursor" = Option<String>, Query, description = "Pagination cursor from previous response"),
        ("limit" = Option<usize>, Query, description = "Number of items to return (default 20, max 100)")
    ),
    responses(
        (status = 200, description = "User likes retrieved", body = GetUserLikesResponse),
        (status = 400, description = "Invalid cursor or content type"),
        (status = 401, description = "Unauthorized - invalid or missing token")
    ),
    security(
        ("bearer_auth" = [])
    )
)]
#[instrument(skip(state, auth))]
pub async fn get_user_likes(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<GetUserLikesQuery>,
) -> Result<impl IntoResponse, DomainError> {
    let user = auth.0;

    let content_type = query
        .content_type
        .as_ref()
        .map(|s| parse_content_type(s))
        .transpose()?;

    let cursor = query
        .cursor
        .as_ref()
        .and_then(|s| LikeCursor::decode(s));

    // Validate cursor
    if query.cursor.is_some() && cursor.is_none() {
        return Err(DomainError::InvalidCursor("Malformed cursor".to_string()));
    }

    let limit = query.limit.min(100);

    let (items, has_more) = state
        .like_repository
        .get_user_likes(&user.user_id, content_type, cursor, limit)
        .await?;

    // Generate next cursor if there are more results
    let next_cursor = if has_more && !items.is_empty() {
        let last = items.last().unwrap();
        Some(LikeCursor {
            timestamp: last.liked_at,
            id: last.content_id.0,
        }.encode())
    } else {
        None
    };

    let response = GetUserLikesResponse {
        items,
        next_cursor,
        has_more,
    };

    Ok(Json(response))
}

// ==================== Batch Operations ====================

/// Get like counts for multiple items
///
/// Returns like counts for up to 100 content items in a single request.
/// This endpoint is public and does not require authentication.
#[utoipa::path(
    post,
    path = "/v1/likes/batch/counts",
    tag = "batch",
    request_body = BatchCountsRequest,
    responses(
        (status = 200, description = "Batch counts retrieved", body = BatchCountsResponse),
        (status = 400, description = "Invalid request or batch too large (max 100 items)")
    )
)]
#[instrument(skip(state, req))]
pub async fn batch_get_counts(
    State(state): State<AppState>,
    Json(req): Json<BatchCountsRequest>,
) -> Result<impl IntoResponse, DomainError> {
    if req.items.len() > 100 {
        return Err(DomainError::BatchTooLarge {
            size: req.items.len(),
            max: 100,
        });
    }

    // Parse all items
    let items: Vec<(ContentType, ContentId)> = req
        .items
        .iter()
        .map(|item| {
            let ct = parse_content_type(&item.content_type)?;
            let ci = parse_content_id(&item.content_id)?;
            Ok((ct, ci))
        })
        .collect::<DomainResult<Vec<_>>>()?;

    // Try cache first
    let cached = state.cache.get_like_counts_batch(&items).await;
    
    // Find items not in cache
    let mut results: Vec<BatchCountItem> = Vec::with_capacity(items.len());
    let mut missing: Vec<(usize, ContentType, ContentId)> = Vec::new();

    for (i, ((ct, ci), cached_count)) in items.iter().zip(cached.iter()).enumerate() {
        if let Some(count) = cached_count {
            results.push(BatchCountItem {
                content_type: *ct,
                content_id: *ci,
                count: *count,
            });
        } else {
            missing.push((i, *ct, *ci));
            results.push(BatchCountItem {
                content_type: *ct,
                content_id: *ci,
                count: 0, // Placeholder
            });
        }
    }

    // Fetch missing from database
    if !missing.is_empty() {
        let missing_items: Vec<(ContentType, ContentId)> = 
            missing.iter().map(|(_, ct, ci)| (*ct, *ci)).collect();
        
        let db_counts = state.like_repository.get_like_counts_batch(&missing_items).await?;

        // Update results and cache
        for (db_count, (i, _, _)) in db_counts.into_iter().zip(missing.iter()) {
            results[*i].count = db_count.count;
            state.cache.set_like_count(db_count.content_type, db_count.content_id, db_count.count).await;
        }
    }

    Ok(Json(BatchCountsResponse { results }))
}

/// Get like statuses for multiple items
///
/// Returns like statuses for up to 100 content items in a single request.
/// Requires authentication to check the user's like status.
#[utoipa::path(
    post,
    path = "/v1/likes/batch/statuses",
    tag = "batch",
    request_body = BatchStatusesRequest,
    responses(
        (status = 200, description = "Batch statuses retrieved", body = BatchStatusesResponse),
        (status = 400, description = "Invalid request or batch too large (max 100 items)"),
        (status = 401, description = "Unauthorized - invalid or missing token")
    ),
    security(
        ("bearer_auth" = [])
    )
)]
#[instrument(skip(state, auth, req))]
pub async fn batch_get_statuses(
    State(state): State<AppState>,
    auth: Auth,
    Json(req): Json<BatchStatusesRequest>,
) -> Result<impl IntoResponse, DomainError> {
    let user = auth.0;

    if req.items.len() > 100 {
        return Err(DomainError::BatchTooLarge {
            size: req.items.len(),
            max: 100,
        });
    }

    // Parse all items
    let items: Vec<(ContentType, ContentId)> = req
        .items
        .iter()
        .map(|item| {
            let ct = parse_content_type(&item.content_type)?;
            let ci = parse_content_id(&item.content_id)?;
            Ok((ct, ci))
        })
        .collect::<DomainResult<Vec<_>>>()?;

    // Get statuses from database
    let statuses = state
        .like_repository
        .get_like_statuses_batch(&user.user_id, &items)
        .await?;

    let results: Vec<BatchStatusItem> = statuses
        .into_iter()
        .map(|(ct, ci, liked_at)| BatchStatusItem {
            content_type: ct,
            content_id: ci,
            liked: liked_at.is_some(),
            liked_at,
        })
        .collect();

    Ok(Json(BatchStatusesResponse { results }))
}

// ==================== Leaderboard ====================

/// Get top liked content
///
/// Returns a leaderboard of the most liked content items.
/// Can be filtered by content type and time window.
#[utoipa::path(
    get,
    path = "/v1/likes/top",
    tag = "leaderboard",
    params(
        ("content_type" = Option<String>, Query, description = "Filter by content type"),
        ("window" = Option<String>, Query, description = "Time window: 24h, 7d, 30d, or all (default: 7d)"),
        ("limit" = Option<usize>, Query, description = "Number of items to return (default 10, max 50)")
    ),
    responses(
        (status = 200, description = "Top liked content retrieved", body = GetTopLikedResponse),
        (status = 400, description = "Invalid content type or time window")
    )
)]
#[instrument(skip(state))]
pub async fn get_top_liked(
    State(state): State<AppState>,
    Query(query): Query<GetTopLikedQuery>,
) -> Result<impl IntoResponse, DomainError> {
    let content_type = query
        .content_type
        .as_ref()
        .map(|s| parse_content_type(s))
        .transpose()?;

    let window = TimeWindow::from_str(&query.window)
        .ok_or_else(|| DomainError::InvalidWindow(query.window.clone()))?;

    let limit = query.limit.min(50);

    // Try cache first for leaderboard
    let items = if let Some(cached) = state.cache.get_leaderboard(content_type, window.as_str(), limit).await {
        cached
            .into_iter()
            .map(|(id_str, count)| {
                let content_id = ContentId::parse(&id_str).unwrap_or(ContentId(uuid::Uuid::nil()));
                TopLikedItem {
                    content_type: content_type.unwrap_or(ContentType::Post),
                    content_id,
                    count,
                }
            })
            .collect()
    } else {
        // Fall back to database
        state.like_repository.get_top_liked(content_type, window, limit).await?
    };

    let response = GetTopLikedResponse {
        window: window.as_str().to_string(),
        content_type,
        items,
    };

    Ok(Json(response))
}

// ==================== SSE Stream ====================

/// Subscribe to real-time like updates
///
/// Opens a Server-Sent Events (SSE) stream for real-time like/unlike notifications
/// on a specific content item. Useful for live counters on content pages.
#[utoipa::path(
    get,
    path = "/v1/likes/stream",
    tag = "streaming",
    params(
        ("content_type" = String, Query, description = "Content type to subscribe to"),
        ("content_id" = String, Query, description = "Content ID to subscribe to")
    ),
    responses(
        (status = 200, description = "SSE stream opened", content_type = "text/event-stream"),
        (status = 400, description = "Invalid content type or ID")
    )
)]
pub async fn like_stream(
    State(state): State<AppState>,
    Query(query): Query<StreamQuery>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, DomainError> {
    let content_type = parse_content_type(&query.content_type)?;
    let content_id = parse_content_id(&query.content_id)?;

    // Subscribe to events for this content
    let rx = state.sse_broadcaster.subscribe(content_type, content_id);
    let broadcaster = state.sse_broadcaster.clone();

    // Convert broadcast receiver to stream
    let stream = BroadcastStream::new(rx)
        .filter_map(|result| async move {
            match result {
                Ok(event) => {
                    let data = serde_json::to_string(&event).ok()?;
                    Some(Ok(Event::default().data(data)))
                }
                Err(_) => None, // Lagged, skip
            }
        })
        .chain(stream::once(async move {
            // Unsubscribe when stream ends
            broadcaster.unsubscribe();
            Ok(Event::default().data(r#"{"event":"disconnect"}"#))
        }));

    Ok(Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(state.config.sse_heartbeat_interval_secs))
            .text("heartbeat"),
    ))
}

// ==================== Health & Metrics ====================

/// Liveness probe
///
/// Returns 200 OK if the service is running. Used by Kubernetes/Docker health checks.
#[utoipa::path(
    get,
    path = "/health/live",
    tag = "health",
    responses(
        (status = 200, description = "Service is alive")
    )
)]
pub async fn health_live() -> impl IntoResponse {
    StatusCode::OK
}

/// Readiness probe
///
/// Checks if all dependencies (database, Redis, content APIs) are available.
/// Returns 200 if ready to serve traffic, 503 if any dependency is down.
#[utoipa::path(
    get,
    path = "/health/ready",
    tag = "health",
    responses(
        (status = 200, description = "Service is ready", body = HealthReadyResponse),
        (status = 503, description = "Service is not ready", body = HealthReadyResponse)
    )
)]
#[instrument(skip(state))]
pub async fn health_ready(State(state): State<AppState>) -> impl IntoResponse {
    // Check database
    let db_healthy = sqlx::query("SELECT 1")
        .fetch_one(&state.db)
        .await
        .is_ok();

    // Check Redis
    let redis_healthy = state.cache.is_available();

    // Check at least one content API
    let content_api_healthy = state.profile_client.health_check().await;

    let all_healthy = db_healthy && redis_healthy && content_api_healthy;

    let response = HealthReadyResponse {
        status: if all_healthy { "healthy".to_string() } else { "unhealthy".to_string() },
        checks: HealthChecks {
            database: HealthCheckResult {
                status: if db_healthy { "up".to_string() } else { "down".to_string() },
                message: if db_healthy { None } else { Some("Database unreachable".to_string()) },
            },
            redis: HealthCheckResult {
                status: if redis_healthy { "up".to_string() } else { "down".to_string() },
                message: if redis_healthy { None } else { Some("Redis unreachable".to_string()) },
            },
            content_apis: HealthCheckResult {
                status: if content_api_healthy { "up".to_string() } else { "down".to_string() },
                message: if content_api_healthy { None } else { Some("Content APIs unreachable".to_string()) },
            },
        },
    };

    let status = if all_healthy {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };

    (status, Json(response))
}

/// Prometheus metrics endpoint
///
/// Exposes application metrics in Prometheus format for scraping.
#[utoipa::path(
    get,
    path = "/metrics",
    tag = "monitoring",
    responses(
        (status = 200, description = "Prometheus metrics", content_type = "text/plain")
    )
)]
pub async fn metrics() -> impl IntoResponse {
    crate::metrics::render()
}
