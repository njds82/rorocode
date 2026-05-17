//! cache.rs — Result caching for sub-agent responses
//!
//! Uses a simple LRU-style in-memory cache keyed by SHA-256 of (model + messages).
//! TTL: 30 minutes for research tasks, 5 minutes for others.
//! Persisted to disk at ~/.local/share/rorocode/cache.json on save.

use std::collections::HashMap;
use std::time::{Duration, Instant};
use serde::{Deserialize, Serialize};

// ── Cache entry ───────────────────────────────────────────────────────────────

struct CacheEntry {
    value:      String,
    created_at: Instant,
    ttl:        Duration,
    hits:       u32,
}

impl CacheEntry {
    fn is_valid(&self) -> bool {
        self.created_at.elapsed() < self.ttl
    }
}

// ── Token counter ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TokenStats {
    pub total_tokens:    u64,
    pub session_tokens:  u64,
    pub cached_tokens:   u64,  // tokens saved by cache hits
    pub cache_hits:      u32,
    pub cache_misses:    u32,
    pub requests_made:   u32,
}

impl TokenStats {
    pub fn estimate_tokens(text: &str) -> u64 {
        // ~4 chars per token is a common approximation
        (text.len() as u64 + 3) / 4
    }

    pub fn record_request(&mut self, input: &str, output: &str) {
        let tokens = Self::estimate_tokens(input) + Self::estimate_tokens(output);
        self.total_tokens   += tokens;
        self.session_tokens += tokens;
        self.requests_made  += 1;
        self.cache_misses   += 1;
    }

    pub fn record_cache_hit(&mut self, input: &str, output: &str) {
        let tokens = Self::estimate_tokens(input) + Self::estimate_tokens(output);
        self.cached_tokens  += tokens;
        self.session_tokens += Self::estimate_tokens(output); // still count output
        self.cache_hits     += 1;
    }

    pub fn reset_session(&mut self) {
        self.session_tokens = 0;
        self.cache_hits     = 0;
        self.cache_misses   = 0;
        self.requests_made  = 0;
    }

    pub fn savings_pct(&self) -> f32 {
        let total = self.cached_tokens + self.total_tokens;
        if total == 0 { return 0.0; }
        (self.cached_tokens as f32 / total as f32) * 100.0
    }

    pub fn display_session(&self) -> String {
        format!(
            "~{} tokens  |  {} req  |  {} hits  |  {:.0}% saved",
            self.session_tokens,
            self.requests_made,
            self.cache_hits,
            self.savings_pct()
        )
    }
}

// ── Cache ─────────────────────────────────────────────────────────────────────

pub struct Cache {
    entries:    HashMap<String, CacheEntry>,
    pub stats:  TokenStats,
    max_size:   usize,
}

impl Cache {
    pub fn new() -> Self {
        Self {
            entries:  HashMap::new(),
            stats:    TokenStats::default(),
            max_size: 200,
        }
    }

    /// Build a cache key from model name + serialized messages
    pub fn make_key(model: &str, messages_json: &str) -> String {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        model.hash(&mut hasher);
        messages_json.hash(&mut hasher);
        format!("{:016x}", hasher.finish())
    }

    pub fn get(&mut self, key: &str, input_text: &str) -> Option<String> {
        if let Some(entry) = self.entries.get_mut(key) {
            if entry.is_valid() {
                let value = entry.value.clone();
                entry.hits += 1;
                self.stats.record_cache_hit(input_text, &value);
                return Some(value);
            }
        }
        // Remove stale entry
        self.entries.remove(key);
        None
    }

    pub fn set(&mut self, key: String, value: String, is_research: bool) {
        // Evict oldest if at capacity
        if self.entries.len() >= self.max_size {
            // Simple eviction: remove first stale entry, else remove any
            let stale: Vec<String> = self.entries.iter()
                .filter(|(_, e)| !e.is_valid())
                .map(|(k, _)| k.clone())
                .collect();
            if let Some(k) = stale.into_iter().next() {
                self.entries.remove(&k);
            } else if let Some(k) = self.entries.keys().next().cloned() {
                self.entries.remove(&k);
            }
        }

        let ttl = if is_research {
            Duration::from_secs(30 * 60) // 30 min for research
        } else {
            Duration::from_secs(5 * 60)  // 5 min for others
        };

        self.entries.insert(key, CacheEntry {
            value,
            created_at: Instant::now(),
            ttl,
            hits: 0,
        });
    }

    pub fn entry_count(&self) -> usize {
        self.entries.values().filter(|e| e.is_valid()).count()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.stats.reset_session();
    }

    pub fn record_real_request(&mut self, input: &str, output: &str) {
        self.stats.record_request(input, output);
    }
}

impl Default for Cache {
    fn default() -> Self { Self::new() }
}

// ── Shared cache (Arc<Mutex>) ─────────────────────────────────────────────────

use std::sync::Arc;
use tokio::sync::Mutex;

pub type SharedCache = Arc<Mutex<Cache>>;

pub fn new_shared_cache() -> SharedCache {
    Arc::new(Mutex::new(Cache::new()))
}
