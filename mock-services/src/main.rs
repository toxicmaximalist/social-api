//! Mock services for Profile API, Bonus Hunter API, and Top Picks API

use std::collections::HashMap;
use std::env;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::{header, StatusCode},
    routing::get,
    Json, Router,
};
use serde::Serialize;
use tokio::net::TcpListener;
use tracing::{info, Level};
use tracing_subscriber::FmtSubscriber;
use uuid::Uuid;

// ==================== Profile API Mock ====================

#[derive(Clone)]
struct ProfileState {
    tokens: HashMap<String, UserInfo>,
}

#[derive(Clone, Serialize)]
struct UserInfo {
    user_id: String,
    display_name: String,
}

#[derive(Serialize)]
struct ValidateResponse {
    valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    user_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

async fn validate_token(
    State(state): State<Arc<ProfileState>>,
    headers: axum::http::HeaderMap,
) -> (StatusCode, Json<ValidateResponse>) {
    let auth_header = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok());

    let token = match auth_header {
        Some(h) if h.starts_with("Bearer ") => &h[7..],
        _ => {
            return (
                StatusCode::UNAUTHORIZED,
                Json(ValidateResponse {
                    valid: false,
                    user_id: None,
                    display_name: None,
                    error: Some("invalid_token".to_string()),
                }),
            );
        }
    };

    if let Some(user) = state.tokens.get(token) {
        (
            StatusCode::OK,
            Json(ValidateResponse {
                valid: true,
                user_id: Some(user.user_id.clone()),
                display_name: Some(user.display_name.clone()),
                error: None,
            }),
        )
    } else {
        (
            StatusCode::UNAUTHORIZED,
            Json(ValidateResponse {
                valid: false,
                user_id: None,
                display_name: None,
                error: Some("invalid_token".to_string()),
            }),
        )
    }
}

fn create_profile_state() -> ProfileState {
    let mut tokens = HashMap::new();
    
    // Pre-configured test tokens
    tokens.insert(
        "tok_user_1".to_string(),
        UserInfo {
            user_id: "usr_550e8400-e29b-41d4-a716-446655440001".to_string(),
            display_name: "Test User 1".to_string(),
        },
    );
    tokens.insert(
        "tok_user_2".to_string(),
        UserInfo {
            user_id: "usr_550e8400-e29b-41d4-a716-446655440002".to_string(),
            display_name: "Test User 2".to_string(),
        },
    );
    tokens.insert(
        "tok_user_3".to_string(),
        UserInfo {
            user_id: "usr_550e8400-e29b-41d4-a716-446655440003".to_string(),
            display_name: "Test User 3".to_string(),
        },
    );
    tokens.insert(
        "tok_user_4".to_string(),
        UserInfo {
            user_id: "usr_550e8400-e29b-41d4-a716-446655440004".to_string(),
            display_name: "Test User 4".to_string(),
        },
    );
    tokens.insert(
        "tok_user_5".to_string(),
        UserInfo {
            user_id: "usr_550e8400-e29b-41d4-a716-446655440005".to_string(),
            display_name: "Test User 5".to_string(),
        },
    );

    ProfileState { tokens }
}

// ==================== Content API Mock ====================

#[derive(Clone)]
struct ContentState {
    content_type: String,
    valid_ids: Vec<Uuid>,
}

#[derive(Serialize)]
struct ContentResponse {
    id: String,
    exists: bool,
    title: String,
    content_type: String,
}

async fn get_content(
    State(state): State<Arc<ContentState>>,
    Path(content_id): Path<String>,
) -> Result<Json<ContentResponse>, StatusCode> {
    let id = Uuid::parse_str(&content_id).map_err(|_| StatusCode::BAD_REQUEST)?;

    if state.valid_ids.contains(&id) {
        Ok(Json(ContentResponse {
            id: content_id,
            exists: true,
            title: format!("Test {} Content", state.content_type),
            content_type: state.content_type.clone(),
        }))
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

async fn health() -> StatusCode {
    StatusCode::OK
}

fn create_content_state(content_type: &str) -> ContentState {
    // Pre-seeded valid UUIDs for each content type
    let valid_ids = vec![
        Uuid::parse_str("a1b2c3d4-e5f6-7890-abcd-ef1234567890").unwrap(),
        Uuid::parse_str("b2c3d4e5-f6a7-8901-bcde-f12345678901").unwrap(),
        Uuid::parse_str("c3d4e5f6-a7b8-9012-cdef-123456789012").unwrap(),
        Uuid::parse_str("d4e5f6a7-b8c9-0123-defa-234567890123").unwrap(),
        Uuid::parse_str("e5f6a7b8-c9d0-1234-efab-345678901234").unwrap(),
    ];

    ContentState {
        content_type: content_type.to_string(),
        valid_ids,
    }
}

// ==================== Service Runners ====================

async fn run_profile_api(port: u16) {
    let state = Arc::new(create_profile_state());
    
    let app = Router::new()
        .route("/v1/auth/validate", get(validate_token))
        .route("/health", get(health))
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = TcpListener::bind(addr).await.unwrap();
    
    info!(port, "Profile API mock listening");
    
    axum::serve(listener, app).await.unwrap();
}

async fn run_content_api(port: u16, content_type: &str) {
    let state = Arc::new(create_content_state(content_type));
    
    let app = Router::new()
        .route("/v1/content/:content_id", get(get_content))
        .route("/health", get(health))
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = TcpListener::bind(addr).await.unwrap();
    
    info!(port, content_type, "Content API mock listening");
    
    axum::serve(listener, app).await.unwrap();
}

#[tokio::main]
async fn main() {
    // Initialize logging
    let subscriber = FmtSubscriber::builder()
        .with_max_level(Level::INFO)
        .json()
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    // Determine which service to run based on environment variable
    let service_type = env::var("MOCK_SERVICE_TYPE").unwrap_or_else(|_| "profile".to_string());
    let port: u16 = env::var("PORT")
        .unwrap_or_else(|_| "8080".to_string())
        .parse()
        .unwrap_or(8080);

    match service_type.as_str() {
        "profile" => {
            info!("Starting Profile API mock");
            run_profile_api(port).await;
        }
        "bonus_hunter" => {
            info!("Starting Bonus Hunter API mock");
            run_content_api(port, "bonus_hunter").await;
        }
        "top_picks" => {
            info!("Starting Top Picks API mock");
            run_content_api(port, "top_picks").await;
        }
        _ => {
            eprintln!("Unknown service type: {}. Use 'profile', 'bonus_hunter', or 'top_picks'", service_type);
            std::process::exit(1);
        }
    }
}
