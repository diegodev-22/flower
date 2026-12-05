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
};

use super::git::{CommitDetails, read_commit_details};

const CACHE_SIZE: usize = 32;

#[derive(Default)]
pub(crate) struct CommitHover {
    hash: Option<String>,
    top: usize,
    cache: VecDeque<(String, Option<CommitDetails>)>,
    job: Option<Job>,
}

struct Job {
    hash: String,
    result: Receiver<Option<CommitDetails>>,
}

impl CommitHover {
    pub(super) fn update(&mut self, target: Option<(&Path, &str)>) {
        let hash = target.map(|(_, hash)| hash);
        if self.hash.as_deref() != hash {
            self.hash = hash.map(str::to_owned);
            self.top = 0;
        }
        let Some((root, hash)) = target else {
            return;
        };
        if self.needs_poll() || self.details(hash).is_some() {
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

    pub(crate) fn poll(&mut self) -> bool {
        let Some(job) = &self.job else {
            return false;
        };
        let result = match job.result.try_recv() {
            Ok(details) => details,
            Err(TryRecvError::Empty) => return false,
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
