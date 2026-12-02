//! Runs one local rust-analyzer session for the current Cargo project.
//!
//! Process I/O and JSON parsing stay off the editor thread. Synchronization is
//! demand-driven: send the current Rust buffer before requesting completion.

pub(crate) mod completion;
mod protocol;

use std::{
    env,
    ffi::OsStr,
    io::{self, BufReader},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use url::Url;

use completion::{Suggestion, suggestions};
use protocol::{read_message, write_message};

/// Caps synchronization work for the editor and the local analysis process.
pub(crate) const MAX_DOCUMENT_BYTES: usize = 1024 * 1024;

/// A snapshot of the document and caret at the time of a completion request.
pub(crate) struct Request {
    pub(crate) path: PathBuf,
    pub(crate) text: String,
    pub(crate) position: Value,
    pub(crate) caret: usize,
}

#[derive(Debug)]
pub(crate) enum Failure {
    Missing,
    Connection(io::Error),
    Request(String),
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self::Connection(error)
    }
}

/// A handle to a background session with at most one queued request.
pub(crate) struct Client {
    pub(crate) root: PathBuf,
    requests: SyncSender<Request>,
    replies: Receiver<Result<Vec<Suggestion>, Failure>>,
    stopped: Arc<AtomicBool>,
}

impl Client {
    /// Starts the background worker. Process startup failures arrive via `poll`.
    ///
    /// # Errors
    ///
    /// Returns an error if the worker thread cannot start.
    pub(crate) fn start(root: PathBuf) -> io::Result<Self> {
        let (requests, work) = mpsc::sync_channel(1);
        let (results, replies) = mpsc::sync_channel(1);
        let stopped = Arc::new(AtomicBool::new(false));
        let worker_stopped = stopped.clone();
        let directory = root.clone();
        thread::Builder::new()
            .name("noria-lsp".into())
            .spawn(move || {
                let result = (|| -> Result<(), Failure> {
                    let mut session = Session::start(&directory, &worker_stopped)?;
                    session.initialize(&directory)?;
                    while !worker_stopped.load(Ordering::Relaxed) {
                        match work.recv_timeout(Duration::from_millis(100)) {
                            Ok(request) => {
                                let reply = session.complete(request);
                                let disconnected = matches!(reply, Err(Failure::Connection(_)));
                                if results.send(reply).is_err() || disconnected {
                                    break;
                                }
                            }
                            Err(mpsc::RecvTimeoutError::Timeout) => {
                                while let Ok(message) = session.messages.try_recv() {
                                    session.answer_request(&message?)?;
                                }
                            }
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    }
                    session.shutdown();
                    Ok(())
                })();
                if let Err(error) = result {
                    let _ = results.send(Err(error));
                }
            })?;
        Ok(Self {
            root,
            requests,
            replies,
            stopped,
        })
    }

    /// Queues a request without waiting for the server or writing to its pipe.
    pub(crate) fn request(&self, request: Request) -> bool {
        self.requests.try_send(request).is_ok()
    }

    /// Takes a response without blocking the editor event loop.
    pub(crate) fn poll(&self) -> Option<Result<Vec<Suggestion>, Failure>> {
        match self.replies.try_recv() {
            Ok(response) => Some(response),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err(io::Error::from(io::ErrorKind::BrokenPipe).into()))
            }
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
    }
}

struct Session<'a> {
    child: Child,
    #[cfg(windows)]
    _job: Option<crate::terminal::console::job::Job>,
    messages: Receiver<io::Result<Value>>,
    stopped: &'a AtomicBool,
    document: Option<(Url, String)>,
    version: i64,
    next_id: i64,
    indexing: bool,
}

