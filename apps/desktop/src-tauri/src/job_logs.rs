use std::{
    collections::{HashMap, VecDeque},
    fmt, fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use pipeline::{QueuedJob, Stage};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{Emitter, State, WebviewWindow};
use tracing::{
    Event, Level, Subscriber,
    field::{Field, Visit},
    span::{Attributes, Id},
};
use tracing_subscriber::{Layer, layer::Context as LayerContext, prelude::*, registry::LookupSpan};

use crate::{BridgeResult, Dashboard, bridge, find_job};

const FILE: &str = "debug.log";
const HISTORY_BYTES: u64 = 512 * 1024;
const POLL_BYTES: u64 = 128 * 1024;
const LINE_BYTES: usize = 16 * 1024;
const DEFAULT_LINES: usize = 600;
const MAX_LINES: usize = 2_000;

#[derive(Clone)]
pub(super) struct JobLog {
    pub dir: PathBuf,
    pub stage: Stage,
}

tokio::task_local! { pub(super) static STAGE_LOG: JobLog; }

impl JobLog {
    pub fn new(job: &QueuedJob) -> Self {
        let dir = job
            .manifest_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_owned();
        Self {
            dir,
            stage: job.event.stage,
        }
    }

    pub fn write(&self, level: LogLevel, source: LogSource, message: &str) {
        let _ = self.append(level, source, message);
    }

    fn append(&self, level: LogLevel, source: LogSource, message: &str) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(FILE);
        if let Ok(metadata) = fs::symlink_metadata(&path) {
            ensure!(
                metadata.file_type().is_file(),
                "The job log is not a regular file"
            );
        }
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        let line = JobLogLine {
            timestamp: Some(
                chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            ),
            stage: Some(self.stage.name().into()),
            level,
            source,
            message: message.chars().take(8_000).collect(),
        };
        let mut bytes = serde_json::to_vec(&line)?;
        bytes.push(b'\n');
        file.write_all(&bytes)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub(super) enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum LogSource {
    Pipeline,
    Ffmpeg,
    Download,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct JobLogLine {
    timestamp: Option<String>,
    stage: Option<String>,
    level: LogLevel,
    source: LogSource,
    message: String,
}

fn decode(bytes: &[u8]) -> JobLogLine {
    if let Ok(line) = serde_json::from_slice(bytes) {
        return line;
    }
    let text = String::from_utf8_lossy(bytes)
        .trim_end_matches('\r')
        .to_owned();
    if let Ok(json) = serde_json::from_slice::<Value>(bytes) {
        let level = match json["level"].as_str() {
            Some("TRACE") => LogLevel::Trace,
            Some("DEBUG") => LogLevel::Debug,
            Some("WARN") => LogLevel::Warn,
            Some("ERROR") => LogLevel::Error,
            _ => LogLevel::Info,
        };
        let fields = json["fields"].as_object();
        let mut message = json["fields"]["message"]
            .as_str()
            .unwrap_or(&text)
            .to_owned();
        if let Some(fields) = fields {
            for (name, value) in fields.iter().filter(|(name, _)| name.as_str() != "message") {
                message.push_str(&format!(" {name}={value}"));
            }
        }
        let target = json["target"].as_str().unwrap_or_default();
        let source =
            if target.contains("torrent") || target.contains("rqbit") || target.contains("donor") {
                LogSource::Download
            } else {
                LogSource::Pipeline
            };
        return JobLogLine {
            timestamp: json["timestamp"].as_str().map(str::to_owned),
            stage: json["span"]["stage"]
                .as_str()
                .or_else(|| json["fields"]["stage"].as_str())
                .map(str::to_owned),
            level,
            source,
            message,
        };
    }
    JobLogLine {
        timestamp: None,
        stage: None,
        level: LogLevel::Info,
        source: LogSource::Pipeline,
        message: text,
    }
}

pub(super) fn install_tracing() -> Result<()> {
    tracing_subscriber::registry().with(JobLayer).try_init()?;
    Ok(())
}

struct JobLayer;

impl<S: Subscriber + for<'lookup> LookupSpan<'lookup>> Layer<S> for JobLayer {
    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: LayerContext<'_, S>) {
        if attributes.metadata().name() == "job_stage"
            && let Some(span) = context.span(id)
            && let Ok(log) = STAGE_LOG.try_with(Clone::clone)
        {
            span.extensions_mut().insert(log);
        }
    }

    fn on_event(&self, event: &Event<'_>, context: LayerContext<'_, S>) {
        let log = STAGE_LOG.try_with(Clone::clone).ok().or_else(|| {
            context.event_scope(event)?
                .find_map(|span| span.extensions().get::<JobLog>().cloned())
        });
        if let Some(log) = log {
            let level = match *event.metadata().level() {
                Level::ERROR => LogLevel::Error,
                Level::WARN => LogLevel::Warn,
                Level::INFO => LogLevel::Info,
                Level::DEBUG => LogLevel::Debug,
                Level::TRACE => return,
            };
            let mut fields = Fields::default();
            event.record(&mut fields);
            let source = if log.stage == Stage::Download {
                LogSource::Download
            } else {
                LogSource::Pipeline
            };
            log.write(
                level,
                source,
                &format!("{}{}", fields.message, fields.extra),
            );
        }
    }
}

#[derive(Default)]
struct Fields {
    message: String,
    extra: String,
}
impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        use fmt::Write;
        if field.name() == "message" {
            self.message = format!("{value:?}");
        } else {
            let _ = write!(self.extra, " {}={value:?}", field.name());
        }
    }
}

