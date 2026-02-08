//! Core domain types
//!
//! Defines the fundamental types used throughout the application.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

/// Supported content types for likes
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ContentType {
    Post,
    BonusHunter,
    TopPicks,
}

impl ContentType {
    /// Parse content type from string
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "post" => Some(Self::Post),
            "bonus_hunter" => Some(Self::BonusHunter),
            "top_picks" => Some(Self::TopPicks),
            _ => None,
        }
    }

    /// Convert to string representation
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Post => "post",
            Self::BonusHunter => "bonus_hunter",
            Self::TopPicks => "top_picks",
        }
    }
}

impl std::fmt::Display for ContentType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl std::str::FromStr for ContentType {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_str(s).ok_or(())
    }
}

/// Time windows for leaderboard queries
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum TimeWindow {
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
    #[serde(rename = "30d")]
    Month,
    #[serde(rename = "all")]
    All,
}

impl TimeWindow {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "24h" => Some(Self::Day),
            "7d" => Some(Self::Week),
            "30d" => Some(Self::Month),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Day => "24h",
            Self::Week => "7d",
            Self::Month => "30d",
            Self::All => "all",
        }
    }

    /// Get the duration for this time window
    pub fn duration(&self) -> Option<chrono::Duration> {
        match self {
            Self::Day => Some(chrono::Duration::hours(24)),
            Self::Week => Some(chrono::Duration::days(7)),
            Self::Month => Some(chrono::Duration::days(30)),
            Self::All => None,
        }
    }
}

impl std::fmt::Display for TimeWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// A user identifier
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UserId(pub String);

impl UserId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for UserId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A content identifier (UUID v4)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[schema(value_type = String, format = "uuid", example = "a1b2c3d4-e5f6-7890-abcd-ef1234567890")]
pub struct ContentId(pub Uuid);

impl ContentId {
    pub fn new(id: Uuid) -> Self {
        Self(id)
    }

    pub fn parse(s: &str) -> Option<Self> {
        Uuid::parse_str(s).ok().map(Self)
    }
}

impl std::fmt::Display for ContentId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A like record
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Like {
    pub id: Uuid,
    pub user_id: UserId,
    pub content_type: ContentType,
    pub content_id: ContentId,
    pub created_at: DateTime<Utc>,
}

/// Like count for a content item
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LikeCount {
    pub content_type: ContentType,
    pub content_id: ContentId,
    pub count: i64,
}

/// Content item reference for batch operations
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContentItem {
    pub content_type: ContentType,
    pub content_id: ContentId,
}

/// Like status for a user on a content item
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LikeStatus {
    pub content_type: ContentType,
    pub content_id: ContentId,
    pub liked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub liked_at: Option<DateTime<Utc>>,
}

/// Pagination cursor for user likes
/// Encodes the timestamp and ID of the last item for stable cursor-based pagination
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LikeCursor {
    /// Timestamp of the last item
    pub timestamp: DateTime<Utc>,
    /// ID of the last item
    pub id: Uuid,
}

impl LikeCursor {
    /// Encode cursor to base64 string
    pub fn encode(&self) -> String {
        let json = serde_json::to_string(self).unwrap_or_default();
        base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, json)
    }

    /// Decode cursor from base64 string
    pub fn decode(s: &str) -> Option<Self> {
        let json = base64::Engine::decode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, s).ok()?;
        let json_str = String::from_utf8(json).ok()?;
        serde_json::from_str(&json_str).ok()
    }
}

/// Paginated list of user likes
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserLikesPage {
    pub items: Vec<UserLikeItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

/// A single item in the user's likes list
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UserLikeItem {
    pub content_type: ContentType,
    pub content_id: ContentId,
    pub liked_at: DateTime<Utc>,
}

/// SSE event types
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "lowercase")]
pub enum LikeEvent {
    Like {
        user_id: UserId,
        count: i64,
        timestamp: DateTime<Utc>,
    },
    Unlike {
        user_id: UserId,
        count: i64,
        timestamp: DateTime<Utc>,
    },
    Heartbeat {
        timestamp: DateTime<Utc>,
    },
    Shutdown,
}

/// Authenticated user information from Profile API
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthenticatedUser {
    pub user_id: UserId,
    pub display_name: String,
}

/// Top liked content item
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TopLikedItem {
    pub content_type: ContentType,
    pub content_id: ContentId,
    pub count: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_content_type_from_str() {
        assert_eq!(ContentType::from_str("post"), Some(ContentType::Post));
        assert_eq!(ContentType::from_str("POST"), Some(ContentType::Post));
        assert_eq!(ContentType::from_str("bonus_hunter"), Some(ContentType::BonusHunter));
        assert_eq!(ContentType::from_str("top_picks"), Some(ContentType::TopPicks));
        assert_eq!(ContentType::from_str("unknown"), None);
    }

    #[test]
    fn test_time_window_from_str() {
        assert_eq!(TimeWindow::from_str("24h"), Some(TimeWindow::Day));
        assert_eq!(TimeWindow::from_str("7d"), Some(TimeWindow::Week));
        assert_eq!(TimeWindow::from_str("30d"), Some(TimeWindow::Month));
        assert_eq!(TimeWindow::from_str("all"), Some(TimeWindow::All));
        assert_eq!(TimeWindow::from_str("invalid"), None);
    }

    #[test]
    fn test_cursor_encode_decode() {
        let cursor = LikeCursor {
            timestamp: Utc::now(),
            id: Uuid::new_v4(),
        };
        
        let encoded = cursor.encode();
        let decoded = LikeCursor::decode(&encoded).unwrap();
        
        assert_eq!(cursor.id, decoded.id);
    }

    #[test]
    fn test_content_id_parse() {
        let uuid_str = "731b0395-4888-4822-b516-05b4b7bf2089";
        let content_id = ContentId::parse(uuid_str).unwrap();
        assert_eq!(content_id.to_string(), uuid_str);

        assert!(ContentId::parse("invalid").is_none());
    }
}
