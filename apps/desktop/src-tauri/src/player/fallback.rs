use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use tokio::process::Command;

use super::{AudioMode, Chapter, MediaKind, language_is};

#[derive(Clone, Serialize)]
pub(crate) struct FallbackSubtitle {
    pub id: i64,
    pub label: String,
    pub path: PathBuf,
}

#[derive(Clone, Serialize)]
pub(crate) struct FallbackMedia {
    pub job_id: Option<String>,
    pub media_kind: Option<MediaKind>,
    pub title: String,
    pub video_path: PathBuf,
    pub is_audio_only: bool,
    pub duration: f64,
    pub initial_seek: Option<f64>,
    pub audio_mode: Option<AudioMode>,
    pub russian_available: bool,
    pub japanese_available: bool,
    pub stereo_ab_available: bool,
    pub subtitles: Vec<FallbackSubtitle>,
    pub chapters: Vec<Chapter>,
}

#[derive(Deserialize)]
struct ProbeOutput {
    format: Option<ProbeFormat>,
    #[serde(default)]
    streams: Vec<ProbeStream>,
    #[serde(default)]
    chapters: Vec<ProbeChapter>,
}

#[derive(Deserialize)]
struct ProbeFormat {
    duration: Option<String>,
}

#[derive(Deserialize)]
struct ProbeStream {
    index: i64,
    codec_type: String,
    codec_name: Option<String>,
    #[serde(default)]
    disposition: ProbeDisposition,
    #[serde(default)]
    tags: BTreeMap<String, String>,
}

#[derive(Default, Deserialize)]
struct ProbeDisposition {
    #[serde(default)]
    default: u8,
    #[serde(default)]
    attached_pic: u8,
}

#[derive(Deserialize)]
struct ProbeChapter {
    start_time: Option<String>,
    #[serde(default)]
    tags: BTreeMap<String, String>,
}

