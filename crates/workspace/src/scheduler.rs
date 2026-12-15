use crate::error::{WorkspaceError, WorkspaceResult};
use git_core::CancelToken;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::{Mutex as AsyncMutex, Notify};

pub const MAX_READ_CONCURRENCY: usize = 2;

fn lock_or_recover<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskPriority {
    Active,
    Background,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskKind {
    Read,
    Write,
}

struct SchedulerState {
    in_flight: usize,
    active_queue: VecDeque<u64>,
    background_queue: VecDeque<u64>,
    next_ticket: u64,
}

struct QueueGuard<'a> {
    scheduler: &'a ReadScheduler,
    ticket: u64,
    armed: bool,
}

impl Drop for QueueGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.scheduler.remove_ticket(self.ticket);
        }
    }
}

/// Priority-aware semaphore limiting concurrent Git reads to `MAX_READ_CONCURRENCY` (2).
/// Formally deadlock-free: uses `Notified::enable()` before locking state (eliminating
/// lost wakeups), RAII `QueueGuard` on drop/cancel, and `CancelToken::on_cancel` wakeups.
pub struct ReadScheduler {
    state: Mutex<SchedulerState>,
    notify: Arc<Notify>,
}

impl Default for ReadScheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl ReadScheduler {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(SchedulerState {
                in_flight: 0,
                active_queue: VecDeque::new(),
                background_queue: VecDeque::new(),
                next_ticket: 1,
            }),
            notify: Arc::new(Notify::new()),
        }
    }

    pub async fn acquire(&self, priority: TaskPriority, cancel: Option<&CancelToken>) -> WorkspaceResult<ReadPermit<'_>> {
        if cancel.is_some_and(CancelToken::is_cancelled) {
            return Err(WorkspaceError::Git(git_core::GitError::Cancelled));
        }
        let ticket = {
            let mut st = lock_or_recover(&self.state);
            if st.in_flight < MAX_READ_CONCURRENCY && st.active_queue.is_empty() && st.background_queue.is_empty() {
                st.in_flight += 1;
                return Ok(ReadPermit { scheduler: self });
            }
            let id = st.next_ticket;
            st.next_ticket += 1;
            match priority {
                TaskPriority::Active => st.active_queue.push_back(id),
                TaskPriority::Background => st.background_queue.push_back(id),
            }
            id
        };

        let mut guard = QueueGuard {
            scheduler: self,
            ticket,
            armed: true,
        };
        if let Some(tok) = cancel {
            let notify = Arc::clone(&self.notify);
            tok.on_cancel(move || notify.notify_waiters());
        }

        loop {
            // Register in Tokio's Notify waiter list BEFORE reading `state` so no release/cancel
            // can slip between our state check and `.await` (provably prevents lost wakeups).
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();

            if cancel.is_some_and(CancelToken::is_cancelled) {
                return Err(WorkspaceError::Git(git_core::GitError::Cancelled));
            }
            {
                let mut st = lock_or_recover(&self.state);
                if st.in_flight < MAX_READ_CONCURRENCY {
                    let is_next = match st.active_queue.front() {
                        Some(&head) => head == ticket,
                        None => st.background_queue.front().copied() == Some(ticket),
                    };
                    if is_next {
                        if st.active_queue.front().copied() == Some(ticket) {
                            st.active_queue.pop_front();
                        } else {
                            st.background_queue.pop_front();
                        }
                        st.in_flight += 1;
                        guard.armed = false;
                        return Ok(ReadPermit { scheduler: self });
                    }
                }
            }
            notified.await;
        }
    }

    fn remove_ticket(&self, ticket: u64) {
        let mut st = lock_or_recover(&self.state);
        st.active_queue.retain(|&t| t != ticket);
        st.background_queue.retain(|&t| t != ticket);
        drop(st);
        self.notify.notify_waiters();
    }

    fn release(&self) {
        let mut st = lock_or_recover(&self.state);
        st.in_flight = st.in_flight.saturating_sub(1);
        drop(st);
        self.notify.notify_waiters();
    }
}

pub struct ReadPermit<'a> {
    scheduler: &'a ReadScheduler,
}

impl Drop for ReadPermit<'_> {
    fn drop(&mut self) {
        self.scheduler.release();
    }
}

/// Serializes mutating Git operations per repository (`repo_id` / common Git dir).
#[derive(Default)]
pub struct RepoWriteLockMap {
    locks: Mutex<HashMap<String, Arc<AsyncMutex<()>>>>,
}

impl RepoWriteLockMap {
    pub fn lock_for(&self, repo_id: &str) -> Arc<AsyncMutex<()>> {
        let mut map = lock_or_recover(&self.locks);
        map.entry(repo_id.to_string())
            .or_insert_with(|| Arc::new(AsyncMutex::new(())))
            .clone()
    }

    pub fn remove(&self, repo_id: &str) {
        lock_or_recover(&self.locks).remove(repo_id);
    }
}

struct TrackedTask {
    worktree_id: String,
    kind: TaskKind,
    cancel: CancelToken,
}

#[derive(Default)]
pub struct TaskRegistry {
    tasks: Mutex<HashMap<String, TrackedTask>>,
}

pub struct TaskGuard<'a> {
    registry: &'a TaskRegistry,
    task_id: String,
}

impl Drop for TaskGuard<'_> {
    fn drop(&mut self) {
        self.registry.unregister(&self.task_id);
    }
}

impl TaskRegistry {
    pub fn track(&self, task_id: String, worktree_id: String, kind: TaskKind, cancel: CancelToken) -> TaskGuard<'_> {
        lock_or_recover(&self.tasks).insert(task_id.clone(), TrackedTask { worktree_id, kind, cancel });
        TaskGuard { registry: self, task_id }
    }

    pub fn unregister(&self, task_id: &str) {
        lock_or_recover(&self.tasks).remove(task_id);
    }

    pub fn cancel_task(&self, task_id: &str) -> WorkspaceResult<bool> {
        let map = lock_or_recover(&self.tasks);
        let Some(task) = map.get(task_id) else {
            return Ok(false);
        };
        if task.kind == TaskKind::Write {
            return Err(WorkspaceError::CancelPendingVerification);
        }
        task.cancel.cancel();
        Ok(true)
    }

    pub fn cancel_reads_for_worktree(&self, worktree_id: &str) {
        for task in lock_or_recover(&self.tasks).values() {
            if task.worktree_id == worktree_id && task.kind == TaskKind::Read {
                task.cancel.cancel();
            }
        }
    }

    pub fn cancel_all_active_reads(&self) {
        for task in lock_or_recover(&self.tasks).values() {
            if task.kind == TaskKind::Read {
                task.cancel.cancel();
            }
        }
    }

    pub fn active_count(&self) -> usize {
        lock_or_recover(&self.tasks).len()
    }
}
