//! Like repository trait definition

use async_trait::async_trait;
use chrono::{DateTime, Utc};

use crate::domain::{
    ContentId, ContentType, DomainResult, Like, LikeCount, LikeCursor, 
    TimeWindow, TopLikedItem, UserId, UserLikeItem,
};

/// Repository trait for like operations
#[async_trait]
pub trait LikeRepository: Send + Sync {
    /// Create a like. Returns (like, already_existed, new_count)
    async fn create_like(
        &self,
        user_id: &UserId,
        content_type: ContentType,
        content_id: ContentId,
    ) -> DomainResult<(Like, bool, i64)>;

    /// Delete a like. Returns (was_liked, new_count)
    async fn delete_like(
        &self,
        user_id: &UserId,
        content_type: ContentType,
        content_id: ContentId,
    ) -> DomainResult<(bool, i64)>;

    /// Get like count for a content item
    async fn get_like_count(
        &self,
        content_type: ContentType,
        content_id: ContentId,
    ) -> DomainResult<i64>;

    /// Get like counts for multiple content items
    async fn get_like_counts_batch(
        &self,
        items: &[(ContentType, ContentId)],
    ) -> DomainResult<Vec<LikeCount>>;

    /// Get like status for a user on a content item
    async fn get_like_status(
        &self,
        user_id: &UserId,
        content_type: ContentType,
        content_id: ContentId,
    ) -> DomainResult<Option<DateTime<Utc>>>;

    /// Get like statuses for a user on multiple content items
    async fn get_like_statuses_batch(
        &self,
        user_id: &UserId,
        items: &[(ContentType, ContentId)],
    ) -> DomainResult<Vec<(ContentType, ContentId, Option<DateTime<Utc>>)>>;

    /// Get user's likes with cursor-based pagination
    async fn get_user_likes(
        &self,
        user_id: &UserId,
        content_type: Option<ContentType>,
        cursor: Option<LikeCursor>,
        limit: usize,
    ) -> DomainResult<(Vec<UserLikeItem>, bool)>;

    /// Get top liked content within a time window
    async fn get_top_liked(
        &self,
        content_type: Option<ContentType>,
        window: TimeWindow,
        limit: usize,
    ) -> DomainResult<Vec<TopLikedItem>>;
}
