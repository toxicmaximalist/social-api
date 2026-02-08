//! API response types

use chrono::{DateTime, Utc};
use serde::Serialize;
use utoipa::ToSchema;

use crate::domain::{ContentId, ContentType, TopLikedItem, UserLikeItem};

/// Response for POST /v1/likes
#[derive(Debug, Serialize, ToSchema)]
pub struct CreateLikeResponse {
    /// Whether the content is now liked
    pub liked: bool,
    /// Whether the like already existed before this request
    pub already_existed: bool,
    /// Total like count for this content
    pub count: i64,
    /// Timestamp when the like was created
    pub liked_at: DateTime<Utc>,
}

/// Response for DELETE /v1/likes/{type}/{id}
#[derive(Debug, Serialize, ToSchema)]
pub struct DeleteLikeResponse {
    /// Whether the content is now liked (always false after delete)
    pub liked: bool,
    /// Whether a like existed before this request
    pub was_liked: bool,
    /// Total like count for this content
    pub count: i64,
}

/// Response for GET /v1/likes/{type}/{id}/count
#[derive(Debug, Serialize, ToSchema)]
pub struct GetCountResponse {
    pub content_type: ContentType,
    pub content_id: ContentId,
    /// Total like count for this content
    pub count: i64,
}

/// Response for GET /v1/likes/{type}/{id}/status
#[derive(Debug, Serialize, ToSchema)]
pub struct GetStatusResponse {
    /// Whether the authenticated user has liked this content
    pub liked: bool,
    /// Timestamp when the user liked this content (if liked)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub liked_at: Option<DateTime<Utc>>,
}

/// Response for GET /v1/likes/user
#[derive(Debug, Serialize, ToSchema)]
pub struct GetUserLikesResponse {
    /// List of liked content items
    pub items: Vec<UserLikeItem>,
    /// Cursor for the next page (if more results exist)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Whether more results are available
    pub has_more: bool,
}

/// Response for POST /v1/likes/batch/counts
#[derive(Debug, Serialize, ToSchema)]
pub struct BatchCountsResponse {
    /// Like counts for each requested item
    pub results: Vec<BatchCountItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BatchCountItem {
    pub content_type: ContentType,
    pub content_id: ContentId,
    pub count: i64,
}

/// Response for POST /v1/likes/batch/statuses
#[derive(Debug, Serialize, ToSchema)]
pub struct BatchStatusesResponse {
    /// Like statuses for each requested item
    pub results: Vec<BatchStatusItem>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BatchStatusItem {
    pub content_type: ContentType,
    pub content_id: ContentId,
    pub liked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub liked_at: Option<DateTime<Utc>>,
}

/// Response for GET /v1/likes/top
#[derive(Debug, Serialize, ToSchema)]
pub struct GetTopLikedResponse {
    /// Time window for the leaderboard
    pub window: String,
    /// Content type filter (if specified)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_type: Option<ContentType>,
    /// Top liked items
    pub items: Vec<TopLikedItem>,
}

/// Response for GET /health/ready
#[derive(Debug, Serialize, ToSchema)]
pub struct HealthReadyResponse {
    /// Overall health status
    pub status: String,
    /// Individual health checks
    pub checks: HealthChecks,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HealthChecks {
    pub database: HealthCheckResult,
    pub redis: HealthCheckResult,
    pub content_apis: HealthCheckResult,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HealthCheckResult {
    /// Status: "up" or "down"
    pub status: String,
    /// Error message if status is "down"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}
