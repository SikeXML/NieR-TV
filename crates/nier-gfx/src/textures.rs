//! Tiered GPU texture LRU (separate Card & Hero budgets) with priority background HTTP/disk decode workers.
//! - Hero backdrops (1280px) never evict poster/wide cards and never flash blurry portrait thumbnails.
//! - Supports non-blocking lookahead prefetching (left/right + 2 rows ahead) with zero frame stutter.

use nier_core::cache::DiskCache;
use nier_core::http::get_bytes;
use nier_platform::gl;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread;

const MAX_IMG_DOWNLOAD: usize = 5 * 1024 * 1024;
const UPLOADS_PER_FRAME: usize = 6;
const WORKER_COUNT: usize = 4;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum TexTier {
    Card,
    Hero,
}

impl TexTier {
    fn max_dim(self) -> u32 {
        match self {
            Self::Card => 480,
            Self::Hero => 1280,
        }
    }
}

#[derive(Copy, Clone)]
pub struct TexHandle {
    pub id: gl::GLuint,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct TexKey {
    url: String,
    tier: TexTier,
}

struct GpuEntry {
    handle: TexHandle,
    bytes: usize,
    last_used: u64,
}

struct DecodeJob {
    key: TexKey,
    max_dim: u32,
    gen: u64,
}

struct DecodedImage {
    key: TexKey,
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

struct JobQueue {
    high: VecDeque<DecodeJob>,
    low: VecDeque<DecodeJob>,
    closed: bool,
}

pub struct TextureCache {
    card_entries: HashMap<String, GpuEntry>,
    hero_entries: HashMap<String, GpuEntry>,
    card_bytes: usize,
    hero_bytes: usize,
    max_card_bytes: usize,
    max_hero_bytes: usize,
    in_flight: HashSet<TexKey>,
    failed: HashSet<String>,
    last_hero_url: Option<String>,
    last_prefetch_anchor: u64,
    tick: u64,
    gen: Arc<AtomicU64>,
    queue: Arc<(Mutex<JobQueue>, Condvar)>,
    rx: mpsc::Receiver<DecodedImage>,
}

impl TextureCache {
    pub fn new(data_dir: PathBuf, max_card_bytes: usize, max_hero_bytes: usize) -> Self {
        let queue = Arc::new((
            Mutex::new(JobQueue {
                high: VecDeque::with_capacity(64),
                low: VecDeque::with_capacity(128),
                closed: false,
            }),
            Condvar::new(),
        ));
        let (res_tx, res_rx) = mpsc::channel::<DecodedImage>();
        let gen = Arc::new(AtomicU64::new(1));

        for _ in 0..WORKER_COUNT {
            let q = Arc::clone(&queue);
            let tx = res_tx.clone();
            let dir = data_dir.clone();
            let cur_gen = Arc::clone(&gen);
            let _ = thread::Builder::new().name("img-dec".into()).spawn(move || {
                let disk = DiskCache::new(&dir);
                loop {
                    let job = {
                        let (lock, cv) = &*q;
                        let Ok(mut guard) = lock.lock() else { break };
                        loop {
                            if let Some(j) = guard.high.pop_front().or_else(|| guard.low.pop_front()) {
                                break j;
                            }
                            if guard.closed {
                                return;
                            }
                            let Ok(next) = cv.wait(guard) else { return };
                            guard = next;
                        }
                    };

                    if job.gen < cur_gen.load(Ordering::Relaxed) {
                        continue;
                    }

                    let raw = if let Some(local_path) = job.key.url.strip_prefix("file://") {
                        match std::fs::read(local_path) {
                            Ok(b) if b.len() <= MAX_IMG_DOWNLOAD => b,
                            _ => {
                                let _ = tx.send(DecodedImage {
                                    key: job.key,
                                    w: 0,
                                    h: 0,
                                    rgba: Vec::new(),
                                });
                                continue;
                            }
                        }
                    } else if let Some(b) = disk.get_img(&job.key.url) {
                        b
                    } else if let Ok(b) = get_bytes(&job.key.url, MAX_IMG_DOWNLOAD) {
                        disk.put_img(&job.key.url, &b);
                        b
                    } else {
                        let _ = tx.send(DecodedImage {
                            key: job.key,
                            w: 0,
                            h: 0,
                            rgba: Vec::new(),
                        });
                        continue;
                    };

                    if job.gen < cur_gen.load(Ordering::Relaxed) {
                        continue;
                    }

                    match image::load_from_memory(&raw) {
                        Ok(mut img) => {
                            if img.width() > job.max_dim || img.height() > job.max_dim {
                                img = img.thumbnail(job.max_dim, job.max_dim);
                            }
                            let rgba = img.to_rgba8();
                            let (w, h) = rgba.dimensions();
                            let _ = tx.send(DecodedImage {
                                key: job.key,
                                w,
                                h,
                                rgba: rgba.into_raw(),
                            });
                        }
                        Err(_) => {
                            let _ = tx.send(DecodedImage {
                                key: job.key,
                                w: 0,
                                h: 0,
                                rgba: Vec::new(),
                            });
                        }
                    }
                }
            });
        }

        Self {
            card_entries: HashMap::with_capacity(256),
            hero_entries: HashMap::with_capacity(32),
            card_bytes: 0,
            hero_bytes: 0,
            max_card_bytes: max_card_bytes.max(8 * 1024 * 1024),
            max_hero_bytes: max_hero_bytes.max(8 * 1024 * 1024),
            in_flight: HashSet::with_capacity(128),
            failed: HashSet::with_capacity(64),
            last_hero_url: None,
            last_prefetch_anchor: 0,
            tick: 0,
            gen,
            queue,
            rx: res_rx,
        }
    }