pub(super) async fn prepare(
    source_path: &Path,
    title: &str,
    job_id: Option<String>,
    media_kind: Option<MediaKind>,
    cache_root: &Path,
    requested_audio: Option<AudioMode>,
    initial_seek: Option<f64>,
) -> Result<FallbackMedia> {
    let meta = fs::metadata(source_path)
        .with_context(|| format!("Could not read media file {}", source_path.display()))?;
    let probe = probe_media(source_path).await?;
    let duration = probe
        .format
        .as_ref()
        .and_then(|fmt| fmt.duration.as_deref())
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(0.0);

    let has_video = probe
        .streams
        .iter()
        .any(|stream| stream.codec_type == "video" && stream.disposition.attached_pic == 0);
    if !has_video {
        return Ok(FallbackMedia {
            job_id,
            media_kind,
            title: title.to_owned(),
            video_path: source_path.to_owned(),
            is_audio_only: true,
            duration,
            initial_seek,
            audio_mode: Some(AudioMode::Russian),
            russian_available: true,
            japanese_available: false,
            stereo_ab_available: false,
            subtitles: Vec::new(),
            chapters: Vec::new(),
        });
    }

    let mut audio_streams = Vec::new();
    let mut sub_streams = Vec::new();
    for stream in &probe.streams {
        let lang = tag_ci(&stream.tags, "language").unwrap_or_default();
        let stream_title = tag_ci(&stream.tags, "title").unwrap_or_default();
        match stream.codec_type.as_str() {
            "audio" => audio_streams.push((
                stream.index,
                lang,
                stream_title,
                stream.disposition.default != 0,
            )),
            "subtitle"
                if matches!(
                    stream.codec_name.as_deref(),
                    Some("ass" | "ssa" | "subrip" | "webvtt")
                ) =>
            {
                let label = match (stream_title.is_empty(), lang.is_empty()) {
                    (false, false) => format!("{stream_title} · {lang}"),
                    (false, true) => stream_title,
                    (true, false) => lang,
                    _ => format!("Subtitle {}", stream.index),
                };
                sub_streams.push((stream.index, label));
            }
            _ => {}
        }
    }

    let russian = audio_streams
        .iter()
        .filter(|(_, lang, stream_title, _)| {
            language_is(lang, &["ru", "rus"]) || stream_title.eq_ignore_ascii_case("Russian dub")
        })
        .max_by_key(|track| track.3)
        .map(|track| track.0)
        .or_else(|| {
            (audio_streams.len() == 1).then(|| audio_streams[0].0)
        });
    let mut japanese = audio_streams
        .iter()
        .filter(|(_, lang, _, _)| language_is(lang, &["ja", "jpn"]))
        .max_by_key(|track| track.3)
        .map(|track| track.0);
    if japanese.is_none() && audio_streams.len() == 2 && russian.is_some() {
        japanese = audio_streams
            .iter()
            .find(|(id, lang, _, _)| {
                Some(*id) != russian && matches!(lang.as_str(), "" | "und" | "unk")
            })
            .map(|track| track.0);
    }

    let mode = match requested_audio {
        Some(AudioMode::Japanese) if japanese.is_some() => AudioMode::Japanese,
        Some(AudioMode::StereoAb) if japanese.is_some() && russian.is_some() => AudioMode::StereoAb,
        Some(AudioMode::Russian) if russian.is_some() => AudioMode::Russian,
        _ if russian.is_some() => AudioMode::Russian,
        _ if japanese.is_some() => AudioMode::Japanese,
        _ => bail!("No playable audio track found in {}", source_path.display()),
    };

    let preview_key = job_id
        .as_deref()
        .unwrap_or("media")
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' { ch } else { '_' })
        .collect::<String>();
    let preview_dir = cache_root.join("preview").join(preview_key);
    tokio::fs::create_dir_all(&preview_dir).await?;

    let modified_ns = meta
        .modified()
        .ok()
        .and_then(|ts| ts.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let stamp = format!("{}:{}:{}", source_path.display(), meta.len(), modified_ns);
    let stamp_path = preview_dir.join(".stamp");
    let existing_stamp = tokio::fs::read_to_string(&stamp_path).await.ok();
    if existing_stamp.as_deref() != Some(stamp.as_str()) {
        if let Ok(mut entries) = tokio::fs::read_dir(&preview_dir).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                let _ = tokio::fs::remove_file(entry.path()).await;
            }
        }
        tokio::fs::write(&stamp_path, stamp.as_bytes()).await?;
    }

    let out_name = match mode {
        AudioMode::Russian => "ru.mp4",
        AudioMode::Japanese => "jp.mp4",
        AudioMode::StereoAb => "ab.mp4",
    };
    let out_path = preview_dir.join(out_name);
    if !is_nonempty_file(&out_path).await {
        let part_path = preview_dir.join(format!(".{out_name}.part"));
        let mut cmd = ffmpeg_command();
        cmd.arg("-i").arg(source_path);
        match mode {
            AudioMode::Russian => {
                let idx = russian.context("Russian dub is unavailable")?;
                cmd.args(["-map", "0:V:0", "-map", &format!("0:{idx}"), "-c", "copy"]);
            }
            AudioMode::Japanese => {
                let idx = japanese.context("Original Japanese is unavailable")?;
                cmd.args(["-map", "0:V:0", "-map", &format!("0:{idx}"), "-c", "copy"]);
            }
            AudioMode::StereoAb => {
                let jp = japanese.context("Stereo A/B requires original Japanese")?;
                let ru = russian.context("Stereo A/B requires a Russian dub")?;
                let filter = format!(
                    "[0:{jp}]aformat=channel_layouts=mono[jp];[0:{ru}]aformat=channel_layouts=mono[ru];[jp][ru]join=inputs=2:channel_layout=stereo:map=0.0-FL|1.0-FR[a]"
                );
                cmd.args([
                    "-map",
                    "0:V:0",
                    "-filter_complex",
                    &filter,
                    "-map",
                    "[a]",
                    "-c:v",
                    "copy",
                    "-c:a",
                    "aac",
                    "-b:a",
                    "192k",
                ]);
            }
        }
        cmd.args(["-movflags", "+faststart", "-f", "mp4"])
            .arg(&part_path);
        run_checked(cmd, "ffmpeg").await?;
        tokio::fs::rename(&part_path, &out_path).await?;
    }

    let mut subtitles = Vec::new();
    for (id, label) in sub_streams {
        let vtt_path = preview_dir.join(format!("sub-{id}.vtt"));
        if !is_nonempty_file(&vtt_path).await {
            let part_path = preview_dir.join(format!(".sub-{id}.vtt.part"));
            let mut cmd = ffmpeg_command();
            cmd.arg("-i")
                .arg(source_path)
                .args(["-map", &format!("0:{id}"), "-f", "webvtt"])
                .arg(&part_path);
            if run_checked(cmd, "ffmpeg").await.is_ok() {
                let _ = tokio::fs::rename(&part_path, &vtt_path).await;
            }
        }
        if is_nonempty_file(&vtt_path).await {
            subtitles.push(FallbackSubtitle {
                id,
                label,
                path: vtt_path,
            });
        }
    }

    let chapters = probe
        .chapters
        .into_iter()
        .enumerate()
        .filter_map(|(index, chapter)| {
            let seconds = chapter
                .start_time
                .as_deref()?
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())?;
            let title = tag_ci(&chapter.tags, "title")
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| format!("Chapter {}", index + 1));
            Some(Chapter {
                index,
                title,
                seconds,
            })
        })
        .collect();

    Ok(FallbackMedia {
        job_id,
        media_kind,
        title: title.to_owned(),
        video_path: out_path,
        is_audio_only: false,
        duration,
        initial_seek,
        audio_mode: Some(mode),
        russian_available: russian.is_some(),
        japanese_available: japanese.is_some(),
        stereo_ab_available: russian.is_some() && japanese.is_some(),
        subtitles,
        chapters,
    })
}

