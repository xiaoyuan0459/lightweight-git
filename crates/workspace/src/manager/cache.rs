use git_core::diff::DiffResult;
use git_core::log::GitLogSession;
use std::collections::{HashMap, VecDeque};

pub const LOG_CACHE_LIMIT_BYTES: usize = 8 * 1024 * 1024;
pub const DIFF_CACHE_LIMIT_BYTES: usize = 8 * 1024 * 1024;
const MAX_OPEN_LOG_SESSIONS: usize = 4;

pub(super) struct ActiveLogState {
    pub(super) worktree_id: String,
    pub(super) view_gen: u64,
    pub(super) session: GitLogSession,
    pub(super) cached_bytes: usize,
}

#[derive(Default)]
pub(super) struct LogSessionPool {
    entries: HashMap<String, ActiveLogState>,
    order: VecDeque<String>,
}

impl LogSessionPool {
    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }

    pub(super) fn total_bytes(&self) -> usize {
        self.entries.values().fold(0usize, |a, s| a.saturating_add(s.cached_bytes))
    }

    pub(super) fn insert(&mut self, query_id: String, state: ActiveLogState) {
        self.order.retain(|k| k != &query_id);
        self.entries.insert(query_id.clone(), state);
        self.order.push_back(query_id);
        while self.entries.len() > MAX_OPEN_LOG_SESSIONS || (self.entries.len() > 1 && self.total_bytes() > LOG_CACHE_LIMIT_BYTES) {
            let Some(oldest) = self.order.pop_front() else { break };
            self.entries.remove(&oldest);
        }
    }

    pub(super) fn take(&mut self, query_id: &str) -> Option<ActiveLogState> {
        self.order.retain(|k| k != query_id);
        self.entries.remove(query_id)
    }
}

#[derive(Default)]
pub(super) struct DiffCache {
    entries: HashMap<String, (DiffResult, usize)>,
    order: VecDeque<String>,
    pub(super) total_bytes: usize,
}

impl DiffCache {
    pub(super) fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.total_bytes = 0;
    }

    pub(super) fn invalidate_worktree(&mut self, worktree_id: &str) {
        let prefix = format!("{worktree_id}:");
        let mut removed = 0usize;
        self.entries.retain(|k, (_, sz)| {
            if k.starts_with(&prefix) {
                removed = removed.saturating_add(*sz);
                false
            } else {
                true
            }
        });
        if removed > 0 {
            self.order.retain(|k| !k.starts_with(&prefix));
            self.total_bytes = self.total_bytes.saturating_sub(removed);
        }
    }

    pub(super) fn get(&self, key: &str) -> Option<DiffResult> {
        self.entries.get(key).map(|(d, _)| d.clone())
    }

    pub(super) fn insert(&mut self, key: String, diff: DiffResult) {
        let sz = diff.file_header.len() + diff.hunks.iter().map(|h| h.raw_hunk.len() + 128).sum::<usize>() + 256;
        if sz > DIFF_CACHE_LIMIT_BYTES {
            return;
        }
        if let Some((_, old_sz)) = self.entries.remove(&key) {
            self.order.retain(|k| k != &key);
            self.total_bytes = self.total_bytes.saturating_sub(old_sz);
        }
        while self.total_bytes + sz > DIFF_CACHE_LIMIT_BYTES {
            let Some(evict) = self.order.pop_front() else { break };
            if let Some((_, esz)) = self.entries.remove(&evict) {
                self.total_bytes = self.total_bytes.saturating_sub(esz);
            }
        }
        self.total_bytes += sz;
        self.order.push_back(key.clone());
        self.entries.insert(key, (diff, sz));
    }
}
