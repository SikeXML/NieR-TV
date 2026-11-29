use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Built-in monochrome vector PFP presets (empty string = monogram initial).
pub const AVATAR_PRESETS: &[(&str, &str)] = &[
    ("", "Initial"),
    ("preset:lily", "Lily"),
    ("preset:reticle", "Reticle"),
    ("preset:diamond", "Diamond"),
    ("preset:blade", "Blade"),
    ("preset:eclipse", "Eclipse"),
    ("preset:crest", "Crest"),
    ("preset:signal", "Signal"),
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub is_main: bool,
    /// `""` (monogram initial), `"preset:<key>"`, or `"file:<filename>"` inside `data_dir/avatars/`.
    #[serde(default)]
    pub avatar: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileStore {
    pub active_id: String,
    pub profiles: Vec<Profile>,
}

impl Default for ProfileStore {
    fn default() -> Self {
        Self {
            active_id: "main".into(),
            profiles: vec![Profile {
                id: "main".into(),
                name: "Main".into(),
                is_main: true,
                avatar: String::new(),
            }],
        }
    }
}

impl ProfileStore {
    pub fn load(data_dir: &Path) -> Self {
        let p = data_dir.join("profiles.json");
        let mut store: Self = fs::read_to_string(p)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        if store.profiles.is_empty() {
            return Self::default();
        }
        if !store.profiles.iter().any(|pr| pr.is_main) {
            store.profiles[0].is_main = true;
        }
        if !store.profiles.iter().any(|pr| pr.id == store.active_id) {
            store.active_id = store.profiles[0].id.clone();
        }
        store
    }

    pub fn save(&self, data_dir: &Path) {
        let _ = fs::create_dir_all(data_dir);
        let tmp = data_dir.join("profiles.json.tmp");
        let dst = data_dir.join("profiles.json");
        if let Ok(text) = serde_json::to_string_pretty(self) {
            if fs::write(&tmp, text).is_ok() {
                let _ = fs::rename(tmp, dst);
            }
        }
    }

    pub fn active(&self) -> &Profile {
        self.profiles
            .iter()
            .find(|p| p.id == self.active_id)
            .unwrap_or(&self.profiles[0])
    }

    pub fn should_show_picker(&self) -> bool {
        self.profiles.len() > 1
    }

    pub fn set_main_name(&mut self, name: &str) {
        if let Some(m) = self.profiles.iter_mut().find(|p| p.is_main) {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                m.name = trimmed.to_string();
            }
        }
    }

    pub fn add_local_profile(&mut self, name: &str) -> Option<&Profile> {
        if self.profiles.len() >= 6 {
            return None;
        }
        let clean: String = name.trim().chars().take(24).collect();
        if clean.is_empty() {
            return None;
        }
        // Pick the first unused numeric ID so deleting & re-adding never collides.
        let mut n = 2usize;
        while self.profiles.iter().any(|p| p.id == format!("local_{n}")) {
            n += 1;
        }
        let id = format!("local_{n}");
        self.profiles.push(Profile {
            id,
            name: clean,
            is_main: false,
            avatar: String::new(),
        });
        self.profiles.last()
    }

    pub fn rename_profile(&mut self, id: &str, new_name: &str) -> bool {
        let clean: String = new_name.trim().chars().take(24).collect();
        if clean.is_empty() {
            return false;
        }
        if let Some(p) = self.profiles.iter_mut().find(|p| p.id == id) {
            p.name = clean;
            true
        } else {
            false
        }
    }

    /// Promotes a normal profile to primary (`is_main = true`) and moves it to slot 0.
    pub fn set_primary(&mut self, id: &str) -> bool {
        let Some(pos) = self.profiles.iter().position(|p| p.id == id) else {
            return false;
        };
        for p in &mut self.profiles {
            p.is_main = false;
        }
        let mut chosen = self.profiles.remove(pos);
        chosen.is_main = true;
        self.profiles.insert(0, chosen);
        true
    }

    pub fn set_avatar(&mut self, id: &str, avatar: &str, data_dir: &Path) -> bool {
        let Some(p) = self.profiles.iter_mut().find(|p| p.id == id) else {
            return false;
        };
        let old = p.avatar.clone();
        p.avatar = avatar.to_string();
        if old != p.avatar {
            if let Some(old_file) = old.strip_prefix("file:") {
                let _ = fs::remove_file(Self::avatars_dir(data_dir).join(old_file));
            }
        }
        true
    }

    /// Copies a user-selected image file into `data_dir/avatars/` and assigns it to `id`.
    pub fn set_avatar_from_file(&mut self, id: &str, src_path: &Path, data_dir: &Path) -> bool {
        if !self.profiles.iter().any(|p| p.id == id) || !src_path.is_file() {
            return false;
        }
        let ext = src_path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .filter(|e| matches!(e.as_str(), "png" | "jpg" | "jpeg" | "webp"))
            .unwrap_or_else(|| "png".to_string());
        let dir = Self::avatars_dir(data_dir);
        let _ = fs::create_dir_all(&dir);
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let filename = format!("{id}_{ts}.{ext}");
        let dst = dir.join(&filename);
        if fs::copy(src_path, &dst).is_err() {
            return false;
        }
        self.set_avatar(id, &format!("file:{filename}"), data_dir)
    }

    pub fn avatar_file_url(profile: &Profile, data_dir: &Path) -> Option<String> {
        let fname = profile.avatar.strip_prefix("file:")?;
        let full = Self::avatars_dir(data_dir).join(fname);
        if full.is_file() {
            Some(format!("file://{}", full.display()))
        } else {
            None
        }
    }

    pub fn avatars_dir(data_dir: &Path) -> PathBuf {
        data_dir.join("avatars")
    }

    pub fn remove_local_profile(&mut self, id: &str, data_dir: &Path) -> bool {
        if let Some(pos) = self.profiles.iter().position(|p| p.id == id && !p.is_main) {
            let removed = self.profiles.remove(pos);
            let _ = fs::remove_file(Self::library_path_for(data_dir, id));
            if let Some(fname) = removed.avatar.strip_prefix("file:") {
                let _ = fs::remove_file(Self::avatars_dir(data_dir).join(fname));
            }
            if self.active_id == id {
                self.active_id = self.profiles[0].id.clone();
            }
            true
        } else {
            false
        }
    }

    pub fn select(&mut self, id: &str) -> bool {
        if self.profiles.iter().any(|p| p.id == id) {
            self.active_id = id.to_string();
            true
        } else {
            false
        }
    }

    pub fn active_library_path(&self, data_dir: &Path) -> PathBuf {
        Self::library_path_for(data_dir, &self.active_id)
    }

    pub fn library_path_for(data_dir: &Path, profile_id: &str) -> PathBuf {
        data_dir.join(format!("library_{profile_id}.json"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_account_local_profiles() {
        let dir = std::env::temp_dir().join(format!("nier_prof_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let mut ps = ProfileStore::default();
        assert!(!ps.should_show_picker());
        assert!(ps.active().is_main);

        ps.set_main_name("Viewer");
        ps.add_local_profile("Family").unwrap();
        let third_id = ps.add_local_profile("Guest").unwrap().id.clone();
        assert!(ps.should_show_picker());
        assert!(ps.select("local_2"));
        assert!(!ps.active().is_main);
        assert_eq!(ps.active().name, "Family");

        // Rename & avatar
        assert!(ps.rename_profile("local_2", "Kids"));
        assert!(ps.set_avatar("local_2", "preset:lily", &dir));
        assert_eq!(ps.active().name, "Kids");
        assert_eq!(ps.active().avatar, "preset:lily");

        // Promote normal profile to primary (moves to index 0, demotes old primary)
        assert!(ps.set_primary(&third_id));
        assert_eq!(ps.profiles[0].id, third_id);
        assert!(ps.profiles[0].is_main);
        assert!(!ps.profiles.iter().find(|p| p.id == "main").unwrap().is_main);

        // Cannot delete primary, CAN delete demoted old main & re-add without ID collision
        assert!(!ps.remove_local_profile(&third_id, &dir));
        assert!(ps.remove_local_profile("local_2", &dir));
        let added = ps.add_local_profile("Extra").unwrap().id.clone();
        assert_ne!(added, third_id);

        ps.save(&dir);
        let loaded = ProfileStore::load(&dir);
        assert_eq!(loaded.profiles.len(), 3);
        assert!(loaded.profiles[0].is_main);
        let _ = fs::remove_dir_all(dir);
    }
}
