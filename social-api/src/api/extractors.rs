//! Request extractors for authentication and validation

use axum::{
    async_trait,
    extract::{FromRef, FromRequestParts, Path},
    http::{request::Parts, header},
};
use tracing::debug;

use crate::domain::{AuthenticatedUser, ContentId, ContentType, DomainError};
use crate::AppState;

/// Extractor for authenticated user from Bearer token
pub struct Auth(pub AuthenticatedUser);

#[async_trait]
impl<S> FromRequestParts<S> for Auth
where
    AppState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = DomainError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let state = AppState::from_ref(state);
        
        // Extract Authorization header
        let auth_header = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|h| h.to_str().ok())
            .ok_or_else(|| DomainError::Unauthorized("Missing Authorization header".to_string()))?;

        // Parse Bearer token
        let token = auth_header
            .strip_prefix("Bearer ")
            .ok_or_else(|| DomainError::Unauthorized("Invalid Authorization format".to_string()))?;

        // Validate token
        let user = state.profile_client.validate_token(token).await?;
        
        debug!(user_id = %user.user_id, "User authenticated");
        
        Ok(Auth(user))
    }
}

/// Extractor for optional authentication
pub struct OptionalAuth(pub Option<AuthenticatedUser>);

#[async_trait]
impl<S> FromRequestParts<S> for OptionalAuth
where
    AppState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match Auth::from_request_parts(parts, state).await {
            Ok(Auth(user)) => Ok(OptionalAuth(Some(user))),
            Err(_) => Ok(OptionalAuth(None)),
        }
    }
}

/// Extractor for content type from path
pub struct ValidContentType(pub ContentType);

#[async_trait]
impl<S> FromRequestParts<S> for ValidContentType
where
    S: Send + Sync,
{
    type Rejection = DomainError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let Path(content_type_str): Path<String> = Path::from_request_parts(parts, _state)
            .await
            .map_err(|_| DomainError::ContentTypeUnknown("missing".to_string()))?;

        let content_type = ContentType::from_str(&content_type_str)
            .ok_or_else(|| DomainError::ContentTypeUnknown(content_type_str))?;

        Ok(ValidContentType(content_type))
    }
}

/// Extractor for content ID from path
pub struct ValidContentId(pub ContentId);

#[async_trait]
impl<S> FromRequestParts<S> for ValidContentId
where
    S: Send + Sync,
{
    type Rejection = DomainError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let Path(content_id_str): Path<String> = Path::from_request_parts(parts, _state)
            .await
            .map_err(|_| DomainError::InvalidContentId("missing".to_string()))?;

        let content_id = ContentId::parse(&content_id_str)
            .ok_or_else(|| DomainError::InvalidContentId(content_id_str))?;

        Ok(ValidContentId(content_id))
    }
}

/// Parse and validate content type from string
pub fn parse_content_type(s: &str) -> Result<ContentType, DomainError> {
    ContentType::from_str(s)
        .ok_or_else(|| DomainError::ContentTypeUnknown(s.to_string()))
}

/// Parse and validate content ID from string
pub fn parse_content_id(s: &str) -> Result<ContentId, DomainError> {
    ContentId::parse(s)
        .ok_or_else(|| DomainError::InvalidContentId(s.to_string()))
}
