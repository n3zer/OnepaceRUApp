use std::{
    fmt::Write,
    future::pending,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use audio_engine::assembly::FINAL_MKV_FILE;
use pipeline::run_process_with_watchdog;
use qa_auditor::audit::AuditReport;
use tokio::{fs, process::Command};

pub(super) const FILE: &str = "qa_reel.mp4";

pub(super) async fn generate(dir: &Path, report: &AuditReport) -> Result<Option<PathBuf>> {
    let output = dir.join(FILE);
    if report.reel_timestamps_ms.is_empty() {
        match fs::remove_file(&output).await {
            Ok(()) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        return Ok(None);
    }

    let tools = super::log_tools::active_tools();
    let source = dir.join(FINAL_MKV_FILE);
    let video_end = report
        .qa
        .stage_reports
        .iter()
        .find_map(|stage| {
            stage
                .metrics
                .get("video_duration_ms")
                .filter(|ms| ms.is_finite() && **ms > 0.0)
        })
        .map_or(u64::MAX, |ms| ms.ceil() as u64);
    let work = tempfile::tempdir_in(dir)?;
    let mut playlist = String::from("ffconcat version 1.0\n");
    let mut clip_count = 0;
    for (index, timestamp) in report.reel_timestamps_ms.iter().enumerate() {
        let start = timestamp.saturating_sub(2_000);
        let end = timestamp.saturating_add(2_000).min(video_end);
        if end <= start {
            continue;
        }
        let filename = format!("clip-{index}.mp4");
        let mut ffmpeg = command(tools.as_ref());
        ffmpeg
            .args(["-ss", &seconds(start), "-i"])
            .arg(&source)
            .args([
                "-t",
                &seconds(end - start),
                "-map",
                "0:V:0",
                "-map",
                "0:a:disp:default:0",
                "-map_chapters",
                "-1",
                "-vf",
                "scale=w='trunc(min(960,iw)/2)*2':h=-2,fps=24",
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-ac",
                "2",
                "-ar",
                "48000",
            ])
            .arg(work.path().join(&filename));
        run_process_with_watchdog(ffmpeg, Duration::from_secs(90), pending())
            .await
            .with_context(|| format!("Could not encode QA clip at {timestamp} ms"))?;
        writeln!(playlist, "file '{filename}'")?;
        clip_count += 1;
    }

    ensure!(clip_count > 0, "The QA markers fall outside the video");
    fs::write(work.path().join("clips.ffconcat"), playlist).await?;
    let part = "qa_reel.mp4.part";
    let mut ffmpeg = command(tools.as_ref());
    ffmpeg
        .current_dir(work.path())
        .args(["-f", "concat", "-safe", "1", "-i", "clips.ffconcat"])
        .args(["-c", "copy", "-movflags", "+faststart", "-f", "mp4"])
        .arg(part);
    run_process_with_watchdog(ffmpeg, Duration::from_secs(90), pending())
        .await
        .context("Could not join the QA reel")?;
    fs::OpenOptions::new()
        .write(true)
        .open(work.path().join(part))
        .await?
        .sync_all()
        .await?;
    fs::rename(work.path().join(part), &output).await?;
    Ok(Some(output))
}

fn command(tools: Option<&super::log_tools::MediaTools>) -> Command {
    let path = tools.map_or_else(
        || crate::settings::resolve_tool_executable("ffmpeg"),
        |tools| tools.path("ffmpeg"),
    );
    let mut command = Command::new(path);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    command.args([
        "-nostdin",
        "-v",
        "error",
        "-y",
        "-protocol_whitelist",
        "file",
    ]);
    command
}

fn seconds(ms: u64) -> String {
    format!("{}.{:03}", ms / 1_000, ms % 1_000)
}
