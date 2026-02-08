# Social API - Rust Microservice

A production-grade Rust microservice for social interactions (likes) built for BeInCrypto's content platform.

## Features

- **Like/Unlike Operations**: Idempotent like/unlike with atomic count updates
- **Batch Operations**: High-performance batch endpoints for listing pages
- **Real-time Updates**: SSE streaming for live like count updates
- **Leaderboards**: Time-windowed rankings (24h, 7d, 30d, all-time)
- **Multi-layer Caching**: Redis caching with stampede prevention
- **Circuit Breaker**: Fault-tolerant external service integration
- **Rate Limiting**: Per-user and per-IP rate limiting
- **Observability**: Structured JSON logging, Prometheus metrics, health checks

## Architecture

```
┌─────────────────────────────────────────────────────────────┐
│                        HTTP Layer                            │
│  ┌─────────┐ ┌──────────┐ ┌────────────┐ ┌──────────────┐  │
│  │ Routes  │ │Middleware│ │ Extractors │ │   Handlers   │  │
│  └─────────┘ └──────────┘ └────────────┘ └──────────────┘  │
└─────────────────────────────────────────────────────────────┘
                              │
┌─────────────────────────────────────────────────────────────┐
│                      Domain Layer                            │
│  ┌─────────┐ ┌──────────┐ ┌────────────┐                   │
│  │  Types  │ │  Errors  │ │   Logic    │                   │
│  └─────────┘ └──────────┘ └────────────┘                   │
└─────────────────────────────────────────────────────────────┘
                              │
┌─────────────────────────────────────────────────────────────┐
│                   Infrastructure Layer                       │
│  ┌─────────────┐ ┌─────────────┐ ┌─────────────────────┐   │
│  │ Repository  │ │    Cache    │ │  External Clients   │   │
│  │ (PostgreSQL)│ │   (Redis)   │ │  (Circuit Breaker)  │   │
│  └─────────────┘ └─────────────┘ └─────────────────────┘   │
└─────────────────────────────────────────────────────────────┘
```

### Design Decisions

1. **Separate `like_counts` Table**: O(1) count reads vs O(N) COUNT(*) aggregates. Trade-off: slight write overhead for atomic updates.

2. **Cursor-based Pagination**: More stable than offset-based pagination for real-time data. Prevents duplicate/missed items when data changes between requests.

3. **Singleflight Pattern**: Prevents cache stampede when multiple requests hit the same uncached key simultaneously.

4. **Content Validator Registry**: Adding new content types requires only configuration changes, no code modifications.

5. **Transport-agnostic Service Layer**: Business logic is separated from HTTP transport, enabling future gRPC migration.

## Quick Start

```bash
# Start all services
docker compose up --build

# Verify health
curl -s http://localhost:8080/health/ready | jq .

# Get like count (public)
curl -s http://localhost:8080/v1/likes/post/731b0395-4888-4822-b516-05b4b7bf2089/count | jq .

# Like content (authenticated)
curl -X POST http://localhost:8080/v1/likes \
  -H "Authorization: Bearer tok_user_1" \
  -H "Content-Type: application/json" \
  -d '{"content_type":"post","content_id":"731b0395-4888-4822-b516-05b4b7bf2089"}' | jq .

# Unlike content
curl -X DELETE http://localhost:8080/v1/likes/post/731b0395-4888-4822-b516-05b4b7bf2089 \
  -H "Authorization: Bearer tok_user_1" | jq .

# Batch get counts
curl -X POST http://localhost:8080/v1/likes/batch/counts \
  -H "Content-Type: application/json" \
  -d '{"items":[{"content_type":"post","content_id":"731b0395-4888-4822-b516-05b4b7bf2089"}]}' | jq .

# Get user's likes
curl -s http://localhost:8080/v1/likes/user \
  -H "Authorization: Bearer tok_user_1" | jq .

# Get top liked content
curl -s "http://localhost:8080/v1/likes/top?window=7d&limit=10" | jq .

# SSE stream (in another terminal)
curl -N http://localhost:8080/v1/likes/stream?content_type=post&content_id=731b0395-4888-4822-b516-05b4b7bf2089
```

## API Reference

### Endpoints

| Method | Path | Auth | Description |
|--------|------|------|-------------|
| POST | `/v1/likes` | Required | Like content |
| DELETE | `/v1/likes/{type}/{id}` | Required | Unlike content |
| GET | `/v1/likes/{type}/{id}/count` | Public | Get like count |
| GET | `/v1/likes/{type}/{id}/status` | Required | Get like status |
| GET | `/v1/likes/user` | Required | Get user's likes |
| POST | `/v1/likes/batch/counts` | Public | Batch get counts |
| POST | `/v1/likes/batch/statuses` | Required | Batch get statuses |
| GET | `/v1/likes/top` | Public | Get top liked |
| GET | `/v1/likes/stream` | Public | SSE event stream |
| GET | `/health/live` | Public | Liveness probe |
| GET | `/health/ready` | Public | Readiness probe |
| GET | `/metrics` | Public | Prometheus metrics |

