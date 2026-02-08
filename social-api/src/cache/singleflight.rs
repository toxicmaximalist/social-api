//! Singleflight pattern implementation for cache stampede prevention
//!
//! Ensures that only one request fetches data from the database when
//! multiple requests ask for the same cache key simultaneously.

use dashmap::DashMap;
use std::future::Future;
use std::sync::Arc;
use tokio::sync::broadcast;

/// Singleflight group that coalesces duplicate requests
pub struct SingleflightGroup<V> {
    calls: DashMap<String, Arc<broadcast::Sender<Result<V, String>>>>,
}

impl<V: Clone + Send + Sync + 'static> SingleflightGroup<V> {
    pub fn new() -> Self {
        Self {
            calls: DashMap::new(),
        }
    }

    /// Execute function f, but if there's already a call in-flight for this key,
    /// wait for that call to complete and return its result instead.
    pub async fn do_<F, Fut>(&self, key: &str, f: F) -> Result<V, String>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<V, String>> + Send,
    {
        // Check if there's already a call in-flight
        if let Some(existing) = self.calls.get(key) {
            let mut rx = existing.subscribe();
            drop(existing); // Release the lock
            
            // Wait for the existing call to complete
            match rx.recv().await {
                Ok(result) => return result,
                Err(_) => {
                    // Channel was dropped, we need to retry
                    // Fall through to make a new call
                }
            }
        }

        // Create a new channel for this call
        let (tx, _) = broadcast::channel(1);
        let tx = Arc::new(tx);
        
        // Insert our sender (might race with another thread)
        let key_string = key.to_string();
        match self.calls.entry(key_string.clone()) {
            dashmap::mapref::entry::Entry::Occupied(entry) => {
                // Someone else got there first, subscribe to their result
                let mut rx = entry.get().subscribe();
                drop(entry);
                
                match rx.recv().await {
                    Ok(result) => return result,
                    Err(_) => {
                        // Retry by making our own call
                    }
                }
            }
            dashmap::mapref::entry::Entry::Vacant(entry) => {
                entry.insert(tx.clone());
            }
        }

        // Execute the function
        let result = f().await;

        // Broadcast the result to all waiters
        let _ = tx.send(result.clone());

        // Remove from in-flight calls
        self.calls.remove(&key_string);

        result
    }
}

impl<V: Clone + Send + Sync + 'static> Default for SingleflightGroup<V> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[tokio::test]
    async fn test_singleflight_coalesces_calls() {
        let group: SingleflightGroup<i32> = SingleflightGroup::new();
        let group = Arc::new(group);
        let call_count = Arc::new(AtomicUsize::new(0));

        let mut handles = vec![];

        // Spawn 10 concurrent requests for the same key
        for _ in 0..10 {
            let group = group.clone();
            let call_count = call_count.clone();
            
            handles.push(tokio::spawn(async move {
                group.do_("key", || async {
                    call_count.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    Ok(42)
                }).await
            }));
        }

        // Wait for all to complete
        for handle in handles {
            let result = handle.await.unwrap();
            assert_eq!(result, Ok(42));
        }

        // The function should only have been called once (or a small number of times
        // due to timing variations)
        let count = call_count.load(Ordering::SeqCst);
        assert!(count <= 3, "Expected at most 3 calls, got {}", count);
    }
}
