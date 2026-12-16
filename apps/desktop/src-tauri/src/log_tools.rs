use std::{
    ffi::OsStr,
    fs,
    future::pending,
    io::{self, Write},
    path::PathBuf,
    process::Stdio,
    time::Duration,
};

use anyhow::{Context, Result};
use pipeline::{ProcessError, Stage, run_process_streaming};
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::job_logs::{JobLog, LogLevel, LogSource, STAGE_LOG};

#[derive(Serialize, Deserialize)]
struct Settings {
    dir: PathBuf,
    stage: Stage,
}

const TOOLS: [&str; 2] = ["ffmpeg", "ffprobe"];

pub(super) struct MediaTools {
    directory: Option<tempfile::TempDir>,
}

impl MediaTools {
    pub fn for_stage(log: &JobLog) -> Self {
        match Self::prepare(log) {
            Ok(tools) => tools,
            Err(error) => {
                log.write(
                    LogLevel::Warn,
                    LogSource::Pipeline,
                    &format!("Media subprocess logging is unavailable: {error:#}"),
                );
                Self { directory: None }
            }
        }
    }

    fn prepare(log: &JobLog) -> Result<Self> {
        if !cfg!(any(windows, target_os = "linux")) {
            return Ok(Self { directory: None });
        }
        fs::create_dir_all(&log.dir)?;
        let directory = tempfile::Builder::new()
            .prefix(".log-tools-")
            .tempdir_in(&log.dir)?;
        let executable = std::env::current_exe()?;
        for tool in TOOLS {
            let path = directory.path().join(proxy_name(tool));
            #[cfg(windows)]
            if fs::hard_link(&executable, &path).is_err() {
                fs::copy(&executable, &path)?;
            }
            #[cfg(unix)]
            std::os::unix::fs::symlink(&executable, &path)?;
        }
        let settings = Settings {
            dir: log.dir.clone(),
            stage: log.stage,
        };
        fs::write(
            directory.path().join("job-tool.json"),
            serde_json::to_vec(&settings)?,
        )?;
        Ok(Self {
            directory: Some(directory),
        })
    }

    pub fn path(&self, tool: &str) -> PathBuf {
        self.directory.as_ref().map_or_else(
            || PathBuf::from(tool),
            |dir| dir.path().join(proxy_name(tool)),
        )
    }
}

fn proxy_name(tool: &str) -> String {
    format!("onepace-log-{tool}{}", std::env::consts::EXE_SUFFIX)
}

pub(super) fn active_tools() -> Option<MediaTools> {
    STAGE_LOG.try_with(MediaTools::for_stage).ok()
}

/// The same executable can be invoked through a per-stage media tool path.
/// This keeps stdout and the caller's diagnostics intact without shell shims.
pub(super) fn run_if_proxy() -> Option<i32> {
    let mut args = std::env::args_os();
    let invoked = PathBuf::from(args.next()?);
    let tool = TOOLS
        .into_iter()
        .find(|tool| invoked.file_name() == Some(OsStr::new(&proxy_name(tool))))?;
    let result = (|| -> Result<i32> {
        let config = invoked
            .parent()
            .context("Missing media tool directory")?
            .join("job-tool.json");
        let settings: Settings = serde_json::from_slice(&fs::read(config)?)?;
        let log = JobLog {
            dir: settings.dir,
            stage: settings.stage,
        };
        let args: Vec<_> = args.collect();
        let inject = tool == "ffmpeg" && !args.iter().any(|arg| arg == "-progress");
        let binary = std::env::var_os(match tool {
            "ffmpeg" => "ONEPACE_FFMPEG_PATH",
            "ffprobe" => "ONEPACE_FFPROBE_PATH",
            _ => "",
        })
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::settings::resolve_tool_executable(tool));
        let mut command = Command::new(binary);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000);
        command.stdin(Stdio::inherit()).stdout(Stdio::inherit());
        if inject {
            command.args(["-nostats", "-stats_period", "1", "-progress", "pipe:2"]);
        }
        command.args(args);
        #[cfg(target_os = "linux")]
        set_parent_death_signal(&mut command);
        let mut stderr = StderrRelay {
            log,
            inject,
            line: Vec::new(),
            status: Vec::new(),
        };
        let result = tauri::async_runtime::block_on(run_process_streaming(
            command,
            Duration::from_secs(1800),
            pending(),
            |chunk| stderr.receive(chunk),
        ));
        stderr.finish();
        match result {
            Ok(_) => Ok(0),
            Err(ProcessError::Exit { status, .. }) => Ok(status.code().unwrap_or(1)),
            Err(error) => Err(error.into()),
        }
    })();
    Some(result.unwrap_or_else(|error| {
        eprintln!("{error:#}");
        1
    }))
}

