use crate::error::Result;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;
use tokio::sync::RwLock;

/// Icon cache to avoid regenerating icons unnecessarily
#[derive(Debug, Clone)]
pub struct IconCache {
    /// Main cache storage: key -> icon data
    cache: Arc<RwLock<HashMap<String, Arc<Vec<u8>>>>>,
    /// Track file modification times for file-based icons
    file_mtimes: Arc<RwLock<HashMap<PathBuf, SystemTime>>>,
}

impl IconCache {
    /// Create a new icon cache
    pub fn new() -> Self {
        Self {
            cache: Arc::new(RwLock::new(HashMap::new())),
            file_mtimes: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Get an icon from cache or generate it if not cached
    pub async fn get_or_generate<F>(
        &self,
        key: String,
        generator: F,
    ) -> Result<Arc<Vec<u8>>>
    where
        F: FnOnce() -> Result<Vec<u8>>,
    {
        // Check if we have it cached
        {
            let cache = self.cache.read().await;
            if let Some(cached) = cache.get(&key) {
                tracing::trace!("Icon cache hit for key: {}", key);
                return Ok(cached.clone());
            }
        }

        // Generate the icon
        tracing::trace!("Icon cache miss for key: {}, generating...", key);
        let icon_data = generator()?;

        // Store in cache
        let arc_data = Arc::new(icon_data);
        {
            let mut cache = self.cache.write().await;
            cache.insert(key.clone(), arc_data.clone());
        }

        Ok(arc_data)
    }

    /// Check if a file-based icon needs to be reloaded
    pub async fn should_reload_file(&self, path: &PathBuf) -> Result<bool> {
        // Get the current modification time
        let metadata = std::fs::metadata(path)?;
        let current_mtime = metadata.modified()?;

        // Check if we've seen this file before
        let mtimes = self.file_mtimes.read().await;
        if let Some(cached_mtime) = mtimes.get(path) {
            // File has changed if modification time is different
            Ok(current_mtime != *cached_mtime)
        } else {
            // Never seen this file before
            Ok(true)
        }
    }

    /// Update the modification time for a file
    pub async fn update_file_mtime(&self, path: PathBuf) -> Result<()> {
        let metadata = std::fs::metadata(&path)?;
        let mtime = metadata.modified()?;

        let mut mtimes = self.file_mtimes.write().await;
        mtimes.insert(path, mtime);

        Ok(())
    }

    /// Invalidate a specific cache entry
    pub async fn invalidate(&self, key: &str) {
        let mut cache = self.cache.write().await;
        cache.remove(key);
        tracing::trace!("Invalidated cache entry: {}", key);
    }

    /// Clear the entire cache
    pub async fn clear(&self) {
        let mut cache = self.cache.write().await;
        let mut mtimes = self.file_mtimes.write().await;

        let size = cache.len();
        cache.clear();
        mtimes.clear();

        tracing::debug!("Cleared icon cache ({} entries)", size);
    }

    /// Get cache statistics
    pub async fn stats(&self) -> CacheStats {
        let cache = self.cache.read().await;
        let mtimes = self.file_mtimes.read().await;

        CacheStats {
            num_entries: cache.len(),
            num_tracked_files: mtimes.len(),
            total_size: cache.values().map(|v| v.len()).sum(),
        }
    }

    /// Build a cache key for an icon
    pub fn build_key(
        source: &str,
        state: &str,
        size: u32,
        theme: &str,
        extra: Option<&str>,
    ) -> String {
        if let Some(extra) = extra {
            format!("{}_{}_{}_{}_{}", source, state, size, theme, extra)
        } else {
            format!("{}_{}_{}_{}", source, state, size, theme)
        }
    }
}

impl Default for IconCache {
    fn default() -> Self {
        Self::new()
    }
}

/// Statistics about the icon cache
#[derive(Debug, Clone)]
pub struct CacheStats {
    pub num_entries: usize,
    pub num_tracked_files: usize,
    pub total_size: usize,
}

impl CacheStats {
    /// Get human-readable size
    pub fn size_str(&self) -> String {
        if self.total_size < 1024 {
            format!("{} B", self.total_size)
        } else if self.total_size < 1024 * 1024 {
            format!("{:.1} KB", self.total_size as f64 / 1024.0)
        } else {
            format!("{:.1} MB", self.total_size as f64 / (1024.0 * 1024.0))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_cache_hit_miss() {
        let cache = IconCache::new();
        let key = "test_icon_32_light".to_string();

        // First call should generate
        let mut generated = false;
        let result = cache.get_or_generate(key.clone(), || {
            generated = true;
            Ok(vec![1, 2, 3])
        }).await.unwrap();

        assert!(generated);
        assert_eq!(*result, vec![1, 2, 3]);

        // Second call should hit cache
        generated = false;
        let result2 = cache.get_or_generate(key, || {
            generated = true;
            Ok(vec![4, 5, 6])
        }).await.unwrap();

        assert!(!generated); // Should not regenerate
        assert_eq!(*result2, vec![1, 2, 3]); // Should return cached value
    }

    #[tokio::test]
    async fn test_cache_invalidate() {
        let cache = IconCache::new();
        let key = "test_icon".to_string();

        // Add to cache
        cache.get_or_generate(key.clone(), || Ok(vec![1, 2, 3])).await.unwrap();

        // Invalidate
        cache.invalidate(&key).await;

        // Should regenerate after invalidation
        let mut generated = false;
        cache.get_or_generate(key, || {
            generated = true;
            Ok(vec![4, 5, 6])
        }).await.unwrap();

        assert!(generated);
    }

    #[test]
    fn test_build_key() {
        let key = IconCache::build_key("embedded", "active", 32, "light", None);
        assert_eq!(key, "embedded_active_32_light");

        let key_with_extra = IconCache::build_key("font", "inactive", 64, "dark", Some("Arial"));
        assert_eq!(key_with_extra, "font_inactive_64_dark_Arial");
    }
}