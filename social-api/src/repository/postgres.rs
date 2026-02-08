//! PostgreSQL implementation of LikeRepository

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use tracing::{error, instrument};
use uuid::Uuid;

use crate::domain::{
    ContentId, ContentType, DomainError, DomainResult, Like, LikeCount, 
    LikeCursor, TimeWindow, TopLikedItem, UserId, UserLikeItem,
};

use super::LikeRepository;

/// PostgreSQL implementation of the like repository
#[derive(Clone)]
pub struct PostgresLikeRepository {
    pool: PgPool,
}

impl PostgresLikeRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl LikeRepository for PostgresLikeRepository {
    #[instrument(skip(self), fields(user_id = %user_id, content_type = %content_type, content_id = %content_id))]
    async fn create_like(
        &self,
        user_id: &UserId,
        content_type: ContentType,
        content_id: ContentId,
    ) -> DomainResult<(Like, bool, i64)> {
        let mut tx = self.pool.begin().await.map_err(|e| {
            error!(error = %e, "Failed to begin transaction");
            DomainError::Internal(format!("Database error: {}", e))
        })?;

        // Try to insert the like, returning existing if already present
        let existing = sqlx::query_as::<_, (Uuid, DateTime<Utc>)>(
            r#"
            SELECT id, created_at 
            FROM likes 
            WHERE user_id = $1 AND content_type = $2 AND content_id = $3
            "#
        )
        .bind(user_id.as_str())
        .bind(content_type.as_str())
        .bind(content_id.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| {
            error!(error = %e, "Failed to check existing like");
            DomainError::Internal(format!("Database error: {}", e))
        })?;

        let (like, already_existed) = if let Some((id, created_at)) = existing {
            // Like already exists - idempotent success
            let like = Like {
                id,
                user_id: user_id.clone(),
                content_type,
                content_id,
                created_at,
            };
            (like, true)
        } else {
            // Insert new like
            let id = Uuid::new_v4();
            let created_at = Utc::now();
            
            sqlx::query(
                r#"
                INSERT INTO likes (id, user_id, content_type, content_id, created_at)
                VALUES ($1, $2, $3, $4, $5)
                "#
            )
            .bind(id)
            .bind(user_id.as_str())
            .bind(content_type.as_str())
            .bind(content_id.0)
            .bind(created_at)
            .execute(&mut *tx)
            .await
            .map_err(|e| {
                error!(error = %e, "Failed to insert like");
                DomainError::Internal(format!("Database error: {}", e))
            })?;

            // Update like_counts atomically
            sqlx::query(
                r#"
                INSERT INTO like_counts (content_type, content_id, count, updated_at)
                VALUES ($1, $2, 1, NOW())
                ON CONFLICT (content_type, content_id) 
                DO UPDATE SET count = like_counts.count + 1, updated_at = NOW()
                "#
            )
            .bind(content_type.as_str())
            .bind(content_id.0)
            .execute(&mut *tx)
            .await
            .map_err(|e| {
                error!(error = %e, "Failed to update like count");
                DomainError::Internal(format!("Database error: {}", e))
            })?;

            let like = Like {
                id,
                user_id: user_id.clone(),
                content_type,
                content_id,
                created_at,
            };
            (like, false)
        };

        // Get current count
        let count = sqlx::query_scalar::<_, i64>(
            r#"
            SELECT COALESCE(count, 0) 
            FROM like_counts 
            WHERE content_type = $1 AND content_id = $2
            "#
        )
        .bind(content_type.as_str())
        .bind(content_id.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| {
            error!(error = %e, "Failed to get like count");
            DomainError::Internal(format!("Database error: {}", e))
        })?
        .unwrap_or(0);

        tx.commit().await.map_err(|e| {
            error!(error = %e, "Failed to commit transaction");
            DomainError::Internal(format!("Database error: {}", e))
        })?;

        Ok((like, already_existed, count))
    }