impl<'a> Session<'a> {
    fn start(root: &Path, stopped: &'a AtomicBool) -> Result<Self, Failure> {
        let executable = analyzer().ok_or(Failure::Missing)?;
        let mut command = Command::new(&executable);
        // A rustup proxy can be found even when an older terminal has a stale PATH.
        // Make Cargo visible to the server launched through that proxy.
        let path = env::var_os("PATH").unwrap_or_default();
        if let Ok(path) = env::join_paths(
            executable
                .parent()
                .into_iter()
                .map(Path::to_owned)
                .chain(env::split_paths(&path)),
        ) {
            command.env("PATH", path);
        }
        command
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let child = match command.spawn() {
            Ok(child) => child,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(Failure::Missing),
            Err(error) => return Err(error.into()),
        };
        let (output, messages) = mpsc::sync_channel(32);
        let mut session = Self {
            child,
            #[cfg(windows)]
            _job: None,
            messages,
            stopped,
            document: None,
            version: 0,
            next_id: 0,
            indexing: true,
        };
        #[cfg(windows)]
        {
            use crate::terminal::console::job::Job;
            use std::os::windows::io::AsRawHandle;
            session._job = Some(Job::attach_handle(session.child.as_raw_handle())?);
        }
        let stdout = session
            .child
            .stdout
            .take()
            .ok_or_else(|| io::Error::from(io::ErrorKind::BrokenPipe))?;
        thread::Builder::new()
            .name("noria-lsp-reader".into())
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                loop {
                    let message = read_message(&mut reader);
                    let failed = message.is_err();
                    if output.send(message).is_err() || failed {
                        break;
                    }
                }
            })?;
        Ok(session)
    }

    fn initialize(&mut self, root: &Path) -> Result<(), Failure> {
        let uri = file_uri(root)?;
        self.call(
            "initialize",
            &json!({
                "processId": std::process::id(),
                "rootUri": uri.as_str(),
                "capabilities": {
                    "general": {"positionEncodings": ["utf-16"]},
                    "textDocument": {"completion": {"completionItem": {"snippetSupport": false}}},
                    "experimental": {"serverStatusNotification": true}
                },
                "initializationOptions": {
                    "checkOnSave": false,
                    "cachePriming": {"enable": false},
                    "numThreads": thread::available_parallelism().map_or(1, |count| count.get().min(2)),
                    "cargo": {"buildScripts": {"enable": false}},
                    "procMacro": {"enable": false}
                }
            }),
        )?;
        self.notify("initialized", json!({}))?;
        Ok(())
    }

    fn complete(&mut self, request: Request) -> Result<Vec<Suggestion>, Failure> {
        let uri = file_uri(&request.path)?;
        match &mut self.document {
            Some((open, text)) if *open == uri => {
                if *text != request.text {
                    self.version += 1;
                    *text = request.text;
                    self.notify("textDocument/didChange", json!({
                        "textDocument": {"uri": uri.as_str(), "version": self.version},
                        "contentChanges": [{"text": self.document.as_ref().map(|(_, text)| text)}]
                    }))?;
                }
            }
            _ => {
                if let Some((open, _)) = self.document.take() {
                    self.notify(
                        "textDocument/didClose",
                        json!({"textDocument": {"uri": open.as_str()}}),
                    )?;
                }
                self.version = 1;
                self.notify("textDocument/didOpen", json!({
                    "textDocument": {"uri": uri.as_str(), "languageId": "rust", "version": self.version, "text": request.text}
                }))?;
                self.document = Some((uri.clone(), request.text));
            }
        }
        let params = json!({
            "textDocument": {"uri": uri.as_str()},
            "position": request.position,
            "context": {"triggerKind": 1}
        });
        let deadline = Instant::now() + Duration::from_secs(12);
        let result = loop {
            let result = self.call("textDocument/completion", &params)?;
            if !result.is_null() || !self.indexing || Instant::now() >= deadline {
                break result;
            }
            // rust-analyzer may return null while it discovers the project.
            // Retry without asking for keystrokes or blocking the editor.
            let retry = Instant::now() + Duration::from_millis(500);
            loop {
                match self.receive(retry) {
                    Ok(message) => self.answer_request(&message)?,
                    Err(error) if error.kind() == io::ErrorKind::TimedOut => break,
                    Err(error) => return Err(error.into()),
                }
            }
        };
        Ok(self.document.as_ref().map_or_else(Vec::new, |(_, text)| {
            suggestions(&result, text, request.caret)
        }))
    }

    fn notify(&mut self, method: &str, params: Value) -> io::Result<()> {
        self.send(&json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }

    fn send(&mut self, message: &Value) -> io::Result<()> {
        write_message(
            self.child.stdin.as_mut().ok_or(io::ErrorKind::BrokenPipe)?,
            message,
        )
    }

    fn call(&mut self, method: &str, params: &Value) -> Result<Value, Failure> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let message = self.receive(deadline)?;
            if message.get("method").is_none() && message["id"] == id {
                return if let Some(error) = message["error"]["message"].as_str() {
                    Err(Failure::Request(error.to_owned()))
                } else {
                    Ok(message["result"].clone())
                };
            }
            self.answer_request(&message)?;
        }
    }

    fn receive(&self, deadline: Instant) -> io::Result<Value> {
        loop {
            if self.stopped.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Language server response",
                ));
            }
            match self
                .messages
                .recv_timeout(remaining.min(Duration::from_millis(50)))
            {
                Ok(message) => return message,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
            }
        }
    }

    fn answer_request(&mut self, message: &Value) -> io::Result<()> {
        if message["method"] == "experimental/serverStatus" {
            self.indexing = message["params"]["quiescent"] == false;
        }
        let (Some(method), Some(id)) = (message["method"].as_str(), message.get("id")) else {
            return Ok(());
        };
        let response = if method == "workspace/configuration" {
            let count = message["params"]["items"].as_array().map_or(0, Vec::len);
            json!({"jsonrpc": "2.0", "id": id, "result": vec![Value::Null; count]})
        } else {
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Method not supported"}})
        };
        self.send(&response)
    }

    fn shutdown(&mut self) {
        // Give rust-analyzer a chance to shut down even after the UI drops the client.
        let id = self.next_id;
        if self
            .send(&json!({"jsonrpc": "2.0", "id": id, "method": "shutdown"}))
            .is_err()
        {
            return;
        }
        let deadline = Instant::now() + Duration::from_millis(400);
        while let Ok(Ok(message)) = self
            .messages
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            if message.get("method").is_none() && message["id"] == id {
                let _ = self.send(&json!({"jsonrpc": "2.0", "method": "exit"}));
                let _ = self.child.stdin.take();
                break;
            }
        }
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn analyzer() -> Option<PathBuf> {
    let path = env::var_os("PATH").unwrap_or_default();
    let cargo = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join(".cargo")))
        .map(|home| home.join("bin"));
    let name = if cfg!(windows) {
        "rust-analyzer.exe"
    } else {
        "rust-analyzer"
    };
    env::split_paths(&path)
        .chain(cargo)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|path| path.is_file())
}

/// Finds the nearest Cargo manifest above a Rust source file.
pub(crate) fn cargo_root(path: &Path) -> Option<&Path> {
    if !path.extension()?.eq_ignore_ascii_case(OsStr::new("rs")) {
        return None;
    }
    path.parent()?
        .ancestors()
        .find(|dir| dir.join("Cargo.toml").is_file())
}

fn file_uri(path: &Path) -> io::Result<Url> {
    Url::from_file_path(path)
        .map_err(|()| io::Error::new(io::ErrorKind::InvalidInput, "Invalid file URI"))
}