struct Cursor {
    file: fs::File,
    identity: same_file::Handle,
    offset: u64,
    bookmark: Vec<u8>,
    partial: Vec<u8>,
    skip_partial: bool,
    truncated: bool,
}

impl Cursor {
    fn new(mut file: fs::File, offset: u64) -> io::Result<Self> {
        let identity = same_file::Handle::from_file(file.try_clone()?)?;
        let skip_partial = if offset != 0 {
            file.seek(SeekFrom::Start(offset - 1))?;
            let mut prior = [0];
            file.read_exact(&mut prior)?;
            prior[0] != b'\n'
        } else {
            false
        };
        Ok(Self {
            file,
            identity,
            offset,
            bookmark: Vec::new(),
            partial: Vec::new(),
            skip_partial,
            truncated: false,
        })
    }

    fn read(&mut self, limit: u64) -> io::Result<Vec<JobLogLine>> {
        self.file.seek(SeekFrom::Start(self.offset))?;
        let mut bytes = Vec::new();
        (&mut self.file).take(limit).read_to_end(&mut bytes)?;
        self.offset += bytes.len() as u64;
        if !bytes.is_empty() {
            self.bookmark.extend_from_slice(&bytes);
            if self.bookmark.len() > 64 {
                self.bookmark.drain(..self.bookmark.len() - 64);
            }
        }
        let mut lines = Vec::new();
        for byte in bytes {
            if byte == b'\n' {
                if !self.skip_partial && !self.partial.is_empty() {
                    let mut line = decode(&self.partial);
                    if self.truncated {
                        line.message.push_str(" … [line truncated]");
                    }
                    lines.push(line);
                }
                self.partial.clear();
                self.skip_partial = false;
                self.truncated = false;
            } else if !self.skip_partial {
                if self.partial.len() < LINE_BYTES {
                    self.partial.push(byte);
                } else {
                    self.truncated = true;
                }
            }
        }
        Ok(lines)
    }

    fn continues_in(&self, next: &mut fs::File) -> io::Result<bool> {
        if next.metadata()?.len() < self.offset {
            return Ok(false);
        }
        // A log may be truncated and rewritten between polls, even past the
        // old size. Check bytes immediately before the cursor as well as ID.
        let length = self.bookmark.len();
        next.seek(SeekFrom::Start(self.offset - length as u64))?;
        let mut bytes = [0; 64];
        match next.read_exact(&mut bytes[..length]) {
            Ok(()) => Ok(bytes[..length] == self.bookmark),
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
            Err(error) => Err(error),
        }
    }
}

