use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_put_get_size_clear() {
        let dir = std::env::temp_dir().join(format!("nier_cache_{}", std::process::id()));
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
}
