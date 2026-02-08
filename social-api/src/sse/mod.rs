//! SSE (Server-Sent Events) broadcasting for real-time like updates

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::Utc;
use parking_lot::RwLock;
use tokio::sync::broadcast;
use tracing::{debug, info};

use crate::domain::{ContentId, ContentType, LikeEvent, UserId};
use crate::metrics;

/// Channel capacity for SSE broadcasts
const CHANNEL_CAPACITY: usize = 100;

/// Key for identifying content items in the broadcaster
#[derive(Debug, Clone, Hash, PartialEq, Eq)]
struct ContentKey {
    content_type: ContentType,
    content_id: ContentId,
}

/// SSE broadcaster for real-time like events
pub struct SseBroadcaster {
    /// Map of content items to their broadcast channels
    channels: RwLock<HashMap<ContentKey, broadcast::Sender<LikeEvent>>>,
    /// Active connection count
    connection_count: AtomicU64,
}

impl SseBroadcaster {
    pub fn new() -> Self {
        Self {
            channels: RwLock::new(HashMap::new()),
            connection_count: AtomicU64::new(0),
        }
    }

    /// Subscribe to like events for a specific content item
    pub fn subscribe(
        &self,
        content_type: ContentType,
        content_id: ContentId,
    ) -> broadcast::Receiver<LikeEvent> {
        let key = ContentKey { content_type, content_id };
        
        // Get or create channel
        let mut channels = self.channels.write();
        let sender = channels.entry(key).or_insert_with(|| {
            let (tx, _) = broadcast::channel(CHANNEL_CAPACITY);
            tx
        });

        let receiver = sender.subscribe();
        
        // Track connection count
        let count = self.connection_count.fetch_add(1, Ordering::SeqCst) + 1;
        metrics::set_sse_connections(count);
        debug!(count, "SSE connection opened");

        receiver
    }

    /// Unsubscribe (called when a client disconnects)
    pub fn unsubscribe(&self) {
        let count = self.connection_count.fetch_sub(1, Ordering::SeqCst) - 1;
        metrics::set_sse_connections(count);
        debug!(count, "SSE connection closed");
    }

    /// Broadcast a like event
    pub fn broadcast_like(
        &self,
        content_type: ContentType,
        content_id: ContentId,
        user_id: &UserId,
        new_count: i64,
    ) {
        let key = ContentKey { content_type, content_id };
        let channels = self.channels.read();

        if let Some(sender) = channels.get(&key) {
            let event = LikeEvent::Like {
                user_id: user_id.clone(),
                count: new_count,
                timestamp: Utc::now(),
            };

            // Ignore errors (no receivers)
            let _ = sender.send(event);
        }
    }

    /// Broadcast an unlike event
    pub fn broadcast_unlike(
        &self,
        content_type: ContentType,
        content_id: ContentId,
        user_id: &UserId,
        new_count: i64,
    ) {
        let key = ContentKey { content_type, content_id };
        let channels = self.channels.read();

        if let Some(sender) = channels.get(&key) {
            let event = LikeEvent::Unlike {
                user_id: user_id.clone(),
                count: new_count,
                timestamp: Utc::now(),
            };

            let _ = sender.send(event);
        }
    }

    /// Send a heartbeat to all channels
    pub fn broadcast_heartbeat(&self) {
        let channels = self.channels.read();
        let event = LikeEvent::Heartbeat {
            timestamp: Utc::now(),
        };

        for sender in channels.values() {
            let _ = sender.send(event.clone());
        }
    }

    /// Shutdown all SSE connections
    pub async fn shutdown(&self) {
        let channels = self.channels.read();
        
        for sender in channels.values() {
            let _ = sender.send(LikeEvent::Shutdown);
        }

        info!(
            connections = self.connection_count.load(Ordering::SeqCst),
            "SSE shutdown signal sent"
        );
    }

    /// Clean up empty channels (no subscribers)
    pub fn cleanup_empty_channels(&self) {
        let mut channels = self.channels.write();
        channels.retain(|_, sender| sender.receiver_count() > 0);
    }

    /// Get current connection count
    pub fn connection_count(&self) -> u64 {
        self.connection_count.load(Ordering::SeqCst)
    }
}

impl Default for SseBroadcaster {
    fn default() -> Self {
        Self::new()
    }
}
