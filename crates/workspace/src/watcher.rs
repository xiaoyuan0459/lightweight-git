use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const MAX_EXTRA_LIVE_WATCHES: usize = 2;
pub const WATCH_DEBOUNCE: Duration = Duration::from_millis(250);

pub type StaleCallback = Arc<dyn Fn(&str, Option<String>) + Send + Sync>;

fn lock_or_recover<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct WatchEntry {
    _watcher: RecommendedWatcher,
}

struct WatcherState {
    active_id: Option<String>,
    watched_ids: Vec<String>,
    paths: HashMap<String, PathBuf>,
    watchers: HashMap<String, WatchEntry>,
    degraded: HashMap<String, String>,
}

struct DebounceQueue {
    deadlines: HashMap<String, Instant>,
    shutdown: bool,
}

/// Manages OS file system watchers strictly for `{active_id} ∪ watched_ids` (`watched_ids.len() <= 2`)
/// with true trailing-edge 250ms debounce so the final write in a burst is never dropped.
pub struct RepoWatcherManager {
    state: Arc<Mutex<WatcherState>>,
    reconcile_lock: Mutex<()>,
    debounce: Arc<(Mutex<DebounceQueue>, Condvar)>,
    debounce_thread: Mutex<Option<JoinHandle<()>>>,
    on_stale: StaleCallback,
}

impl Drop for RepoWatcherManager {
    fn drop(&mut self) {
        {
            let mut q = lock_or_recover(&self.debounce.0);
            q.shutdown = true;
            q.deadlines.clear();
        }
        self.debounce.1.notify_all();
        if let Some(handle) = lock_or_recover(&self.debounce_thread).take() {
            let _ = handle.join();
        }
    }
}

