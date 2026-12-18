use std::path::Path;

use tokio::process::Command;

use super::{AssemblyOptions, ffmpeg};
use crate::{CalibrationError, CalibrationOptions, media};

pub(super) async fn archival(
    reference: &Path,
    source: &media::Media,
    pcm: &Path,
    output: &Path,
    existing_video: Option<&Path>,
    options: &CalibrationOptions,
) -> Result<(), CalibrationError> {
    let attachment_dir = (!source.attachments.is_empty())
        .then(|| {
            output
                .parent()
                .map_or_else(tempfile::tempdir, tempfile::tempdir_in)
        })
        .transpose()?;
    let dumped_attachments = match &attachment_dir {
        Some(dir) => dump_attachments(reference, &source.attachments, dir.path(), options).await?,
        None => Vec::new(),
    };

    let repair_video = existing_video.is_none() && video_needs_timestamp_repair(reference, options).await;

    let mut command = ffmpeg(options);
    command
        .args(["-copyts", "-i"])
        .arg(reference)
        .arg("-itsoffset")
        .arg(format!("{:.6}", source.origin_ms / 1000.0))
        .args(["-f", "f32le", "-ar", "48000", "-ch_layout", "stereo", "-i"])
        .arg(pcm);
    if let Some(video) = existing_video {
        let started = std::time::Instant::now();
        let shift = media::copied_audio_shift_seconds(reference, video, options).await?;
        tracing::debug!(elapsed_ms = started.elapsed().as_millis() as u64, "ffprobe: смещение временных меток для копирования видео");
        command.arg("-itsoffset").arg(format!("{shift:.6}")).arg("-i").arg(video);
    }
    if existing_video.is_some() {
        command.args(["-map", "2:v", "-map", "0", "-map", "-0:v"]);
    } else {
        command.args(["-map", "0"]);
    }
    command
        .args([
            // FFmpeg 9+ fails when copying attachment streams directly into Matroska;
            // re-attach them via `-attach` instead.
            "-map",
            "-0:t",
            "-map",
            "1:a:0",
            "-map_metadata",
            "0",
            "-map_chapters",
            "0",
            "-c",
            "copy",
        ]);
    if repair_video {
        command.args([
            "-c:v:0",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "17",
            "-pix_fmt",
            "yuv420p",
        ]);
    }
    let ru = source.audio_count();
    command
        .arg(format!("-c:a:{ru}"))
        .arg("aac")
        .arg(format!("-b:a:{ru}"))
        .arg("192k")
        .args(["-disposition:a", "-default"])
        .arg(format!("-disposition:a:{ru}"))
        .arg("default")
        .arg(format!("-metadata:s:a:{ru}"))
        .arg("language=rus")
        .arg(format!("-metadata:s:a:{ru}"))
        .arg("title=Russian dub");
    for (index, (path, attachment)) in dumped_attachments.iter().enumerate() {
        command.arg("-attach").arg(path);
        if let Some(filename) = &attachment.filename {
            command
                .arg(format!("-metadata:s:t:{index}"))
                .arg(format!("filename={filename}"));
        }
        if let Some(mimetype) = &attachment.mimetype {
            command
                .arg(format!("-metadata:s:t:{index}"))
                .arg(format!("mimetype={mimetype}"));
        }
    }
    command.args(["-f", "matroska"]).arg(output);
    media::run(command, options).await?;
    Ok(())
}

/// Probes the opening seconds with strict FFmpeg `-xerror -err_detect explode` decoding
/// so containers with swapped B/P display-order timestamps (which break `qa-auditor` under `-c copy`)
/// are normalized to clean monotonic H.264 on demand while clean inputs remain zero-loss stream copies.
async fn video_needs_timestamp_repair(reference: &Path, options: &CalibrationOptions) -> bool {
    let mut probe = ffmpeg(options);
    probe
        .args([
            "-v",
            "error",
            "-xerror",
            "-err_detect",
            "explode",
            "-t",
            "5",
            "-i",
        ])
        .arg(reference)
        .args(["-map", "0:V", "-fps_mode", "passthrough", "-f", "null", "-"]);
    media::run(probe, options).await.is_err()
}

async fn dump_attachments<'a>(
    reference: &Path,
    attachments: &'a [media::Attachment],
    dir: &Path,
    options: &CalibrationOptions,
) -> Result<Vec<(std::path::PathBuf, &'a media::Attachment)>, CalibrationError> {
    let mut command = ffmpeg(options);
    command.arg("-y");
    let mut paths = Vec::with_capacity(attachments.len());
    for (index, attachment) in attachments.iter().enumerate() {
        let path = dir.join(format!("attachment-{index}.bin"));
        command
            .arg(format!("-dump_attachment:t:{index}"))
            .arg(&path);
        paths.push((path, attachment));
    }
    command
        .arg("-i")
        .arg(reference)
        .args(["-t", "0.001", "-c", "copy", "-f", "null", "-"]);
    media::run(command, options).await?;
    Ok(paths
        .into_iter()
        .filter(|(path, _)| path.is_file())
        .collect())
}

pub(super) async fn telegram(
    input: &Path,
    output: &Path,
    source: &media::Media,
    _duration_ms: u64,
    options: &AssemblyOptions,
) -> Result<bool, CalibrationError> {
    let ru = source.audio_count();
    let mut command = mobile_input(input, &options.media);
    command.args([
        "-map",
        &format!("0:a:{ru}"),
        "-c:v",
        "copy",
        "-c:a",
        "aac",
        "-b:a",
        "192k",
    ]);
    mobile_output(&mut command, output);
    media::run(command, &options.media).await?;
    Ok(false)
}

fn mobile_input(input: &Path, options: &CalibrationOptions) -> Command {
    let mut command = ffmpeg(options);
    command.arg("-i").arg(input).args([
        "-map",
        "0:V:0",
        "-map_metadata",
        "-1",
        "-map_chapters",
        "-1",
    ]);
    command
}

fn mobile_output(command: &mut Command, output: &Path) {
    command
        .args(["-movflags", "+faststart", "-f", "mp4"])
        .arg(output);
}