    /// Cancels stale queued fetches on screen switches without evicting already-uploaded GPU cards.
    pub fn bump_generation(&mut self) {
        self.gen.fetch_add(1, Ordering::Relaxed);
        self.in_flight.clear();
        self.last_prefetch_anchor = 0;
        if let Ok(mut guard) = self.queue.0.lock() {
            guard.high.clear();
            guard.low.clear();
        }
    }

    /// Synchronizes the rolling lookahead buffer with the user's current scroll position.
    /// Whenever `anchor` changes (e.g. moving to a new row), drops unstarted stale low-priority
    /// jobs behind the user so the new +2-row buffer loads at the very front of the queue!
    pub fn sync_prefetch_anchor(&mut self, anchor: u64) {
        if self.last_prefetch_anchor == anchor {
            return;
        }
        self.last_prefetch_anchor = anchor;
        if let Ok(mut guard) = self.queue.0.lock() {
            while let Some(job) = guard.low.pop_front() {
                self.in_flight.remove(&job.key);
            }
        }
    }

    pub fn clear_gpu(&mut self) {
        self.bump_generation();
        self.failed.clear();
        self.last_hero_url = None;
        for (_, e) in self.card_entries.drain() {
            unsafe {
                gl::glDeleteTextures(1, &e.handle.id);
            }
        }
        for (_, e) in self.hero_entries.drain() {
            unsafe {
                gl::glDeleteTextures(1, &e.handle.id);
            }
        }
        self.card_bytes = 0;
        self.hero_bytes = 0;
    }

    pub fn gpu_bytes(&self) -> usize {
        self.card_bytes + self.hero_bytes
    }