#[cfg(target_os = "linux")]
fn set_parent_death_signal(command: &mut Command) {
    // SAFETY: getpid, getppid and prctl are called without allocations in
    // the post-fork hook. Recheck the parent to cover death before prctl.
    unsafe {
        let parent = libc::getpid();
        command.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                Err(io::Error::last_os_error())
            } else if libc::getppid() != parent {
                Err(io::Error::from_raw_os_error(libc::ESRCH))
            } else {
                Ok(())
            }
        });
    }
}

struct StderrRelay {
    log: JobLog,
    inject: bool,
    line: Vec<u8>,
    status: Vec<String>,
}

impl StderrRelay {
    fn receive(&mut self, chunk: &[u8]) {
        for &byte in chunk {
            self.line.push(byte);
            if matches!(byte, b'\n' | b'\r') || self.line.len() == 16 * 1024 {
                self.finish();
            }
        }
    }

    fn finish(&mut self) {
        if self.line.is_empty() {
            return;
        }
        let utf8 = String::from_utf8_lossy(&self.line);
        let text = utf8.trim_end_matches(['\r', '\n']);
        let progress = text.split_once('=').is_some_and(|(key, _)| {
            matches!(
                key,
                "frame"
                    | "fps"
                    | "bitrate"
                    | "total_size"
                    | "out_time_us"
                    | "out_time_ms"
                    | "out_time"
                    | "dup_frames"
                    | "drop_frames"
                    | "speed"
                    | "progress"
            ) || (key.starts_with("stream_") && key.ends_with("_q"))
        });
        if progress {
            if self.status.len() < 24 {
                self.status.push(text.to_owned());
            }
            if text.starts_with("progress=") {
                self.log
                    .write(LogLevel::Info, LogSource::Ffmpeg, &self.status.join(" "));
                self.status.clear();
            }
        } else if !text.is_empty() && !text.contains("Parsed_showinfo_") {
            let lower = text.to_ascii_lowercase();
            let level = if lower.contains("error") || lower.contains("failed") {
                LogLevel::Error
            } else if lower.contains("warning") {
                LogLevel::Warn
            } else {
                LogLevel::Info
            };
            self.log.write(level, LogSource::Ffmpeg, text);
        }
        if !self.inject || !progress {
            let _ = io::stderr().write_all(&self.line);
        }
        self.line.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_ffmpeg_progress_even_when_split_across_reads() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut relay = StderrRelay {
            log: JobLog {
                dir: dir.path().to_owned(),
                stage: Stage::BuildAudio,
            },
            inject: true,
            line: Vec::new(),
            status: Vec::new(),
        };
        relay.receive(b"frame=20\nout_time=00:00");
        assert!(!dir.path().join("debug.log").exists());
        relay.receive(b":03\nspeed=1.2x\nprogress=continue\n");
        let lines = fs::read_to_string(dir.path().join("debug.log"))?;
        let line: serde_json::Value = serde_json::from_str(lines.trim())?;
        assert_eq!(line["stage"], "build-audio");
        assert_eq!(line["source"], "ffmpeg");
        assert_eq!(
            line["message"],
            "frame=20 out_time=00:00:03 speed=1.2x progress=continue"
        );
        Ok(())
    }
}
