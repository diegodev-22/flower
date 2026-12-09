//! Owns read-only image tabs and schedules decoding for the visible panes.
//!
//! Only one decode runs at a time. An outcome is applied only to a tab that
//! still has the same path and file version.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
    time::SystemTime,
};

use crate::editor::image::ImagePreview;

use super::{App, Tab};

/// Tracks which on-disk image an asynchronous result describes.
#[derive(Clone, Copy, PartialEq, Eq)]
struct FileVersion {
    size: u64,
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
}

impl FileVersion {
    fn read(path: &Path) -> io::Result<Self> {
        let metadata = fs::symlink_metadata(path)?;
        if !metadata.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Not a regular file",
            ));
        }
        Ok(Self {
            size: metadata.len(),
            modified: metadata.modified().ok(),
            created: metadata.created().ok(),
        })
    }
}

pub(crate) enum ImageState {
    Pending,
    Ready(ImagePreview),
    Failed(io::Error),
}

/// Keeps the image's path and preview, without allocating a text buffer.
pub(crate) struct ImageTab {
    pub(super) path: PathBuf,
    pub(crate) state: ImageState,
    version: Option<FileVersion>,
}

impl ImageTab {
    pub(super) fn open(path: PathBuf) -> io::Result<Self> {
        let version = FileVersion::read(&path)?;
        Ok(Self {
            path,
            state: ImageState::Pending,
            version: Some(version),
        })
    }

    pub(super) fn refresh(&mut self) {
        match FileVersion::read(&self.path) {
            Ok(version) if Some(version) != self.version => {
                self.version = Some(version);
                self.state = ImageState::Pending;
            }
            Err(error) if self.version.take().is_some() => {
                self.state = ImageState::Failed(error);
            }
            _ => {}
        }
    }
}

pub(super) struct ImageJob {
    path: PathBuf,
    version: FileVersion,
    result: Receiver<io::Result<ImagePreview>>,
}

impl ImageJob {
    fn start(path: PathBuf, version: FileVersion) -> io::Result<Self> {
        let (sender, result) = mpsc::channel();
        let source = path.clone();
        thread::Builder::new()
            .name("flower-image-preview".into())
            .spawn(move || {
                let _ = sender.send(ImagePreview::open(&source));
            })?;
        Ok(Self {
            path,
            version,
            result,
        })
    }
}

impl App {
    /// Checks for an updated file in either visible image pane.
    pub(super) fn refresh_images(&mut self) {
        for index in self.image_candidates().into_iter().flatten() {
            if let Tab::Image(tab) = &mut self.tabs[index] {
                tab.refresh();
            }
        }
    }

    /// Accepts a finished decode and starts the next visible request.
    pub(crate) fn update_images(&mut self) -> bool {
        let mut redraw = false;
        if let Some(job) = &self.image_job {
            let result = match job.result.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => Err(io::Error::other("Image decoder stopped")),
            };
            if let Some(Tab::Image(tab)) = self.tabs.iter_mut().find(|tab| tab.path() == job.path) {
                tab.refresh();
                if tab.version == Some(job.version) {
                    tab.state = match result {
                        Ok(preview) => ImageState::Ready(preview),
                        Err(error) => ImageState::Failed(error),
                    };
                }
                redraw = true;
            }
            self.image_job = None;
        }

        let next = self.image_candidates().into_iter().flatten().find(|&index| {
            matches!(&self.tabs[index], Tab::Image(tab) if matches!(tab.state, ImageState::Pending))
        });
        if let Some(Tab::Image(tab)) = next.and_then(|index| self.tabs.get_mut(index))
            && let Some(version) = tab.version
        {
            match ImageJob::start(tab.path.clone(), version) {
                Ok(job) => self.image_job = Some(job),
                Err(error) => {
                    tab.state = ImageState::Failed(error);
                    redraw = true;
                }
            }
        }
        redraw
    }

    pub(crate) fn images_busy(&self) -> bool {
        self.image_job.is_some()
    }

    fn image_candidates(&self) -> [Option<usize>; 2] {
        let active = self.active_tab_index();
        let other = self.editor_tab_index(self.editor_side.other());
        [active, other.filter(|&index| Some(index) != active)]
    }
}