fn open_log(path: &Path) -> io::Result<Option<fs::File>> {
    match fs::symlink_metadata(path) {
        Ok(info) if info.file_type().is_file() => match fs::File::open(path) {
            Ok(file) => Ok(Some(file)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        },
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The job log is not a regular file",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

struct Tail {
    path: PathBuf,
    cursor: Option<Cursor>,
}

impl Tail {
    fn snapshot(path: PathBuf, count: usize) -> io::Result<(Self, Vec<JobLogLine>)> {
        let mut tail = Self { path, cursor: None };
        let Some(file) = open_log(&tail.path)? else {
            return Ok((tail, Vec::new()));
        };
        let length = file.metadata()?.len();
        let mut cursor = Cursor::new(file, length.saturating_sub(HISTORY_BYTES))?;
        let lines = cursor.read(length.min(HISTORY_BYTES))?;
        let mut recent = VecDeque::with_capacity(count);
        for line in lines {
            if recent.len() == count {
                recent.pop_front();
            }
            recent.push_back(line);
        }
        tail.cursor = Some(cursor);
        Ok((tail, recent.into()))
    }

    fn poll(&mut self) -> io::Result<Vec<JobLogLine>> {
        if let Some(mut file) = open_log(&self.path)? {
            let identity = same_file::Handle::from_file(file.try_clone()?)?;
            let rotated = match &self.cursor {
                Some(cursor) => cursor.identity != identity || !cursor.continues_in(&mut file)?,
                None => true,
            };
            if rotated {
                let mut late = self
                    .cursor
                    .take()
                    .filter(|cursor| cursor.identity != identity)
                    .and_then(|mut cursor| cursor.read(POLL_BYTES).ok())
                    .unwrap_or_default();
                let mut cursor = Cursor::new(file, 0)?;
                late.extend(cursor.read(POLL_BYTES)?);
                self.cursor = Some(cursor);
                return Ok(late);
            }
        }
        self.cursor
            .as_mut()
            .map(|cursor| cursor.read(POLL_BYTES))
            .transpose()
            .map(Option::unwrap_or_default)
    }
}

#[derive(Default)]
pub(super) struct LogWatchers {
    active: Mutex<HashMap<(String, String, String), tauri::async_runtime::JoinHandle<()>>>,
    next: AtomicU64,
}

impl LogWatchers {
    pub fn clear_window(&self, window: &str) {
        if let Ok(mut active) = self.active.lock() {
            active.retain(|(label, _, _), watch| {
                if label != window {
                    return true;
                }
                watch.abort();
                false
            });
        }
    }
}

#[derive(Serialize)]
pub(super) struct Snapshot {
    watch_id: String,
    lines: Vec<JobLogLine>,
}

#[derive(Clone, Serialize)]
struct LineEvent<'a> {
    job_id: &'a str,
    watch_id: &'a str,
    line: JobLogLine,
}

async fn path(state: &Dashboard, id: &str) -> Result<PathBuf> {
    ensure!(
        !id.is_empty()
            && id.len() <= 128
            && id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')),
        "Invalid job ID"
    );
    let job = find_job(state, id.to_owned()).await?;
    let dir = super::job_dir(&job)?;
    let root = state.root.join("jobs");
    ensure!(
        dir.file_name().is_some_and(|name| name == id) && dir.parent() == Some(root.as_path()),
        "Invalid job log directory"
    );
    if let Ok(metadata) = fs::symlink_metadata(dir) {
        ensure!(
            metadata.file_type().is_dir()
                && dir.canonicalize()?.parent() == Some(root.canonicalize()?.as_path()),
            "Invalid job log directory"
        );
    }
    Ok(dir.join(FILE))
}

async fn history(
    state: &Dashboard,
    id: &str,
    lines: Option<usize>,
) -> Result<(Tail, Vec<JobLogLine>)> {
    let path = path(state, id).await?;
    let count = lines.unwrap_or(DEFAULT_LINES).clamp(1, MAX_LINES);
    Ok(tauri::async_runtime::spawn_blocking(move || Tail::snapshot(path, count)).await??)
}

#[tauri::command]
pub(super) async fn get_job_logs(
    job_id: String,
    tail_lines: Option<usize>,
    state: State<'_, Dashboard>,
) -> BridgeResult<Vec<JobLogLine>> {
    bridge(
        history(&state, &job_id, tail_lines)
            .await
            .map(|(_, lines)| lines),
    )
}

#[tauri::command]
pub(super) async fn watch_job_logs(
    job_id: String,
    window: WebviewWindow,
    state: State<'_, Dashboard>,
    watchers: State<'_, LogWatchers>,
) -> BridgeResult<Snapshot> {
    bridge(
        async {
            let (mut tail, lines) = history(&state, &job_id, None).await?;
            let watch_id = watchers.next.fetch_add(1, Ordering::Relaxed).to_string();
            let key = (window.label().to_owned(), job_id.clone(), watch_id.clone());
            let id = watch_id.clone();
            let event_window = window.clone();
            let mut active = watchers
                .active
                .lock()
                .ok()
                .context("Job log watchers are unavailable")?;
            let task = tauri::async_runtime::spawn(async move {
                let mut error_reported = false;
                loop {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    let work = tauri::async_runtime::spawn_blocking(move || {
                        let result = tail.poll();
                        (tail, result)
                    })
                    .await;
                    let Ok((next, result)) = work else { break };
                    tail = next;
                    let lines = match result {
                        Ok(lines) => {
                            error_reported = false;
                            lines
                        }
                        Err(error) if !error_reported => {
                            error_reported = true;
                            vec![JobLogLine {
                                timestamp: None,
                                stage: None,
                                level: LogLevel::Warn,
                                source: LogSource::Pipeline,
                                message: format!("Could not read debug.log: {error}"),
                            }]
                        }
                        Err(_) => continue,
                    };
                    for line in lines {
                        if event_window
                            .emit_to(
                                event_window.label(),
                                "job-log-line",
                                LineEvent {
                                    job_id: &job_id,
                                    watch_id: &id,
                                    line,
                                },
                            )
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            });
            active.insert(key, task);
            Ok(Snapshot { watch_id, lines })
        }
        .await,
    )
}

#[tauri::command]
pub(super) fn unwatch_job_logs(
    job_id: String,
    watch_id: Option<String>,
    window: WebviewWindow,
    watchers: State<'_, LogWatchers>,
) {
    if let Ok(mut active) = watchers.active.lock() {
        active.retain(|(label, job, id), task| {
            if label != window.label()
                || job != &job_id
                || watch_id.as_ref().is_some_and(|expected| expected != id)
            {
                return true;
            }
            task.abort();
            false
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn messages(lines: Vec<JobLogLine>) -> Vec<String> {
        lines.into_iter().map(|line| line.message).collect()
    }

    #[test]
    fn follows_late_creation_partial_lines_rotation_and_truncation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(FILE);
        let (mut tail, history) = Tail::snapshot(path.clone(), 2)?;
        assert!(history.is_empty());
        fs::write(&path, b"one\npart")?;
        assert_eq!(messages(tail.poll()?), ["one"]);
        fs::OpenOptions::new()
            .append(true)
            .open(&path)?
            .write_all(b"ial\n")?;
        assert_eq!(messages(tail.poll()?), ["partial"]);

        let old = dir.path().join("debug.log.1");
        fs::rename(&path, &old)?;
        fs::OpenOptions::new()
            .append(true)
            .open(&old)?
            .write_all(b"last old line\n")?;
        fs::write(&path, b"rotated\n")?;
        assert_eq!(messages(tail.poll()?), ["last old line", "rotated"]);

        fs::write(&path, b"truncated and rewritten\none more line\n")?;
        assert_eq!(
            messages(tail.poll()?),
            ["truncated and rewritten", "one more line"]
        );
        assert!(tail.poll()?.is_empty());
        let (_, history) = Tail::snapshot(path, 1)?;
        assert_eq!(messages(history), ["one more line"]);
        Ok(())
    }

    #[test]
    fn decodes_existing_tracing_logs() {
        let line = decode(br#"{"timestamp":"2026-12-15T12:00:00Z","level":"WARN","fields":{"message":"torrent stalled","peers":0},"span":{"stage":"download"},"target":"fetcher::torrent"}"#);
        assert!(matches!(line.level, LogLevel::Warn));
        assert!(matches!(line.source, LogSource::Download));
        assert_eq!(line.stage.as_deref(), Some("download"));
        assert_eq!(line.message, "torrent stalled peers=0");
    }
}
