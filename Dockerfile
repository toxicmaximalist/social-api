# Build stage
FROM rust:latest AS builder

WORKDIR /app

# Install dependencies
RUN apt-get update && apt-get install -y \
    pkg-config \
    libssl-dev \
    && rm -rf /var/lib/apt/lists/*

# Copy workspace files
COPY Cargo.toml Cargo.lock ./
COPY social-api/Cargo.toml social-api/
COPY mock-services/Cargo.toml mock-services/

# Create dummy source files to cache dependencies
RUN mkdir -p social-api/src mock-services/src && \
    echo "fn main() {}" > social-api/src/main.rs && \
    echo "fn main() {}" > mock-services/src/main.rs

# Build dependencies (this layer will be cached)
RUN cargo build --release --workspace

# Remove dummy files
RUN rm -rf social-api/src mock-services/src

# Copy actual source code
COPY social-api/src social-api/src
COPY social-api/migrations social-api/migrations
COPY mock-services/src mock-services/src

# Touch main.rs to trigger rebuild
RUN touch social-api/src/main.rs mock-services/src/main.rs

# Build the actual binaries
RUN cargo build --release --workspace

# Runtime stage for social-api
FROM debian:bookworm-slim AS social-api

# Install runtime dependencies
RUN apt-get update && apt-get install -y \
    ca-certificates \
    libssl3 \
    curl \
    && rm -rf /var/lib/apt/lists/*

# Create non-root user
RUN useradd -r -s /bin/false appuser

WORKDIR /app

# Copy binary from builder
COPY --from=builder /app/target/release/social-api /app/social-api
COPY --from=builder /app/social-api/migrations /app/migrations

# Set ownership
RUN chown -R appuser:appuser /app

# Switch to non-root user
USER appuser

# Health check
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s --retries=3 \
    CMD curl -f http://localhost:${HTTP_PORT:-8080}/health/live || exit 1

EXPOSE 8080

ENTRYPOINT ["/app/social-api"]

# Runtime stage for mock-services
FROM debian:bookworm-slim AS mock-services

# Install runtime dependencies
RUN apt-get update && apt-get install -y \
    ca-certificates \
    libssl3 \
    curl \
    && rm -rf /var/lib/apt/lists/*

# Create non-root user
RUN useradd -r -s /bin/false appuser

WORKDIR /app

# Copy binary from builder
COPY --from=builder /app/target/release/mock-services /app/mock-services

# Set ownership
RUN chown -R appuser:appuser /app

# Switch to non-root user
USER appuser

# Health check
HEALTHCHECK --interval=30s --timeout=5s --start-period=5s --retries=3 \
    CMD curl -f http://localhost:${PORT:-8080}/health || exit 1

EXPOSE 8080

ENTRYPOINT ["/app/mock-services"]
