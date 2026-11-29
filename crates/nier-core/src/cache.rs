use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq)]
pub struct PruneStats {
    pub removed_files: usize,
    pub freed_bytes: u64,
    pub remaining_bytes: u64,
}

pub struct DiskCache {
    root: PathBuf,
}

fn fnv1a_64(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl DiskCache {
    pub fn new(data_dir: &Path) -> Self {
        let root = data_dir.join("cache");
        let _ = fs::create_dir_all(root.join("json"));
        let _ = fs::create_dir_all(root.join("img"));
        Self { root }
    }

    fn json_path(&self, key: &str) -> PathBuf {
        self.root
            .join("json")
            .join(format!("{:016x}.json", fnv1a_64(key)))
    }

    pub fn img_path(&self, url: &str) -> PathBuf {
        self.root
            .join("img")
            .join(format!("{:016x}.bin", fnv1a_64(url)))
    }

    pub fn get_json(&self, key: &str, max_age_secs: u64) -> Option<String> {
        let p = self.json_path(key);
        let meta = fs::metadata(&p).ok()?;
        let modified = meta
            .modified()
            .ok()?
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_secs();
        if max_age_secs > 0 && now_secs().saturating_sub(modified) > max_age_secs {
            return None;
        }
        fs::read_to_string(p).ok()
    }

    /// Reads cached JSON even if expired (used for instant frame-1 boot while refreshing in background).
    pub fn get_json_stale(&self, key: &str) -> Option<String> {
        fs::read_to_string(self.json_path(key)).ok()
    }

    pub fn put_json(&self, key: &str, body: &str) {
        let p = self.json_path(key);
        let _ = fs::write(p, body);
    }

    pub fn get_img(&self, url: &str) -> Option<Vec<u8>> {
        fs::read(self.img_path(url)).ok()
    }

    pub fn put_img(&self, url: &str, bytes: &[u8]) {
        let _ = fs::write(self.img_path(url), bytes);
    }

    pub fn total_bytes(&self) -> u64 {
        fn walk(dir: &Path) -> u64 {
            let mut sum = 0;
            if let Ok(rd) = fs::read_dir(dir) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if p.is_dir() {
                        sum += walk(&p);
                    } else if let Ok(m) = entry.metadata() {
                        sum += m.len();
                    }
                }
            }
            sum
        }
        walk(&self.root)
    }

    pub fn clear(&self) {
        for sub in ["json", "img"] {
            let d = self.root.join(sub);
            let _ = fs::remove_dir_all(&d);
            let _ = fs::create_dir_all(&d);
        }
    }

    /// Global smart auto-cache cleaner:
    /// 1. Removes expired JSON (> `max_json_age_secs`) and stale image (> `max_img_age_secs`) files.
    /// 2. If total remaining bytes exceed `max_bytes`, evicts oldest files (by mtime) down to 70%
    ///    of `max_bytes` so infinite scrolling never fills TV flash or disk storage.
    pub fn prune_to_budget(
        &self,
        max_bytes: u64,
        max_json_age_secs: u64,
        max_img_age_secs: u64,
    ) -> PruneStats {
        let now = now_secs();
        let mut stats = PruneStats::default();
        let mut kept: Vec<(PathBuf, u64, u64)> = Vec::new();
        let mut total: u64 = 0;

        for (sub, max_age) in [("json", max_json_age_secs), ("img", max_img_age_secs)] {
            let dir = self.root.join(sub);
            let Ok(rd) = fs::read_dir(&dir) else { continue };
            for entry in rd.flatten() {
                let path = entry.path();
                let Ok(meta) = entry.metadata() else { continue };
                if !meta.is_file() {
                    continue;
                }
                let size = meta.len();
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                if max_age > 0 && now.saturating_sub(mtime) > max_age {
                    if fs::remove_file(&path).is_ok() {
                        stats.removed_files += 1;
                        stats.freed_bytes += size;
                        continue;
                    }
                }
                total += size;
                kept.push((path, mtime, size));
            }
        }

        if max_bytes > 0 && total > max_bytes {
            let target = (max_bytes * 70) / 100;
            // Oldest files first (FIFO/LRU eviction).
            kept.sort_by_key(|&(_, mtime, _)| mtime);
            for (path, _, size) in kept {
                if total <= target {
                    break;
                }
                if fs::remove_file(&path).is_ok() {
                    total = total.saturating_sub(size);
                    stats.removed_files += 1;
                    stats.freed_bytes += size;
                }
            }
        }

        stats.remaining_bytes = total;
        stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_put_get_size_clear() {
        let dir = std::env::temp_dir().join(format!("nier_cache_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cache = DiskCache::new(&dir);
        cache.put_json("cat:top", r#"{"metas":[]}"#);
        cache.put_img("https://example.com/a.jpg", &[1, 2, 3, 4]);
        assert_eq!(
            cache.get_json("cat:top", 3600).as_deref(),
            Some(r#"{"metas":[]}"#)
        );
        assert_eq!(cache.get_img("https://example.com/a.jpg").as_deref(), Some(&[1, 2, 3, 4][..]));
        assert!(cache.total_bytes() >= 16);
        cache.clear();
        assert_eq!(cache.total_bytes(), 0);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn cache_prune_to_budget_trims_to_seventy_percent() {
        let dir = std::env::temp_dir().join(format!("nier_cache_prune_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cache = DiskCache::new(&dir);
        let chunk = vec![0xABu8; 1024];
        for i in 0..10 {
            cache.put_img(&format!("https://example.com/{i}.jpg"), &chunk);
        }
        assert_eq!(cache.total_bytes(), 10 * 1024);

        // Cap at 5 KB -> must prune down to <= 70% (3584 bytes, i.e. 3 files = 3072 bytes).
        let stats = cache.prune_to_budget(5 * 1024, 48 * 3600, 7 * 86400);
        assert!(stats.removed_files >= 7);
        assert!(stats.remaining_bytes <= (5 * 1024 * 70) / 100);
        assert_eq!(cache.total_bytes(), stats.remaining_bytes);
        let _ = fs::remove_dir_all(dir);
    }
}
