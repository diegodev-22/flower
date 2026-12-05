//! Fetches details only for hovered commits, independently of status and commands.
//!
//! A bounded cache avoids recomputing diffs when revisiting recent commits.
//! Work for one hover may finish after the pointer has moved; results stay
//! associated with the hash that requested them.

use std::{
    collections::VecDeque,
    path::Path,
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::{Duration, Instant},
};

use super::git::{CommitDetails, read_commit_details};

const CACHE_SIZE: usize = 32;
const HOVER_DELAY: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub(crate) struct CommitHover {
    hash: Option<String>,
    reveal_at: Option<Instant>,
    top: usize,
    cache: VecDeque<(String, Option<CommitDetails>)>,
    job: Option<Job>,
}

struct Job {
    hash: String,
    result: Receiver<Option<CommitDetails>>,
}

impl CommitHover {
    pub(super) fn update(&mut self, target: Option<(&Path, &str)>, now: Instant) {
        let hash = target.map(|(_, hash)| hash);
        if self.hash.as_deref() != hash {
            self.hash = hash.map(str::to_owned);
            self.reveal_at = hash.map(|_| now + HOVER_DELAY);
            self.top = 0;
        }
        let Some((root, hash)) = target else {
            return;
        };
        if !self.is_visible(hash) || self.needs_poll() || self.details(hash).is_some() {
            return;
        }
        let (send, result) = mpsc::channel();
        let root = root.to_path_buf();
        let revision = hash.to_owned();
        if thread::Builder::new()
            .spawn(move || {
                let _ = send.send(read_commit_details(&root, &revision).ok());
            })
            .is_ok()
        {
            self.job = Some(Job {
                hash: hash.to_owned(),
                result,
            });
        } else {
            self.remember(hash.to_owned(), None);
        }
    }

    pub(crate) fn needs_poll(&self) -> bool {
        self.job.is_some()
    }

    /// Wakes the event loop when an uninterrupted hover reaches its delay.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.reveal_at
    }

    pub(crate) fn is_visible(&self, hash: &str) -> bool {
        self.hash.as_deref() == Some(hash) && self.reveal_at.is_none()
    }

    /// Makes a settled tooltip visible and receives any finished Git request.
    pub(crate) fn poll(&mut self, now: Instant) -> bool {
        let reveal = self.reveal_at.is_some_and(|deadline| now >= deadline);
        if reveal {
            self.reveal_at = None;
        }
        let Some(job) = &self.job else {
            return reveal;
        };
        let result = match job.result.try_recv() {
            Ok(details) => details,
            Err(TryRecvError::Empty) => return reveal,
            Err(TryRecvError::Disconnected) => None,
        };
        if let Some(job) = self.job.take() {
            self.remember(job.hash, result);
        }
        true
    }

    fn remember(&mut self, hash: String, result: Option<CommitDetails>) {
        if self.cache.len() == CACHE_SIZE {
            self.cache.pop_front();
        }
        self.cache.push_back((hash, result));
    }

    /// Distinguishes a cached read failure from a request still being loaded.
    pub(crate) fn details(&self, hash: &str) -> Option<Option<&CommitDetails>> {
        self.cache
            .iter()
            .find(|(revision, _)| revision == hash)
            .map(|(_, result)| result.as_ref())
    }

    pub(crate) fn top(&self, hash: &str) -> usize {
        if self.hash.as_deref() == Some(hash) {
            self.top
        } else {
            0
        }
    }

    pub(crate) fn scroll(&mut self, delta: isize, last: usize) {
        self.top = self.top.min(last).saturating_add_signed(delta).min(last);
    }
}