    /// Uploads up to 4 decoded textures per frame so render thread stays smooth at 60 fps.
    pub fn pump_uploads(&mut self) {
        for _ in 0..UPLOADS_PER_FRAME {
            let Ok(dec) = self.rx.try_recv() else {
                break;
            };
            self.in_flight.remove(&dec.key);
            if dec.w == 0 || dec.h == 0 || dec.rgba.is_empty() {
                self.failed.insert(dec.key.url);
                continue;
            }

            let already = match dec.key.tier {
                TexTier::Card => self.card_entries.contains_key(&dec.key.url),
                TexTier::Hero => self.hero_entries.contains_key(&dec.key.url),
            };
            if already {
                continue;
            }

            let bytes = (dec.w as usize) * (dec.h as usize) * 4;
            match dec.key.tier {
                TexTier::Card => Self::evict_map(
                    &mut self.card_entries,
                    &mut self.card_bytes,
                    self.max_card_bytes.saturating_sub(bytes),
                    None,
                ),
                TexTier::Hero => Self::evict_map(
                    &mut self.hero_entries,
                    &mut self.hero_bytes,
                    self.max_hero_bytes.saturating_sub(bytes),
                    self.last_hero_url.as_deref(),
                ),
            }

            let tex_id = unsafe {
                let mut id: gl::GLuint = 0;
                gl::glGenTextures(1, &mut id);
                gl::glBindTexture(gl::GL_TEXTURE_2D, id);
                gl::glPixelStorei(gl::GL_UNPACK_ALIGNMENT, 4);
                gl::glTexParameteri(gl::GL_TEXTURE_2D, gl::GL_TEXTURE_MIN_FILTER, gl::GL_LINEAR);
                gl::glTexParameteri(gl::GL_TEXTURE_2D, gl::GL_TEXTURE_MAG_FILTER, gl::GL_LINEAR);
                gl::glTexParameteri(gl::GL_TEXTURE_2D, gl::GL_TEXTURE_WRAP_S, gl::GL_CLAMP_TO_EDGE);
                gl::glTexParameteri(gl::GL_TEXTURE_2D, gl::GL_TEXTURE_WRAP_T, gl::GL_CLAMP_TO_EDGE);
                gl::glTexImage2D(
                    gl::GL_TEXTURE_2D,
                    0,
                    gl::GL_RGBA as gl::GLint,
                    dec.w as gl::GLsizei,
                    dec.h as gl::GLsizei,
                    0,
                    gl::GL_RGBA,
                    gl::GL_UNSIGNED_BYTE,
                    dec.rgba.as_ptr().cast(),
                );
                id
            };

            self.tick = self.tick.wrapping_add(1);
            let entry = GpuEntry {
                handle: TexHandle {
                    id: tex_id,
                    w: dec.w,
                    h: dec.h,
                },
                bytes,
                last_used: self.tick,
            };
            match dec.key.tier {
                TexTier::Card => {
                    self.card_bytes += bytes;
                    self.card_entries.insert(dec.key.url, entry);
                }
                TexTier::Hero => {
                    self.hero_bytes += bytes;
                    self.hero_entries.insert(dec.key.url, entry);
                }
            }
        }
    }

    fn evict_map(
        map: &mut HashMap<String, GpuEntry>,
        total_bytes: &mut usize,
        target_bytes: usize,
        pinned: Option<&str>,
    ) {
        while *total_bytes > target_bytes && map.len() > 1 {
            let Some(oldest) = map
                .iter()
                .filter(|(k, _)| pinned != Some(k.as_str()))
                .min_by_key(|(_, v)| v.last_used)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(e) = map.remove(&oldest) {
                *total_bytes = total_bytes.saturating_sub(e.bytes);
                unsafe {
                    gl::glDeleteTextures(1, &e.handle.id);
                }
            }
        }
    }