### Test Tokens

| Token | User ID |
|-------|---------|
| `tok_user_1` | `usr_550e8400-e29b-41d4-a716-446655440001` |
| `tok_user_2` | `usr_550e8400-e29b-41d4-a716-446655440002` |
| `tok_user_3` | `usr_550e8400-e29b-41d4-a716-446655440003` |
| `tok_user_4` | `usr_550e8400-e29b-41d4-a716-446655440004` |
| `tok_user_5` | `usr_550e8400-e29b-41d4-a716-446655440005` |

### Test Content IDs

**Post API (live)**:
- `731b0395-4888-4822-b516-05b4b7bf2089`
- `9601c044-6130-4ee5-a155-96570e05a02f`
- `933dde0f-4744-4a66-9a38-bf5cb1f67553`

**Mock Content APIs**:
- `a1b2c3d4-e5f6-7890-abcd-ef1234567890`
- `b2c3d4e5-f6a7-8901-bcde-f12345678901`
- `c3d4e5f6-a7b8-9012-cdef-123456789012`

## Configuration

All configuration via environment variables:

```bash
# Required
DATABASE_URL=postgres://social:social_password@postgres:5432/social_api
REDIS_URL=redis://redis:6379
HTTP_PORT=8080
CONTENT_API_POST_URL=https://beincrypto.com/api/post/v1
CONTENT_API_BONUS_HUNTER_URL=http://mock-bonus-hunter-api:8081
CONTENT_API_TOP_PICKS_URL=http://mock-top-picks-api:8082
PROFILE_API_URL=http://mock-profile-api:8083

# Optional (with defaults)
LOG_LEVEL=info
RUST_LOG=social_api=debug
DB_MAX_CONNECTIONS=20
DB_MIN_CONNECTIONS=5
REDIS_POOL_SIZE=10
RATE_LIMIT_WRITE_PER_MINUTE=30
RATE_LIMIT_READ_PER_MINUTE=1000
CACHE_TTL_LIKE_COUNTS_SECS=300
CACHE_TTL_CONTENT_VALIDATION_SECS=3600
CIRCUIT_BREAKER_FAILURE_THRESHOLD=5
CIRCUIT_BREAKER_RECOVERY_TIMEOUT_SECS=30
SSE_HEARTBEAT_INTERVAL_SECS=15
SHUTDOWN_TIMEOUT_SECS=30
```

## Database Schema

```sql
-- Individual like records
CREATE TABLE likes (
    id UUID PRIMARY KEY,
    user_id VARCHAR(255) NOT NULL,
    content_type VARCHAR(50) NOT NULL,
    content_id UUID NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    UNIQUE(user_id, content_type, content_id)
);

-- Pre-computed like counts for O(1) reads
CREATE TABLE like_counts (
    content_type VARCHAR(50) NOT NULL,
    content_id UUID NOT NULL,
    count BIGINT NOT NULL DEFAULT 0,
    updated_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (content_type, content_id)
);
```

### Indexes

- `(user_id, created_at DESC, id DESC)` - User likes pagination
- `(user_id, content_type, created_at DESC, id DESC)` - Filtered pagination
- `(content_type, created_at)` - Leaderboard queries
- `(user_id, content_type, content_id)` - Status lookups

## Caching Strategy

| Data | TTL | Strategy |
|------|-----|----------|
| Like counts | 5 min | Write-through with atomic INCR/DECR |
| Content validation | 1 hour | Cache-aside with validation |
| Rate limits | 1 min | Sliding window counters |
| Leaderboards | 1 min | Periodic refresh |

### Cache Stampede Prevention

Uses singleflight pattern: concurrent requests for the same cache key wait for a single database query instead of all hitting the database simultaneously.

### Redis Unavailability

Service continues operating with degraded performance when Redis is down:
- Read operations fall back to database
- Rate limiting fails open (allows requests)
- Metrics track degradation

## Circuit Breaker

| Transition | Condition |
|------------|-----------|
| Closed → Open | 5 consecutive failures OR >50% failure rate in 30s |
| Open → Half-Open | After 30 seconds |
| Half-Open → Closed | 3 consecutive successes |

When open:
- Content validation fails fast with `DEPENDENCY_UNAVAILABLE`
- Read operations continue serving from cache/database

## Development

```bash
# Run locally (requires Postgres and Redis)
cargo run --package social-api

# Run tests
cargo test --workspace

# Run with logging
RUST_LOG=social_api=debug cargo run --package social-api

# Format code
cargo fmt --all

# Lint
cargo clippy --workspace
```

## License

MIT License - see LICENSE file for details.
