//! Publishes Flower's opt-in activity to Discord Desktop over local Windows IPC.
//!
//! The worker owns the connection so Discord cannot delay terminal input or
//! rendering. The activity contains the localized status, branding, start
//! time, and repository link. With separate consent, it also shows the base
//! name of the active text file.

use std::{
    ffi::{OsStr, OsString},
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::windows::io::AsRawHandle,
    ptr,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};
use windows_sys::Win32::System::Pipes::{PIPE_NOWAIT, PeekNamedPipe, SetNamedPipeHandleState};

use crate::i18n::{Language, Message};

// Public application identifier from the Discord Developer Portal.
const APPLICATION_ID: &str = "1580299982831886440";
// Use the uploaded flower's URL so Discord proxies it instead of sending an
// asset ID that some profile views leave blank.
const ART_ASSET_URL: &str =
    "https://cdn.discordapp.com/app-assets/1580299982831886440/1580304601813352568.png";
const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;
const MAX_FRAME_BYTES: usize = 64 * 1024;
const MAX_DETAILS_BYTES: usize = 128;
const REPLY_TIMEOUT: Duration = Duration::from_secs(1);
const REPLY_POLL: Duration = Duration::from_millis(20);
const CONNECTION_POLL: Duration = Duration::from_secs(1);
const RECONNECT_DELAY: Duration = Duration::from_secs(5);
const FILE_UPDATE_INTERVAL: Duration = Duration::from_secs(5);

#[derive(Clone)]
struct Activity {
    language: Language,
    file_name: Option<OsString>,
}

/// Ties the optional Discord worker to the lifetime of an interactive session.
#[derive(Default)]
pub(crate) struct Presence {
    activity: Option<Activity>,
    next_file_update: Option<Instant>,
    worker: Option<(Sender<Option<Activity>>, JoinHandle<()>)>,
}

impl Presence {
    /// Updates the opted-in activity without waiting on Discord.
    ///
    /// The caller supplies only an opted-in base file name, or `None` for
    /// generic activity. A missing language clears the activity altogether.
    pub(crate) fn update(
        &mut self,
        language: Option<Language>,
        file_name: Option<&OsStr>,
        now: Instant,
    ) {
        let next = language.map(|language| (language, file_name));
        let current = self
            .activity
            .as_ref()
            .map(|activity| (activity.language, activity.file_name.as_deref()));
        if next == current {
            return;
        }

        // Tab switching should publish only the latest name once the interval
        // expires. Removing a shared name or disabling presence never waits.
        if next.is_some_and(|(_, name)| name.is_some()) {
            if current.is_some() && self.next_file_update.is_some_and(|deadline| now < deadline) {
                return;
            }
            self.next_file_update = Some(now + FILE_UPDATE_INTERVAL);
        }

        if self.worker.is_none() && next.is_some() {
            let (send, receive) = mpsc::channel();
            if let Ok(worker) = thread::Builder::new()
                .name("flower-discord".into())
                .spawn(move || publish_activity(receive))
            {
                self.worker = Some((send, worker));
            }
        }
        let activity = next.map(|(language, name)| Activity {
            language,
            file_name: name.map(OsStr::to_os_string),
        });
        if let Some((send, _)) = &self.worker {
            let _ = send.send(activity.clone());
        }
        self.activity = activity;
    }
}

impl Drop for Presence {
    fn drop(&mut self) {
        if let Some((send, worker)) = self.worker.take() {
            drop(send);
            let _ = worker.join();
        }
    }
}

fn publish_activity(updates: Receiver<Option<Activity>>) {
    let mut connection: Option<Connection> = None;
    let mut activity: Option<Activity> = None;
    let mut started_at = 0;
    loop {
        let update = if activity.is_none() {
            updates.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            updates.recv_timeout(if connection.is_some() {
                CONNECTION_POLL
            } else {
                RECONNECT_DELAY
            })
        };
        match update {
            Ok(None) | Err(RecvTimeoutError::Disconnected) => {
                if let Some(mut connection) = connection.take() {
                    let _ = connection.set_activity(Value::Null);
                }
                if update.is_err() {
                    return;
                }
                activity = None;
            }
            Ok(Some(next)) => {
                if activity.is_none() {
                    started_at = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs();
                }
                if let Some(active) = &mut connection
                    && active.set_activity(next.payload(started_at)).is_err()
                {
                    connection = None;
                }
                activity = Some(next);
            }
            Err(RecvTimeoutError::Timeout) => {
                if let Some(active) = &mut connection
                    && active.poll().is_err()
                {
                    connection = None;
                }
            }
        }
        if let Some(activity) = &activity
            && connection.is_none()
        {
            connection = Connection::open()
                .and_then(|mut connection| {
                    connection.set_activity(activity.payload(started_at))?;
                    Ok(connection)
                })
                .ok();
        }
    }
}

impl Activity {
    fn payload(&self, started_at: u64) -> Value {
        json!({
            "type": 0,
            "details": self.details(),
            "assets": { "large_image": ART_ASSET_URL, "large_text": crate::BRAND },
            "timestamps": { "start": started_at },
            "buttons": [{
                "label": self.language.text("discord-presence-repository"),
                "url": env!("CARGO_PKG_REPOSITORY"),
            }],
        })
    }

