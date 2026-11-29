use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub is_main: bool,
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
        let clean = name.trim();
        if clean.is_empty() {
            return None;
        }
        let idx = self.profiles.len() + 1;
        let id = format!("local_{idx}");
        self.profiles.push(Profile {
            id,
            name: clean.to_string(),
            is_main: false,
        });
        self.profiles.last()
    }

    pub fn remove_local_profile(&mut self, id: &str, data_dir: &Path) -> bool {
        if let Some(pos) = self.profiles.iter().position(|p| p.id == id && !p.is_main) {
            self.profiles.remove(pos);
            let _ = fs::remove_file(Self::library_path_for(data_dir, id));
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
        let mut ps = ProfileStore::default();
        assert!(!ps.should_show_picker());
        assert!(ps.active().is_main);

        ps.set_main_name("Karim");
        ps.add_local_profile("Family").unwrap();
        assert!(ps.should_show_picker());
        assert!(ps.select("local_2"));
        assert!(!ps.active().is_main);
        assert_eq!(ps.active().name, "Family");

        ps.save(&dir);
        let mut loaded = ProfileStore::load(&dir);
        assert_eq!(loaded.profiles.len(), 2);
        assert_eq!(loaded.active().name, "Family");
        assert!(!loaded.remove_local_profile("main", &dir));
        let _ = fs::remove_dir_all(dir);
    }
}
