use std::{io, path::Path};

use tokio::{fs, process::Command};

use super::{AssemblyOptions, ffmpeg};
use crate::{CalibrationError, CalibrationOptions, media};

pub(super) async fn archival(
    reference: &Path,
    source: &media::Media,
    pcm: &Path,
    output: &Path,
    options: &CalibrationOptions,
) -> Result<(), CalibrationError> {
    let mut command = ffmpeg(options);
    command
        .args(["-copyts", "-i"])
        .arg(reference)
        .arg("-itsoffset")
        .arg(format!("{:.6}", source.origin_ms / 1000.0))
        .args(["-f", "f32le", "-ar", "48000", "-ch_layout", "stereo", "-i"])
        .arg(pcm)
        .args([
            "-map",
            "0",
            "-map",
            "1:a:0",
            "-map_metadata",
            "0",
            "-map_chapters",
            "0",
            "-c",
            "copy",
        ]);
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
        .arg("title=Russian dub")
        .args(["-f", "matroska"])
        .arg(output);
    media::run(command, options).await?;
    Ok(())
}

pub(super) async fn telegram(
    input: &Path,
    output: &Path,
    source: &media::Media,
    duration_ms: u64,
    options: &AssemblyOptions,
) -> Result<bool, CalibrationError> {
    let limit = options.telegram_limit_bytes;
    let ru = source.audio_count();
    if source.mobile_video {
        let mut command = mobile_input(input, &options.media);
        command.args(["-map", &format!("0:a:{ru}"), "-c", "copy"]);
        mobile_output(&mut command, output);
        media::run(command, &options.media).await?;
        if fs::metadata(output).await?.len() <= limit {
            return Ok(false);
        }
    }

    // Leave room for container overhead and AAC bitrate variation. Verify the
    // actual file size and reduce the video target if the first estimate misses.
    let available_bps = limit as f64 * 8_000.0 / duration_ms as f64;
    let audio_bps = if available_bps >= 300_000.0 {
        96_000
    } else {
        48_000
    };
    let mut video_bps = (available_bps * 0.94) as u64;
    video_bps = video_bps.saturating_sub(audio_bps);
    let passlog = output.with_file_name("telegram-pass");
    for _ in 0..3 {
        if video_bps < 32_000 {
            break;
        }
        let (width, height) = if video_bps < 150_000 {
            (426, 240)
        } else if video_bps < 450_000 {
            (854, 480)
        } else {
            (1280, 720)
        };
        let filter = format!(
            "scale=w='min({width},iw)':h='min({height},ih)':force_original_aspect_ratio=decrease:force_divisible_by=2"
        );
        let encoder = |pass: &str| {
            let mut command = mobile_input(input, &options.media);
            command
                .args([
                    "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p", "-vf",
                ])
                .arg(&filter)
                .arg("-b:v")
                .arg(video_bps.to_string())
                .args(["-pass", pass, "-passlogfile"])
                .arg(&passlog);
            command
        };
        let mut first = encoder("1");
        first.args(["-an", "-f", "null", "-"]);
        media::run(first, &options.media).await?;
        let mut second = encoder("2");
        second
            .args(["-map", &format!("0:a:{ru}"), "-c:a", "aac", "-b:a"])
            .arg(audio_bps.to_string());
        mobile_output(&mut second, output);
        media::run(second, &options.media).await?;
        let bytes = fs::metadata(output).await?.len();
        if bytes <= limit {
            return Ok(true);
        }
        video_bps = (video_bps as f64 * (limit as f64 / bytes as f64).min(0.85) * 0.9) as u64;
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidData,
        format!("could not fit Telegram MP4 within {limit} bytes"),
    )
    .into())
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