impl RepoWatcherManager {
    pub fn new(on_stale: StaleCallback) -> Self {
        let debounce = Arc::new((
            Mutex::new(DebounceQueue {
                deadlines: HashMap::new(),
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let dq = Arc::clone(&debounce);
        let cb = Arc::clone(&on_stale);
        let handle = std::thread::spawn(move || loop {
            let mut due = Vec::new();
            {
                let mut q = lock_or_recover(&dq.0);
                loop {
                    if q.shutdown {
                        return;
                    }
                    let now = Instant::now();
                    let next_deadline = q.deadlines.values().copied().min();
                    match next_deadline {
                        Some(t) if t <= now => {
                            q.deadlines.retain(|id, dl| {
                                if *dl <= now {
                                    due.push(id.clone());
                                    false
                                } else {
                                    true
                                }
                            });
                            break;
                        }
                        Some(t) => {
                            let (guard, _) =
                                dq.1.wait_timeout(q, t.saturating_duration_since(now))
                                    .unwrap_or_else(|e| e.into_inner());
                            q = guard;
                        }
                        None => {
                            q = dq.1.wait(q).unwrap_or_else(|e| e.into_inner());
                        }
                    }
                }
            }
            for id in due {
                cb(&id, None);
            }
        });

        Self {
            state: Arc::new(Mutex::new(WatcherState {
                active_id: None,
                watched_ids: Vec::new(),
                paths: HashMap::new(),
                watchers: HashMap::new(),
                degraded: HashMap::new(),
            })),
            reconcile_lock: Mutex::new(()),
            debounce,
            debounce_thread: Mutex::new(Some(handle)),
            on_stale,
        }
    }

    pub fn register_paths_batch(&self, entries: impl IntoIterator<Item = (String, PathBuf, bool)>) {
        {
            let mut st = lock_or_recover(&self.state);
            for (worktree_id, path, watch_live) in entries {
                st.paths.insert(worktree_id.clone(), path);
                if watch_live && !st.watched_ids.iter().any(|id| id == &worktree_id) && st.watched_ids.len() < MAX_EXTRA_LIVE_WATCHES {
                    st.watched_ids.push(worktree_id);
                }
            }
        }
        self.reconcile();
    }

    pub fn register_path(&self, worktree_id: &str, path: PathBuf, watch_live: bool) {
        self.register_paths_batch([(worktree_id.to_string(), path, watch_live)]);
    }

    pub fn set_active(&self, worktree_id: Option<String>) {
        lock_or_recover(&self.state).active_id = worktree_id;
        self.reconcile();
    }

    pub fn set_live_watch(&self, worktree_id: &str, enabled: bool) {
        {
            let mut st = lock_or_recover(&self.state);
            if enabled {
                if !st.watched_ids.iter().any(|id| id == worktree_id) && st.watched_ids.len() < MAX_EXTRA_LIVE_WATCHES {
                    st.watched_ids.push(worktree_id.to_string());
                }
            } else {
                st.watched_ids.retain(|id| id != worktree_id);
            }
        }
        self.reconcile();
    }

    pub fn remove_repo(&self, worktree_id: &str) {
        {
            let mut st = lock_or_recover(&self.state);
            if st.active_id.as_deref() == Some(worktree_id) {
                st.active_id = None;
            }
            st.watched_ids.retain(|id| id != worktree_id);
            st.paths.remove(worktree_id);
            st.watchers.remove(worktree_id);
            st.degraded.remove(worktree_id);
        }
        lock_or_recover(&self.debounce.0).deadlines.remove(worktree_id);
        self.reconcile();
    }

    pub fn active_watcher_count(&self) -> usize {
        lock_or_recover(&self.state).watchers.len()
    }

    pub fn degraded_watches(&self) -> HashMap<String, String> {
        lock_or_recover(&self.state).degraded.clone()
    }

    fn reconcile(&self) {
        let _reconcile_guard = lock_or_recover(&self.reconcile_lock);
        let to_create: Vec<(String, PathBuf)> = {
            let mut st = lock_or_recover(&self.state);
            let mut desired = HashSet::new();
            if let Some(ref active) = st.active_id {
                desired.insert(active.clone());
            }
            for w in &st.watched_ids {
                desired.insert(w.clone());
            }
            st.watchers.retain(|id, _| desired.contains(id));
            st.degraded.retain(|id, _| desired.contains(id));
            desired
                .into_iter()
                .filter(|id| !st.watchers.contains_key(id))
                .filter_map(|id| st.paths.get(&id).cloned().map(|p| (id, p)))
                .collect()
        };

        for (wt_id, path) in to_create {
            let state_arc = Arc::clone(&self.state);
            let debounce = Arc::clone(&self.debounce);
            let cb = Arc::clone(&self.on_stale);
            let id_for_cb = wt_id.clone();

            let watcher_res = notify::recommended_watcher(move |res: Result<Event, notify::Error>| match res {
                Ok(event) => {
                    if should_ignore_git_event(&event) {
                        return;
                    }
                    let mut q = lock_or_recover(&debounce.0);
                    if !q.shutdown {
                        q.deadlines.insert(id_for_cb.clone(), Instant::now() + WATCH_DEBOUNCE);
                        debounce.1.notify_one();
                    }
                }
                Err(err) => {
                    let reason = format!("文件监听降级，请手动刷新 ({err})");
                    lock_or_recover(&state_arc).degraded.insert(id_for_cb.clone(), reason.clone());
                    cb(&id_for_cb, Some(reason));
                }
            });

            match watcher_res {
                Ok(mut watcher) => match watcher.watch(&path, RecursiveMode::Recursive) {
                    Ok(()) => {
                        let mut st = lock_or_recover(&self.state);
                        if st.active_id.as_deref() == Some(wt_id.as_str()) || st.watched_ids.iter().any(|w| w == &wt_id) {
                            st.degraded.remove(&wt_id);
                            st.watchers.insert(wt_id, WatchEntry { _watcher: watcher });
                        }
                    }
                    Err(err) => {
                        let reason = format!("无法监听目录，已降级为手动刷新 ({err})");
                        lock_or_recover(&self.state).degraded.insert(wt_id.clone(), reason.clone());
                        (self.on_stale)(&wt_id, Some(reason));
                    }
                },
                Err(err) => {
                    let reason = format!("创建监听失败，已降级 ({err})");
                    lock_or_recover(&self.state).degraded.insert(wt_id.clone(), reason.clone());
                    (self.on_stale)(&wt_id, Some(reason));
                }
            }
        }
    }
}

pub(crate) fn should_ignore_git_event(event: &Event) -> bool {
    if event.paths.is_empty() {
        return false;
    }
    event.paths.iter().all(|p| is_internal_git_noise(p))
}

fn is_internal_git_noise(path: &Path) -> bool {
    let s = path.to_string_lossy();
    let norm = s.replace('\\', "/");
    let Some(idx) = norm.find("/.git/").or_else(|| norm.starts_with(".git/").then_some(0)) else {
        return false;
    };
    let inside = &norm[idx..];
    inside.contains("/objects/") || inside.ends_with(".lock") || inside.ends_with(".tmp")
}
