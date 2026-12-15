//! Refine internal EDL cuts against Russian audio and embedded subtitle cues.

use std::{collections::BTreeMap, io, path::Path};

use core_types::{Edl, EdlSegment, EdlSegmentKind};
use serde::{Deserialize, Serialize};
use tokio::{fs, process::Command};

use crate::{CalibrationError, CalibrationOptions, media, signal::SAMPLE_RATE};

pub const SAFE_CUT_EDL_FILE: &str = "edl_safe_cut.json";
pub const SAFE_CUT_QA_FILE: &str = "safe_cut_qa.json";
const SEARCH_MS: i64 = 400;
const HOP_MS: i64 = 10;
const SHOULDER_MS: i64 = 50;
const SILENCE_RMS: f64 = 0.025;

#[derive(Debug, Serialize, Deserialize)]
pub struct CutAssessment {
    pub original_ms: u64,
    pub refined_ms: u64,
    /// Linear full-scale RMS on the outgoing and incoming sides, respectively.
    /// A gap contributes silence. Missing donor samples produce `None`.
    pub pre_rms_50ms: Option<f64>,
    pub post_rms_50ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<CutIssue>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CutIssue {
    pub code: CutIssueCode,
    pub reason: RiskReason,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CutIssueCode {
    RiskyCut,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RiskReason {
    SpeechEnergyAtCut,
    SubtitleCollision,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SafeCutReport {
    pub risky_cuts: usize,
    pub cuts: Vec<CutAssessment>,
}

/// Read an EDL and publish its refined copy and QA report in `output_dir`.
pub async fn refine_edl_file(
    edl_path: &Path,
    one_pace: &Path,
    output_dir: &Path,
    options: &CalibrationOptions,
) -> Result<SafeCutReport, CalibrationError> {
    let edl = serde_json::from_slice(&fs::read(edl_path).await?)?;
    let (refined, report) = refine_cuts(&edl, one_pace, options).await?;
    let edl_json = serde_json::to_vec_pretty(&refined)?;
    let report_json = serde_json::to_vec_pretty(&report)?;
    fs::create_dir_all(output_dir).await?;
    media::publish(&output_dir.join(SAFE_CUT_EDL_FILE), &edl_json)?;
    media::publish(&output_dir.join(SAFE_CUT_QA_FILE), &report_json)?;
    Ok(report)
}

/// Check each shared segment boundary adjacent to a matched span. Both sides
/// move together, and signed manual offsets remain on the refined EDL so a
/// downstream audio reader uses the same effective donor timestamps.
pub async fn refine_cuts(
    edl: &Edl,
    one_pace: &Path,
    options: &CalibrationOptions,
) -> Result<(Edl, SafeCutReport), CalibrationError> {
    validate(edl)?;
    let mut refined = edl.clone();
    let mut cuts = Vec::new();
    let mut donors = BTreeMap::new();
    let mut cues = None;

    for (index, pair) in edl.segments.windows(2).enumerate() {
        let cut = pair[0].dst_end_ms;
        if cut != pair[1].dst_start_ms {
            continue;
        }
        let outgoing = DonorEdge::new(&pair[0], cut);
        let incoming = DonorEdge::new(&pair[1], cut);
        if outgoing.is_none() && incoming.is_none() {
            continue;
        }
        if cues.is_none() {
            cues = Some(subtitle_cues(one_pace, options).await?);
        }

        let before = load_side(outgoing, &mut donors, options).await?;
        let after = load_side(incoming, &mut donors, options).await?;
        let (left, right) = refined.segments.split_at_mut(index + 1);
        let assessment = refine_boundary(
            &mut left[index],
            &mut right[0],
            &before,
            &after,
            cues.as_deref().unwrap_or_default(),
        );
        cuts.push(assessment);
    }

    let risky_cuts = cuts.iter().filter(|cut| cut.issue.is_some()).count();
    Ok((refined, SafeCutReport { risky_cuts, cuts }))
}

pub(super) fn validate(edl: &Edl) -> Result<(), CalibrationError> {
    let mut previous_end = 0;
    for segment in &edl.segments {
        if segment.dst_start_ms < previous_end || segment.dst_start_ms >= segment.dst_end_ms {
            return Err(CalibrationError::InvalidEdl);
        }
        if let EdlSegmentKind::Match {
            src_start_ms,
            src_end_ms,
            ..
        } = &segment.kind
        {
            if src_start_ms >= src_end_ms {
                return Err(CalibrationError::InvalidEdl);
            }
        }
        previous_end = segment.dst_end_ms;
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct DonorEdge<'a> {
    path: &'a Path,
    nominal_ms: u64,
    manual_ms: i64,
    pace: f64,
}

impl<'a> DonorEdge<'a> {
    fn new(segment: &'a EdlSegment, cut: u64) -> Option<Self> {
        let EdlSegmentKind::Match {
            donor_file,
            src_start_ms,
            src_end_ms,
            manual_offset_ms,
            ..
        } = &segment.kind
        else {
            return None;
        };
        Some(Self {
            path: donor_file,
            nominal_ms: if cut == segment.dst_start_ms {
                *src_start_ms
            } else {
                *src_end_ms
            },
            manual_ms: manual_offset_ms.unwrap_or_default(),
            pace: (src_end_ms - src_start_ms) as f64
                / (segment.dst_end_ms - segment.dst_start_ms) as f64,
        })
    }

    fn nominal_at(self, delta_ms: i64) -> Option<u64> {
        self.nominal_ms
            .checked_add_signed((delta_ms as f64 * self.pace).round() as i64)
    }

    fn effective_at(self, delta_ms: i64) -> Option<u64> {
        self.nominal_at(delta_ms)?
            .checked_add_signed(self.manual_ms)
    }
}

struct AudioWindow {
    start_ms: u64,
    samples: Vec<i16>,
}

impl AudioWindow {
    fn rms(&self, start_ms: u64, duration_ms: u64) -> Option<f64> {
        let samples_per_ms = u64::try_from(SAMPLE_RATE).ok()? / 1_000;
        let start = usize::try_from(
            start_ms
                .checked_sub(self.start_ms)?
                .checked_mul(samples_per_ms)?,
        )
        .ok()?;
        let length = usize::try_from(duration_ms * samples_per_ms).ok()?;
        let samples = self.samples.get(start..start.checked_add(length)?)?;
        let power: f64 = samples
            .iter()
            .map(|sample| (f64::from(*sample) / 32768.0).powi(2))
            .sum();
        Some((power / length as f64).sqrt())
    }
}

type AudioSide<'a> = Option<(DonorEdge<'a>, AudioWindow)>;

async fn load_side<'a>(
    edge: Option<DonorEdge<'a>>,
    donors: &mut BTreeMap<&'a Path, (f64, u32)>,
    options: &CalibrationOptions,
) -> Result<AudioSide<'a>, CalibrationError> {
    let Some(edge) = edge else { return Ok(None) };
    let center = i128::from(edge.nominal_ms) + i128::from(edge.manual_ms);
    let radius = (SEARCH_MS as f64 * edge.pace).ceil() as i128 + i128::from(SHOULDER_MS) + 1;
    let start = (center - radius).max(0);
    let end = center + radius;
    let mut window = AudioWindow {
        start_ms: 0,
        samples: Vec::new(),
    };
    if end > start {
        window.start_ms = u64::try_from(start).map_err(|_| CalibrationError::InvalidEdl)?;
        let (origin, stream) = match donors.get(edge.path) {
            Some(track) => *track,
            None => {
                let media = media::probe(edge.path, options).await?;
                let explicit = options
                    .donor_streams
                    .get(edge.path)
                    .copied()
                    .unwrap_or_default();
                let (_, stream) = media.donor(edge.path, explicit)?;
                let track = (media.origin_ms, stream);
                donors.insert(edge.path, track);
                track
            }
        };
        window.samples = media::decode(
            edge.path,
            origin,
            stream,
            start as f64,
            (end - start) as f64,
            options,
        )
        .await?;
    }
    Ok(Some((edge, window)))
}

/// RMS is measured in donor milliseconds at the effective (offset-adjusted) edge.
fn rms(side: &AudioSide<'_>, delta: i64, start: i64, duration: i64) -> Option<f64> {
    let Some((edge, pcm)) = side else {
        return Some(0.0);
    };
    let position = edge.effective_at(delta)?.checked_add_signed(start)?;
    pcm.rms(position, duration as u64)
}

fn quiet(before: &AudioSide<'_>, after: &AudioSide<'_>, delta: i64) -> bool {
    (0..SHOULDER_MS).step_by(HOP_MS as usize).all(|hop| {
        rms(before, delta, -SHOULDER_MS + hop, HOP_MS).is_some_and(|level| level <= SILENCE_RMS)
            && rms(after, delta, hop, HOP_MS).is_some_and(|level| level <= SILENCE_RMS)
    })
}

fn source_edge(side: &AudioSide<'_>, delta: i64) -> Option<u64> {
    side.as_ref()?.0.nominal_at(delta)
}

fn refine_boundary(
    left: &mut EdlSegment,
    right: &mut EdlSegment,
    before: &AudioSide<'_>,
    after: &AudioSide<'_>,
    cues: &[SubtitleCue],
) -> CutAssessment {
    let cut = left.dst_end_ms;
    let mut subtitle_free = false;
    let mut blocked_pause = false;
    let mut chosen = None;
    let shifts = std::iter::once(0)
        .chain((1..=SEARCH_MS / HOP_MS).flat_map(|hop| [-hop * HOP_MS, hop * HOP_MS]));
    for delta in shifts {
        let Some(candidate) = cut.checked_add_signed(delta) else {
            continue;
        };
        if candidate <= left.dst_start_ms || candidate >= right.dst_end_ms {
            continue;
        }
        if let EdlSegmentKind::Match { src_start_ms, .. } = &left.kind {
            if source_edge(before, delta).is_none_or(|edge| edge <= *src_start_ms) {
                continue;
            }
        }
        if let EdlSegmentKind::Match { src_end_ms, .. } = &right.kind {
            if source_edge(after, delta).is_none_or(|edge| edge >= *src_end_ms) {
                continue;
            }
        }
        let collision = cues.iter().any(|cue| cue.splits_at(candidate));
        let pause = quiet(before, after, delta);
        subtitle_free |= !collision;
        blocked_pause |= collision && pause;
        if pause && !collision {
            chosen = Some((candidate, delta));
            break;
        }
    }

    if let Some((candidate, delta)) = chosen {
        left.dst_end_ms = candidate;
        right.dst_start_ms = candidate;
        if let EdlSegmentKind::Match { src_end_ms, .. } = &mut left.kind {
            *src_end_ms = source_edge(before, delta).expect("candidate passed outgoing bounds");
        }
        if let EdlSegmentKind::Match { src_start_ms, .. } = &mut right.kind {
            *src_start_ms = source_edge(after, delta).expect("candidate passed incoming bounds");
        }
    }
    let (refined_ms, delta) = chosen.unwrap_or((cut, 0));
    CutAssessment {
        original_ms: cut,
        refined_ms,
        pre_rms_50ms: rms(before, delta, -SHOULDER_MS, SHOULDER_MS),
        post_rms_50ms: rms(after, delta, 0, SHOULDER_MS),
        issue: chosen.is_none().then_some(CutIssue {
            code: CutIssueCode::RiskyCut,
            reason: if blocked_pause || !subtitle_free {
                RiskReason::SubtitleCollision
            } else {
                RiskReason::SpeechEnergyAtCut
            },
        }),
    }
}

#[derive(Deserialize)]
struct SubtitlePackets {
    #[serde(default)]
    packets: Vec<SubtitlePacket>,
}

#[derive(Deserialize)]
struct SubtitlePacket {
    stream_index: u32,
    pts_time: Option<String>,
    duration_time: Option<String>,
}

struct SubtitleCue {
    start_ms: i64,
    end_ms: i64,
}

impl SubtitleCue {
    fn splits_at(&self, cut: u64) -> bool {
        let cut = i128::from(cut);
        i128::from(self.start_ms) < cut && cut < i128::from(self.end_ms)
    }
}

async fn subtitle_cues(
    path: &Path,
    options: &CalibrationOptions,
) -> Result<Vec<SubtitleCue>, CalibrationError> {
    let media = media::probe(path, options).await?;
    if media.text_subtitles.is_empty() {
        return Ok(Vec::new());
    }
    // In Matroska, ASS/SSA and SubRip store each dialogue cue's start and
    // duration on its packet. Read those timestamps without remuxing or rounding ASS to centiseconds.
    let mut command = Command::new(&options.ffprobe);
    command
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-select_streams",
            "s",
            "-show_packets",
            "-show_entries",
            "packet=stream_index,pts_time,duration_time",
            "-of",
            "json",
            "-i",
        ])
        .arg(path);
    let output = media::run(command, options).await?;
    let packets: SubtitlePackets = serde_json::from_slice(&output.stdout)?;
    packets
        .packets
        .into_iter()
        .filter(|packet| media.text_subtitles.contains(&packet.stream_index))
        .map(|packet| {
            let read_time = |value: Option<String>| {
                value
                    .and_then(|value| value.parse::<f64>().ok())
                    .filter(|value| value.is_finite())
                    .ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::InvalidData,
                            "embedded subtitle cue is missing a timestamp",
                        )
                    })
            };
            let start_ms = read_time(packet.pts_time)? * 1000.0 - media.origin_ms;
            let end_ms = start_ms + read_time(packet.duration_time)? * 1000.0;
            Ok(SubtitleCue {
                start_ms: start_ms.round() as i64,
                end_ms: end_ms.round() as i64,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::ops::Range;

    use super::*;

    fn matched(dst: Range<u64>, source_start: u64, manual: Option<i64>) -> EdlSegment {
        EdlSegment {
            dst_start_ms: dst.start,
            dst_end_ms: dst.end,
            kind: EdlSegmentKind::Match {
                donor_file: "donor.mkv".into(),
                src_start_ms: source_start,
                src_end_ms: source_start + dst.end - dst.start,
                manual_offset_ms: manual,
                confidence: 0.99,
                avg_hamming: 1.0,
            },
        }
    }

    fn audio<'a>(segment: &'a EdlSegment, start_ms: u64, pauses: &[Range<u64>]) -> AudioSide<'a> {
        let samples_per_ms = SAMPLE_RATE as usize / 1000;
        let mut samples = vec![16_384; 1_200 * samples_per_ms];
        for pause in pauses {
            let start = (pause.start - start_ms) as usize * samples_per_ms;
            let end = (pause.end - start_ms) as usize * samples_per_ms;
            samples[start..end].fill(0);
        }
        Some((
            DonorEdge::new(segment, 1_000).unwrap(),
            AudioWindow { start_ms, samples },
        ))
    }

    #[test]
    fn snaps_both_segments_to_the_nearest_pause_outside_active_dialogue() {
        let original_left = matched(0..1_000, 1_000, None);
        let original_right = matched(1_000..2_000, 4_000, None);
        let before = audio(&original_left, 1_500, &[1_950..2_000, 2_100..2_150]);
        let after = audio(&original_right, 3_500, &[4_000..4_050, 4_150..4_200]);
        let (mut left, mut right) = (original_left.clone(), original_right.clone());
        let cues = [SubtitleCue {
            start_ms: 950,
            end_ms: 1_150,
        }];
        let check = refine_boundary(&mut left, &mut right, &before, &after, &cues);
        assert_eq!(check.refined_ms, 1_150);
        assert!(check.issue.is_none());
        assert_eq!(left, matched(0..1_150, 1_000, None));
        assert_eq!(right, matched(1_150..2_000, 4_150, None));
    }

    #[test]
    fn speech_fallback_keeps_cut_and_reports_measured_levels() {
        let original_left = matched(0..1_000, 1_000, None);
        let original_right = matched(1_000..2_000, 4_000, None);
        let before = audio(&original_left, 1_500, &[]);
        let after = audio(&original_right, 3_500, &[]);
        let (mut left, mut right) = (original_left.clone(), original_right.clone());
        let check = refine_boundary(&mut left, &mut right, &before, &after, &[]);
        assert_eq!(check.refined_ms, 1_000);
        assert_eq!(check.pre_rms_50ms, Some(0.5));
        assert_eq!(check.post_rms_50ms, Some(0.5));
        assert_eq!(
            serde_json::to_value(check).unwrap()["issue"],
            serde_json::json!({"code": "RISKY_CUT", "reason": "SPEECH_ENERGY_AT_CUT"})
        );
        assert_eq!((left, right), (original_left, original_right));
    }

    #[test]
    fn subtitle_collision_flags_a_pause_inside_dialogue() {
        let original_left = matched(0..1_000, 1_000, None);
        let original_right = matched(1_000..2_000, 4_000, None);
        let before = audio(&original_left, 1_500, &[1_950..2_000]);
        let after = audio(&original_right, 3_500, &[4_000..4_050]);
        let cues = [SubtitleCue {
            start_ms: 980,
            end_ms: 1_020,
        }];
        let (mut left, mut right) = (original_left.clone(), original_right.clone());
        let check = refine_boundary(&mut left, &mut right, &before, &after, &cues);
        assert_eq!(check.issue.unwrap().reason, RiskReason::SubtitleCollision);
        assert_eq!(check.pre_rms_50ms, Some(0.0));
        assert_eq!(check.post_rms_50ms, Some(0.0));
        assert_eq!((left, right), (original_left, original_right));
    }

    #[test]
    fn signed_manual_offsets_shift_donor_reads_once() {
        let original_left = matched(0..1_000, 1_000, Some(200));
        let original_right = matched(1_000..2_000, 4_000, Some(-100));
        let before = audio(&original_left, 1_500, &[2_190..2_240]);
        let after = audio(&original_right, 3_400, &[3_940..3_990]);
        let (mut left, mut right) = (original_left.clone(), original_right.clone());
        let check = refine_boundary(&mut left, &mut right, &before, &after, &[]);
        assert_eq!(check.refined_ms, 1_040);
        assert!(check.issue.is_none());
        assert_eq!(left, matched(0..1_040, 1_000, Some(200)));
        assert_eq!(right, matched(1_040..2_000, 4_040, Some(-100)));
    }

    #[test]
    fn gap_is_silent_and_pause_beyond_search_limit_is_ignored() {
        let original = matched(0..1_000, 1_000, None);
        let mut left = original.clone();
        let mut right = EdlSegment {
            dst_start_ms: 1_000,
            dst_end_ms: 2_000,
            kind: EdlSegmentKind::Gap,
        };
        let beyond = audio(&original, 1_500, &[2_360..2_410]);
        let check = refine_boundary(&mut left, &mut right, &beyond, &None, &[]);
        assert_eq!(check.issue.unwrap().reason, RiskReason::SpeechEnergyAtCut);
        assert_eq!(check.post_rms_50ms, Some(0.0));
        let at_limit = audio(&original, 1_500, &[2_350..2_400]);
        let check = refine_boundary(&mut left, &mut right, &at_limit, &None, &[]);
        assert_eq!(check.refined_ms, 1_400);
        assert_eq!(right.dst_start_ms, 1_400);
        assert!(check.issue.is_none());
    }

    #[tokio::test]
    async fn reads_embedded_ass_and_srt_and_publishes_refinement() {
        let temp = tempfile::tempdir().unwrap();
        let ass = temp.path().join("dialogue.ass");
        let srt = temp.path().join("dialogue.srt");
        let mkv = temp.path().join("sample.mkv");
        fs::write(
            &ass,
            concat!(
                "[Script Info]\nScriptType: v4.00+\n\n[Events]\n",
                "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n",
                "Dialogue: 0,0:00:01.03,0:00:01.14,Default,,0,0,0,,Look, there!\n",
            ),
        )
        .await
        .unwrap();
        fs::write(&srt, "1\n00:00:00,800 --> 00:00:01,041\nDialogue\n\n")
            .await
            .unwrap();
        let options = CalibrationOptions::default();
        let mut command = Command::new(&options.ffmpeg);
        command
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=size=32x32:rate=25:duration=2",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=16000:cl=mono:d=2",
                "-i",
            ])
            .arg(&ass)
            .arg("-i")
            .arg(&srt)
            .args([
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-map",
                "2:s",
                "-map",
                "3:s",
                "-c:v",
                "ffv1",
                "-c:a",
                "pcm_s16le",
                "-c:s",
                "copy",
                "-metadata:s:a:0",
                "language=rus",
            ])
            .arg(&mkv);
        media::run(command, &options).await.unwrap();

        let mut edl = Edl {
            segments: vec![
                matched(0..1_000, 0, None),
                matched(1_000..2_000, 1_000, None),
            ],
        };
        for segment in &mut edl.segments {
            if let EdlSegmentKind::Match { donor_file, .. } = &mut segment.kind {
                *donor_file = mkv.clone();
            }
        }
        let input = temp.path().join("edl.json");
        let original = serde_json::to_vec(&edl).unwrap();
        fs::write(&input, &original).await.unwrap();
        let report = refine_edl_file(&input, &mkv, temp.path(), &options)
            .await
            .unwrap();

        assert_eq!(report.risky_cuts, 0);
        assert_eq!(report.cuts[0].refined_ms, 1_140);
        assert_eq!(fs::read(input).await.unwrap(), original);
        let refined: Edl =
            serde_json::from_slice(&fs::read(temp.path().join(SAFE_CUT_EDL_FILE)).await.unwrap())
                .unwrap();
        assert_eq!(refined.segments[1].dst_start_ms, 1_140);
        assert!(temp.path().join(SAFE_CUT_QA_FILE).is_file());
    }
}