async fn probe_media(path: &Path) -> Result<ProbeOutput> {
    let mut cmd = Command::new(crate::settings::resolve_tool_executable("ffprobe"));
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    cmd.args([
        "-v",
        "error",
        "-protocol_whitelist",
        "file",
        "-show_entries",
        "format=duration:stream=index,codec_type,codec_name:stream_tags=language,title:stream_disposition=default,attached_pic:chapter=start_time:chapter_tags=title",
        "-of",
        "json",
        "-i",
    ])
    .arg(path);
    let output = run_checked(cmd, "ffprobe").await?;
    Ok(serde_json::from_slice(&output.stdout)?)
}

fn ffmpeg_command() -> Command {
    let mut cmd = Command::new(crate::settings::resolve_tool_executable("ffmpeg"));
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    cmd.args(["-v", "error", "-nostdin", "-y", "-protocol_whitelist", "file"]);
    cmd
}

async fn run_checked(mut cmd: Command, name: &str) -> Result<std::process::Output> {
    cmd.kill_on_drop(true);
    let output = cmd
        .output()
        .await
        .with_context(|| format!("Failed to launch {name}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("{name} failed ({}): {}", output.status, stderr.trim());
    }
    Ok(output)
}

async fn is_nonempty_file(path: &Path) -> bool {
    tokio::fs::metadata(path)
        .await
        .is_ok_and(|meta| meta.is_file() && meta.len() > 0)
}

fn tag_ci(tags: &BTreeMap<String, String>, key: &str) -> Option<String> {
    tags.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn prepare_remuxes_multi_audio_mkv_and_extracts_vtt() {
        let dir = tempfile::tempdir().unwrap();
        let srt = dir.path().join("sub.srt");
        fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,500\nHello Nakama\n").unwrap();
        let mkv = dir.path().join("sample.mkv");
        let cache = dir.path().join("cache");

        let mut cmd = ffmpeg_command();
        cmd.args([
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=320x180:d=2",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=660:duration=2",
            "-i",
        ])
        .arg(&srt)
        .args([
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-map",
            "2:a",
            "-map",
            "3:s",
            "-c:v",
            "libx264",
            "-c:a",
            "aac",
            "-c:s",
            "srt",
            "-metadata:s:a:0",
            "language=rus",
            "-metadata:s:a:1",
            "language=jpn",
            "-metadata:s:s:0",
            "language=rus",
            "-disposition:a:0",
            "default",
        ])
        .arg(&mkv);
        run_checked(cmd, "ffmpeg fixture").await.unwrap();

        let ru = prepare(
            &mkv,
            "Sample EP",
            Some("job-test".into()),
            Some(MediaKind::FinalMkv),
            &cache,
            None,
            Some(0.5),
        )
        .await
        .unwrap();
        assert!(!ru.is_audio_only);
        assert_eq!(ru.audio_mode, Some(AudioMode::Russian));
        assert!(ru.russian_available);
        assert!(ru.japanese_available);
        assert!(ru.stereo_ab_available);
        assert_eq!(ru.initial_seek, Some(0.5));
        assert!(ru.video_path.is_file());
        assert_eq!(ru.subtitles.len(), 1);
        assert!(ru.subtitles[0].path.is_file());

        let jp = prepare(
            &mkv,
            "Sample EP",
            Some("job-test".into()),
            Some(MediaKind::FinalMkv),
            &cache,
            Some(AudioMode::Japanese),
            None,
        )
        .await
        .unwrap();
        assert_eq!(jp.audio_mode, Some(AudioMode::Japanese));
        assert!(jp.video_path.is_file());
        assert_ne!(jp.video_path, ru.video_path);

        let ab = prepare(
            &mkv,
            "Sample EP",
            Some("job-test".into()),
            Some(MediaKind::FinalMkv),
            &cache,
            Some(AudioMode::StereoAb),
            None,
        )
        .await
        .unwrap();
        assert_eq!(ab.audio_mode, Some(AudioMode::StereoAb));
        assert!(ab.video_path.is_file());
    }
}