    #[instrument(skip(self), fields(user_id = %user_id, content_type = %content_type, content_id = %content_id))]
    async fn delete_like(
        &self,
        user_id: &UserId,
        content_type: ContentType,
        content_id: ContentId,
    ) -> DomainResult<(bool, i64)> {
        let mut tx = self.pool.begin().await.map_err(|e| {
            error!(error = %e, "Failed to begin transaction");
            DomainError::Internal(format!("Database error: {}", e))
        })?;

        // Try to delete the like
        let result = sqlx::query(
            r#"
            DELETE FROM likes 
            WHERE user_id = $1 AND content_type = $2 AND content_id = $3
            "#
        )
        .bind(user_id.as_str())
        .bind(content_type.as_str())
        .bind(content_id.0)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            error!(error = %e, "Failed to delete like");
            DomainError::Internal(format!("Database error: {}", e))
        })?;

        let was_liked = result.rows_affected() > 0;

        if was_liked {
            // Update like_counts atomically
            sqlx::query(
                r#"
                UPDATE like_counts 
                SET count = GREATEST(count - 1, 0), updated_at = NOW()
                WHERE content_type = $1 AND content_id = $2
                "#
            )
            .bind(content_type.as_str())
            .bind(content_id.0)
            .execute(&mut *tx)
            .await
            .map_err(|e| {
                error!(error = %e, "Failed to update like count");
                DomainError::Internal(format!("Database error: {}", e))
            })?;
        }

        // Get current count
        let count = sqlx::query_scalar::<_, i64>(
            r#"
            SELECT COALESCE(count, 0) 
            FROM like_counts 
            WHERE content_type = $1 AND content_id = $2
            "#
        )
        .bind(content_type.as_str())
        .bind(content_id.0)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| {
            error!(error = %e, "Failed to get like count");
            DomainError::Internal(format!("Database error: {}", e))
        })?
        .unwrap_or(0);

        tx.commit().await.map_err(|e| {
            error!(error = %e, "Failed to commit transaction");
            DomainError::Internal(format!("Database error: {}", e))
        })?;

        Ok((was_liked, count))
    }

    #[instrument(skip(self), fields(content_type = %content_type, content_id = %content_id))]
    async fn get_like_count(
        &self,
        content_type: ContentType,
        content_id: ContentId,
    ) -> DomainResult<i64> {
        let count = sqlx::query_scalar::<_, i64>(
            r#"
            SELECT COALESCE(count, 0) 
            FROM like_counts 
            WHERE content_type = $1 AND content_id = $2
            "#
        )
        .bind(content_type.as_str())
        .bind(content_id.0)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| {
            error!(error = %e, "Failed to get like count");
            DomainError::Internal(format!("Database error: {}", e))
        })?
        .unwrap_or(0);

        Ok(count)
    }

    #[instrument(skip(self, items), fields(item_count = items.len()))]
    async fn get_like_counts_batch(
        &self,
        items: &[(ContentType, ContentId)],
    ) -> DomainResult<Vec<LikeCount>> {
        if items.is_empty() {
            return Ok(vec![]);
        }

        // Build a query with all items
        let content_types: Vec<String> = items.iter().map(|(ct, _)| ct.as_str().to_string()).collect();
        let content_ids: Vec<Uuid> = items.iter().map(|(_, ci)| ci.0).collect();

        let rows = sqlx::query_as::<_, (String, Uuid, i64)>(
            r#"
            SELECT content_type, content_id, COALESCE(count, 0) as count
            FROM like_counts
            WHERE (content_type, content_id) IN (
                SELECT unnest($1::text[]), unnest($2::uuid[])
            )
            "#
        )
        .bind(&content_types)
        .bind(&content_ids)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| {
            error!(error = %e, "Failed to get batch like counts");
            DomainError::Internal(format!("Database error: {}", e))
        })?;

        // Create a map for quick lookup
        let mut count_map: std::collections::HashMap<(String, Uuid), i64> = 
            rows.into_iter().map(|(ct, ci, count)| ((ct, ci), count)).collect();

        // Return in same order as input, with 0 for missing items
        let results = items
            .iter()
            .map(|(ct, ci)| {
                let count = count_map
                    .remove(&(ct.as_str().to_string(), ci.0))
                    .unwrap_or(0);
                LikeCount {
                    content_type: *ct,
                    content_id: *ci,
                    count,
                }
            })
            .collect();

        Ok(results)
    }

    #[instrument(skip(self), fields(user_id = %user_id, content_type = %content_type, content_id = %content_id))]
    async fn get_like_status(
        &self,
        user_id: &UserId,
        content_type: ContentType,
        content_id: ContentId,
    ) -> DomainResult<Option<DateTime<Utc>>> {
        let created_at = sqlx::query_scalar::<_, DateTime<Utc>>(
            r#"
            SELECT created_at 
            FROM likes 
            WHERE user_id = $1 AND content_type = $2 AND content_id = $3
            "#
        )
        .bind(user_id.as_str())
        .bind(content_type.as_str())
        .bind(content_id.0)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| {
            error!(error = %e, "Failed to get like status");
            DomainError::Internal(format!("Database error: {}", e))
        })?;

        Ok(created_at)
    }

    #[instrument(skip(self, items), fields(user_id = %user_id, item_count = items.len()))]
    async fn get_like_statuses_batch(
        &self,
        user_id: &UserId,
        items: &[(ContentType, ContentId)],
    ) -> DomainResult<Vec<(ContentType, ContentId, Option<DateTime<Utc>>)>> {
        if items.is_empty() {
            return Ok(vec![]);
        }

        let content_types: Vec<String> = items.iter().map(|(ct, _)| ct.as_str().to_string()).collect();
        let content_ids: Vec<Uuid> = items.iter().map(|(_, ci)| ci.0).collect();

        let rows = sqlx::query_as::<_, (String, Uuid, DateTime<Utc>)>(
            r#"
            SELECT content_type, content_id, created_at
            FROM likes
            WHERE user_id = $1 AND (content_type, content_id) IN (
                SELECT unnest($2::text[]), unnest($3::uuid[])
            )
            "#
        )
        .bind(user_id.as_str())
        .bind(&content_types)
        .bind(&content_ids)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| {
            error!(error = %e, "Failed to get batch like statuses");
            DomainError::Internal(format!("Database error: {}", e))
        })?;

        // Create a map for quick lookup
        let mut status_map: std::collections::HashMap<(String, Uuid), DateTime<Utc>> = 
            rows.into_iter().map(|(ct, ci, ts)| ((ct, ci), ts)).collect();

        // Return in same order as input
        let results = items
            .iter()
            .map(|(ct, ci)| {
                let liked_at = status_map.remove(&(ct.as_str().to_string(), ci.0));
                (*ct, *ci, liked_at)
            })
            .collect();

        Ok(results)
    }

    #[instrument(skip(self), fields(user_id = %user_id, content_type = ?content_type, limit = limit))]
    async fn get_user_likes(
        &self,
        user_id: &UserId,
        content_type: Option<ContentType>,
        cursor: Option<LikeCursor>,
        limit: usize,
    ) -> DomainResult<(Vec<UserLikeItem>, bool)> {
        // Fetch one extra to determine if there are more results
        let fetch_limit = limit + 1;

        let rows = if let Some(cursor) = cursor {
            // With cursor: get items older than cursor
            if let Some(ct) = content_type {
                sqlx::query_as::<_, (String, Uuid, DateTime<Utc>)>(
                    r#"
                    SELECT content_type, content_id, created_at
                    FROM likes
                    WHERE user_id = $1 
                      AND content_type = $2
                      AND (created_at, id) < ($3, $4)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $5
                    "#
                )
                .bind(user_id.as_str())
                .bind(ct.as_str())
                .bind(cursor.timestamp)
                .bind(cursor.id)
                .bind(fetch_limit as i64)
                .fetch_all(&self.pool)
                .await
            } else {
                sqlx::query_as::<_, (String, Uuid, DateTime<Utc>)>(
                    r#"
                    SELECT content_type, content_id, created_at
                    FROM likes
                    WHERE user_id = $1 
                      AND (created_at, id) < ($2, $3)
                    ORDER BY created_at DESC, id DESC
                    LIMIT $4
                    "#
                )
                .bind(user_id.as_str())
                .bind(cursor.timestamp)
                .bind(cursor.id)
                .bind(fetch_limit as i64)
                .fetch_all(&self.pool)
                .await
            }
        } else {
            // Without cursor: get first page
            if let Some(ct) = content_type {
                sqlx::query_as::<_, (String, Uuid, DateTime<Utc>)>(
                    r#"
                    SELECT content_type, content_id, created_at
                    FROM likes
                    WHERE user_id = $1 AND content_type = $2
                    ORDER BY created_at DESC, id DESC
                    LIMIT $3
                    "#
                )
                .bind(user_id.as_str())
                .bind(ct.as_str())
                .bind(fetch_limit as i64)
                .fetch_all(&self.pool)
                .await
            } else {
                sqlx::query_as::<_, (String, Uuid, DateTime<Utc>)>(
                    r#"
                    SELECT content_type, content_id, created_at
                    FROM likes
                    WHERE user_id = $1
                    ORDER BY created_at DESC, id DESC
                    LIMIT $2
                    "#
                )
                .bind(user_id.as_str())
                .bind(fetch_limit as i64)
                .fetch_all(&self.pool)
                .await
            }
        }
        .map_err(|e| {
            error!(error = %e, "Failed to get user likes");
            DomainError::Internal(format!("Database error: {}", e))
        })?;

        let has_more = rows.len() > limit;
        let items: Vec<UserLikeItem> = rows
            .into_iter()
            .take(limit)
            .map(|(ct, ci, created_at)| UserLikeItem {
                content_type: ContentType::from_str(&ct).unwrap_or(ContentType::Post),
                content_id: ContentId(ci),
                liked_at: created_at,
            })
            .collect();

        Ok((items, has_more))
    }

    #[instrument(skip(self), fields(content_type = ?content_type, window = %window, limit = limit))]
    async fn get_top_liked(
        &self,
        content_type: Option<ContentType>,
        window: TimeWindow,
        limit: usize,
    ) -> DomainResult<Vec<TopLikedItem>> {
        let rows = match window {
            TimeWindow::All => {
                // For "all time", use the pre-computed counts
                if let Some(ct) = content_type {
                    sqlx::query_as::<_, (String, Uuid, i64)>(
                        r#"
                        SELECT content_type, content_id, count
                        FROM like_counts
                        WHERE content_type = $1 AND count > 0
                        ORDER BY count DESC
                        LIMIT $2
                        "#
                    )
                    .bind(ct.as_str())
                    .bind(limit as i64)
                    .fetch_all(&self.pool)
                    .await
                } else {
                    sqlx::query_as::<_, (String, Uuid, i64)>(
                        r#"
                        SELECT content_type, content_id, count
                        FROM like_counts
                        WHERE count > 0
                        ORDER BY count DESC
                        LIMIT $1
                        "#
                    )
                    .bind(limit as i64)
                    .fetch_all(&self.pool)
                    .await
                }
            }
            _ => {
                // For time-windowed queries, compute from likes table
                let since = Utc::now() - window.duration().unwrap();
                if let Some(ct) = content_type {
                    sqlx::query_as::<_, (String, Uuid, i64)>(
                        r#"
                        SELECT content_type, content_id, COUNT(*) as count
                        FROM likes
                        WHERE content_type = $1 AND created_at >= $2
                        GROUP BY content_type, content_id
                        ORDER BY count DESC
                        LIMIT $3
                        "#
                    )
                    .bind(ct.as_str())
                    .bind(since)
                    .bind(limit as i64)
                    .fetch_all(&self.pool)
                    .await
                } else {
                    sqlx::query_as::<_, (String, Uuid, i64)>(
                        r#"
                        SELECT content_type, content_id, COUNT(*) as count
                        FROM likes
                        WHERE created_at >= $1
                        GROUP BY content_type, content_id
                        ORDER BY count DESC
                        LIMIT $2
                        "#
                    )
                    .bind(since)
                    .bind(limit as i64)
                    .fetch_all(&self.pool)
                    .await
                }
            }
        }
        .map_err(|e| {
            error!(error = %e, "Failed to get top liked");
            DomainError::Internal(format!("Database error: {}", e))
        })?;

        let items = rows
            .into_iter()
            .map(|(ct, ci, count)| TopLikedItem {
                content_type: ContentType::from_str(&ct).unwrap_or(ContentType::Post),
                content_id: ContentId(ci),
                count,
            })
            .collect();

        Ok(items)
    }
}
