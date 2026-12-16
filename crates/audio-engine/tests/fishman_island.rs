use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{Instant, SystemTime},
};

use audio_engine::{assembly::render_edl_preview_slice, transcription::transcribe_edl_range};
use core_types::{Edl, EdlSegmentKind};

#[tokio::test]
#[ignore = "requires the Fishman Island EP 09 media, FFmpeg and first-use model downloads"]
async fn transcribe_and_preview_fishman_island_ep09() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    std::env::set_current_dir(&root).unwrap();
    let job = root.join("jobs/fa8d41a6-df71-4094-9964-9ad71a7ff065");
    let models = root.join("models");
    let whisper = models.join("ggml-base-q5_1.bin");
    let small = models.join("ggml-small-q5_1.bin");
    let kim = models.join("Kim_Vocal_2.weights-fp16-v1.onnx");
    let first_whisper = !whisper.exists() && !small.exists();
    let first_kim = !kim.exists();
    let mut edl: Edl =
        serde_json::from_slice(&fs::read(job.join("edl_safe_cut.json")).unwrap()).unwrap();
    let center = 1_009_120;
    let window_ms = 8_000;
    let captioned =
        transcribe_edl_range(&job, &edl, center - 5_000, center + 5_000, &models, |_| {})
            .await
            .unwrap();
    let captions: Vec<_> = captioned
        .segments
        .iter()
        .filter_map(|segment| segment.text.as_deref())
        .collect();
    assert!(
        captions
            .iter()
            .any(|text| text.contains(|c: char| ('\u{0400}'..='\u{04ff}').contains(&c)))
    );
    assert!(whisper.is_file() || small.is_file());
    println!("Whisper first use: {first_whisper}. Russian captions: {captions:?}");

    let clip = edl
        .segments
        .iter_mut()
        .find(|segment| {
            segment.dst_start_ms >= center && matches!(segment.kind, EdlSegmentKind::Match { .. })
        })
        .unwrap();
    clip.tempo_factor = 1.12;
    clip.isolate_vocals = false; // EP 09 has one audio track, so this exercises automatic isolation.
    let cache = job.join("vocal-stems");
    let started = Instant::now();
    let preview = render_edl_preview_slice(&job, center, window_ms, Some(edl.segments.clone()))
        .await
        .unwrap();
    let first_render = started.elapsed();
    assert!(kim.is_file());
    let stems = stem_times(&cache);
    assert!(!stems.is_empty(), "the preview fell back to donor audio");
    let ducked = decode(&preview);

    let mut audition = edl.segments.clone();
    let clip_index = audition
        .iter()
        .position(|segment| segment.tempo_factor == 1.12)
        .unwrap();
    audition[clip_index].ducking_db = 0.0;
    let level_check = render_edl_preview_slice(&job, center, window_ms, Some(audition.clone()))
        .await
        .unwrap();
    assert!(
        decode(&level_check) != ducked,
        "changing only ducking must affect the preview"
    );
    audition[clip_index].tempo_factor = 1.10;
    audition[clip_index].ducking_db = -18.0;
    let started = Instant::now();
    let alternate = render_edl_preview_slice(&job, center, window_ms, Some(audition))
        .await
        .unwrap();
    let cached_render = started.elapsed();
    assert_eq!(
        stem_times(&cache),
        stems,
        "tempo and ducking edits should reuse the separated stem"
    );
    decode(&alternate);
    let preview = render_edl_preview_slice(&job, center, window_ms, Some(edl.segments))
        .await
        .unwrap();
    decode(&preview);
    println!(
        "ONNX first use: {first_kim}. Preview at 1.12x: {first_render:?}. Cached edit: {cached_render:?}."
    );
    println!("Decoded {}", preview.display());
}

fn decode(path: &Path) -> Vec<u8> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-xerror", "-i"])
        .arg(path)
        .args(["-f", "s16le", "-"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!output.stdout.is_empty());
    output.stdout
}

fn stem_times(root: &Path) -> BTreeMap<PathBuf, SystemTime> {
    let Ok(entries) = root.read_dir() else {
        return BTreeMap::new();
    };
    let mut stems = BTreeMap::new();
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            stems.extend(stem_times(&path));
        } else if path.file_name().is_some_and(|name| name == "ru_vocals.wav") {
            stems.insert(path.clone(), path.metadata().unwrap().modified().unwrap());
        }
    }
    stems
}