    fn enqueue(&mut self, url: &str, tier: TexTier, max_dim: u32, high_priority: bool) {
        if url.is_empty() || self.failed.contains(url) {
            return;
        }
        let present = match tier {
            TexTier::Card => self.card_entries.contains_key(url),
            TexTier::Hero => self.hero_entries.contains_key(url),
        };
        if present {
            return;
        }
        let key = TexKey {
            url: url.to_string(),
            tier,
        };
        if !self.in_flight.insert(key.clone()) {
            // If already queued at low priority and now needed visibly, promote to high priority!
            if high_priority {
                if let Ok(mut guard) = self.queue.0.lock() {
                    if let Some(pos) = guard.low.iter().position(|j| j.key == key) {
                        if let Some(job) = guard.low.remove(pos) {
                            guard.high.push_front(job);
                            self.queue.1.notify_one();
                        }
                    }
                }
            }
            return;
        }
        let job = DecodeJob {
            key: key.clone(),
            max_dim,
            gen: self.gen.load(Ordering::Relaxed),
        };
        if let Ok(mut guard) = self.queue.0.lock() {
            if high_priority {
                guard.high.push_back(job);
                self.queue.1.notify_one();
            } else if guard.low.len() < 128 {
                guard.low.push_back(job);
                self.queue.1.notify_one();
            } else {
                self.in_flight.remove(&key);
            }
        } else {
            self.in_flight.remove(&key);
        }
    }

    /// Low-priority lookahead prefetcher (never blocks or steals bandwidth from visible cards).
    pub fn prefetch(&mut self, url: &str, tier: TexTier) {
        self.enqueue(url, tier, tier.max_dim(), false);
    }

    pub fn prefetch_fallback(&mut self, primary: &str, fallback: &str, tier: TexTier) {
        if !primary.is_empty() && !self.failed.contains(primary) {
            self.enqueue(primary, tier, tier.max_dim(), false);
        } else if !fallback.is_empty() {
            self.enqueue(fallback, tier, tier.max_dim(), false);
        }
    }

    /// Requests a Card texture (portrait poster or wide card thumbnail).
    pub fn get_or_request(&mut self, url: &str, max_dim: u32) -> Option<TexHandle> {
        if url.is_empty() {
            return None;
        }
        self.tick = self.tick.wrapping_add(1);
        if let Some(entry) = self.card_entries.get_mut(url) {
            entry.last_used = self.tick;
            return Some(entry.handle);
        }
        self.enqueue(url, TexTier::Card, max_dim, true);
        None
    }

    /// Requests a Card texture with clean fallback ONLY if primary is empty or failed.
    pub fn get_or_request_fallback(
        &mut self,
        primary: &str,
        fallback: &str,
        max_dim: u32,
    ) -> Option<TexHandle> {
        if !primary.is_empty() && !self.failed.contains(primary) {
            return self.get_or_request(primary, max_dim);
        }
        self.get_or_request(fallback, max_dim)
    }

    /// Requests a sharp 1280px Hero backdrop.
    /// NEVER flashes a blurry 480px portrait poster while downloading: holds the last sharp hero
    /// seamlessly until the new 1280px backdrop is ready in GPU memory!
    pub fn get_or_request_hero(&mut self, primary: &str, fallback: &str) -> Option<TexHandle> {
        let target = if !primary.is_empty() && !self.failed.contains(primary) {
            primary
        } else {
            fallback
        };
        if !target.is_empty() {
            self.tick = self.tick.wrapping_add(1);
            if let Some(entry) = self.hero_entries.get_mut(target) {
                entry.last_used = self.tick;
                let h = entry.handle;
                if self.last_hero_url.as_deref() != Some(target) {
                    self.last_hero_url = Some(target.to_string());
                }
                return Some(h);
            }
            self.enqueue(target, TexTier::Hero, TexTier::Hero.max_dim(), true);
        }
        // Hold the previous sharp hero backdrop while the new one finishes decoding (zero blur/black flash!)
        if let Some(ref prev) = self.last_hero_url {
            if let Some(entry) = self.hero_entries.get_mut(prev) {
                entry.last_used = self.tick;
                return Some(entry.handle);
            }
        }
        None
    }
}

impl Drop for TextureCache {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.queue.0.lock() {
            guard.closed = true;
            self.queue.1.notify_all();
        }
        self.clear_gpu();
    }
}