    /// Keeps the localized details within the RPC text limit in UTF-8 bytes.
    fn details(&self) -> std::borrow::Cow<'static, str> {
        let Some(file_name) = &self.file_name else {
            return self.language.text("discord-presence-detail");
        };
        let file_name: String = file_name
            .to_string_lossy()
            .chars()
            .filter(|character| !character.is_control())
            .collect();
        if file_name.is_empty() {
            return self.language.text("discord-presence-detail");
        }
        let mut details = Message::new("discord-presence-editing")
            .with("file", file_name)
            .render(self.language)
            .into_owned();
        if details.len() > MAX_DETAILS_BYTES {
            let suffix = '…';
            details.truncate(details.floor_char_boundary(MAX_DETAILS_BYTES - suffix.len_utf8()));
            details.push(suffix);
        }
        details.into()
    }
}

/// A byte-mode connection with bounded waits for complete Discord frames.
struct Connection {
    pipe: File,
    nonce: u64,
}

impl Connection {
    fn open() -> io::Result<Self> {
        let pipe = (0..10)
            .find_map(|index| {
                OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(format!(r"\\?\pipe\discord-ipc-{index}"))
                    .ok()
            })
            .ok_or(io::ErrorKind::NotFound)?;
        let mut connection = Self::new(pipe)?;
        connection.send_json(HANDSHAKE, &json!({ "v": 1, "client_id": APPLICATION_ID }))?;
        connection.wait_for(|reply| reply["evt"] == "READY")?;
        Ok(connection)
    }

    fn new(pipe: File) -> io::Result<Self> {
        // SAFETY: `pipe` owns the live handle and `PIPE_NOWAIT` is a valid
        // byte-mode setting. The optional collection arguments are unused.
        let configured = unsafe {
            SetNamedPipeHandleState(pipe.as_raw_handle(), &PIPE_NOWAIT, ptr::null(), ptr::null())
        };
        if configured == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { pipe, nonce: 0 })
    }

    fn set_activity(&mut self, activity: Value) -> io::Result<()> {
        self.nonce += 1;
        let nonce = self.nonce.to_string();
        self.send_json(
            FRAME,
            &json!({
                "cmd": "SET_ACTIVITY",
                "args": { "pid": std::process::id(), "activity": activity },
                "nonce": nonce,
            }),
        )?;
        self.wait_for(|reply| reply["nonce"] == nonce)
    }

    fn send_json(&mut self, opcode: u32, payload: &Value) -> io::Result<()> {
        self.send(opcode, payload.to_string().as_bytes())
    }

    fn send(&mut self, opcode: u32, payload: &[u8]) -> io::Result<()> {
        let mut frame = Vec::with_capacity(8 + payload.len());
        frame.extend_from_slice(&opcode.to_le_bytes());
        frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        frame.extend_from_slice(payload);
        self.pipe.write_all(&frame)
    }

    fn wait_for(&mut self, matches: impl Fn(&Value) -> bool) -> io::Result<()> {
        let deadline = Instant::now() + REPLY_TIMEOUT;
        while Instant::now() < deadline {
            if let Some(reply) = self.poll_until(deadline)? {
                if reply["evt"] == "ERROR" {
                    return Err(io::Error::other("Discord rejected the activity request"));
                }
                if matches(&reply) {
                    return Ok(());
                }
            } else {
                thread::sleep(REPLY_POLL);
            }
        }
        Err(io::ErrorKind::TimedOut.into())
    }

    fn poll(&mut self) -> io::Result<Option<Value>> {
        self.poll_until(Instant::now() + REPLY_TIMEOUT)
    }

    /// Returns immediately for an idle pipe, and reads a started frame by the deadline.
    fn poll_until(&mut self, deadline: Instant) -> io::Result<Option<Value>> {
        let mut header = [0; 8];
        let Some(bytes_read) = self.try_read(&mut header)? else {
            return Ok(None);
        };
        self.read_remaining(&mut header[bytes_read..], deadline)?;
        let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        if length > MAX_FRAME_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut payload = vec![0; length];
        self.read_remaining(&mut payload, deadline)?;
        match opcode {
            FRAME => Ok(Some(serde_json::from_slice(&payload)?)),
            CLOSE => Err(io::ErrorKind::ConnectionAborted.into()),
            PING => {
                self.send(PONG, &payload)?;
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    fn try_read(&mut self, bytes: &mut [u8]) -> io::Result<Option<usize>> {
        let mut available = 0;
        // SAFETY: `self.pipe` owns the handle and `available` is writable.
        // Only the available byte count is requested; no buffer is supplied.
        let peeked = unsafe {
            PeekNamedPipe(
                self.pipe.as_raw_handle(),
                ptr::null_mut(),
                0,
                ptr::null_mut(),
                &mut available,
                ptr::null_mut(),
            )
        };
        if peeked == 0 {
            return Err(io::Error::last_os_error());
        }
        // Windows File::read can report an empty nonblocking pipe as EOF.
        // The peek distinguishes an idle connection from a disconnected one.
        if available == 0 {
            return Ok(None);
        }
        match self.pipe.read(bytes) {
            Ok(0) => Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(count) => Ok(Some(count)),
            Err(error) => Err(error),
        }
    }

    fn read_remaining(&mut self, mut bytes: &mut [u8], deadline: Instant) -> io::Result<()> {
        while !bytes.is_empty() {
            if Instant::now() >= deadline {
                return Err(io::ErrorKind::TimedOut.into());
            }
            if let Some(count) = self.try_read(bytes)? {
                bytes = &mut bytes[count..];
            } else {
                thread::sleep(REPLY_POLL);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../../tests/unit/discord.rs"]
mod tests;
