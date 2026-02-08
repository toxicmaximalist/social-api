pub mod api;
pub mod cache;
pub mod clients;
pub mod config;
pub mod domain;
pub mod logging;
pub mod metrics;
pub mod repository;
pub mod shutdown;
pub mod sse;

use std::sync::Arc;

use anyhow::Result;
use sqlx::postgres::PgPoolOptions;
use tracing::info;

use crate::cache::CacheService;
use crate::clients::content::ContentValidatorRegistry;
use crate::clients::profile::ProfileClient;
use crate::config::Config;
use crate::repository::PostgresLikeRepository;
use crate::sse::SseBroadcaster;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub db: sqlx::PgPool,
    pub cache: Arc<CacheService>,
    pub content_validator: Arc<ContentValidatorRegistry>,
    pub profile_client: Arc<ProfileClient>,
    pub like_repository: Arc<PostgresLikeRepository>,
    pub sse_broadcaster: Arc<SseBroadcaster>,
}

impl AppState {
    pub async fn new(config: Config) -> Result<Self> {
        let config = Arc::new(config);

        let db = PgPoolOptions::new()
            .max_connections(config.db_max_connections)
            .min_connections(config.db_min_connections)
            .acquire_timeout(std::time::Duration::from_secs(config.db_acquire_timeout_secs))
            .connect(&config.database_url)
            .await?;

        // Run migrations
        sqlx::migrate!("./migrations").run(&db).await?;
        info!("Database migrations completed");

        let cache = Arc::new(CacheService::new(&config).await?);
        info!("Redis cache initialized");

        let content_validator = Arc::new(ContentValidatorRegistry::new(&config)?);
        info!("Content validator registry initialized");

        let profile_client = Arc::new(ProfileClient::new(&config)?);
        info!("Profile client initialized");

        let like_repository = Arc::new(PostgresLikeRepository::new(db.clone()));
        let sse_broadcaster = Arc::new(SseBroadcaster::new());

        Ok(Self {
            config,
            db,
            cache,
            content_validator,
            profile_client,
            like_repository,
            sse_broadcaster,
        })
    }
}

pub async fn run() -> Result<()> {
    dotenvy::dotenv().ok();
    
    let config = Config::from_env()?;
    
    logging::init(&config)?;

    info!(
        version = env!("CARGO_PKG_VERSION"),
        "Starting Social API"
    );

    metrics::init()?;

    let state = AppState::new(config.clone()).await?;

    let app = api::router(state.clone());

    let addr = format!("0.0.0.0:{}", config.http_port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    info!(address = %addr, "Server listening");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown::shutdown_signal(state))
        .await?;

    info!("Server shutdown complete");
    Ok(())
}
