-- Initial schema for Social API likes system
-- 
-- Design decisions:
-- 1. Separate like_counts table for O(1) count reads (vs O(N) aggregates)
-- 2. UUID for content_id to support existing content systems
-- 3. Composite indexes optimized for the hottest query paths

-- Likes table: stores individual like records
CREATE TABLE IF NOT EXISTS likes (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id VARCHAR(255) NOT NULL,
    content_type VARCHAR(50) NOT NULL,
    content_id UUID NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    
    -- Enforce one like per user per content item
    CONSTRAINT likes_unique_user_content UNIQUE (user_id, content_type, content_id)
);

-- Like counts table: pre-computed counts for fast reads
-- This is a materialized counter table updated atomically with likes
CREATE TABLE IF NOT EXISTS like_counts (
    content_type VARCHAR(50) NOT NULL,
    content_id UUID NOT NULL,
    count BIGINT NOT NULL DEFAULT 0,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    
    PRIMARY KEY (content_type, content_id)
);

-- Index for getting like count by content (hottest path)
-- Covered by primary key on like_counts

-- Index for user's likes with cursor-based pagination
-- Supports ORDER BY created_at DESC with cursor (created_at, id)
CREATE INDEX IF NOT EXISTS idx_likes_user_pagination 
ON likes (user_id, created_at DESC, id DESC);

-- Index for user's likes filtered by content_type
CREATE INDEX IF NOT EXISTS idx_likes_user_content_type 
ON likes (user_id, content_type, created_at DESC, id DESC);

-- Index for leaderboard queries (time-windowed aggregations)
CREATE INDEX IF NOT EXISTS idx_likes_leaderboard 
ON likes (content_type, created_at);

-- Index for checking if user liked specific content
CREATE INDEX IF NOT EXISTS idx_likes_user_content 
ON likes (user_id, content_type, content_id);

-- Comments for documentation
COMMENT ON TABLE likes IS 'Individual like records with one like per user per content item';
COMMENT ON TABLE like_counts IS 'Pre-computed like counts for fast reads';
COMMENT ON INDEX idx_likes_user_pagination IS 'Supports cursor-based pagination for user likes';
COMMENT ON INDEX idx_likes_leaderboard IS 'Supports time-windowed leaderboard queries';
