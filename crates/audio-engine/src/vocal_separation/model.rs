use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use half::f16;

pub const MODEL_FILE: &str = "Kim_Vocal_2.weights-fp16-v1.onnx";
// Kim Vocal 2 by KimberleyJensen, distributed by Ultimate Vocal Remover.
const SOURCE: &str = "https://huggingface.co/Politrees/UVR_resources/resolve/0472e5cd4e0f77b95ca2df7a8162992e6799fa49/MDXNet_models/Kim_Vocal_2.onnx";
pub const SOURCE_BYTES: usize = 66_759_214;
const SOURCE_SHA256: &str = "ce74ef3b6a6024ce44211a07be9cf8bc6d87728cc852a68ab34eb8e58cde9c8b";

pub fn is_cached(dir: &Path) -> bool {
    dir.join(MODEL_FILE).is_file()
}

pub(super) async fn cached_model(dir: &Path) -> Result<PathBuf> {
    cached_model_with_progress(dir, |_, _| {}).await
}

pub async fn cached_model_with_progress(
    dir: &Path,
    on_progress: impl FnMut(u64, u64) + Send,
) -> Result<PathBuf> {
    static DOWNLOAD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _lock = DOWNLOAD.lock().await;
    let path = dir.join(MODEL_FILE);
    if !path.is_file() {
        let data = super::download_with_progress(SOURCE, SOURCE_BYTES, SOURCE_SHA256, on_progress)
            .await
            .context("Could not download the Kim Vocal 2 model")?;
        let path = path.clone();
        tokio::task::spawn_blocking(move || {
            use std::io::Write;

            let quantized = quantize(&data)?;
            let parent = path.parent().context("Missing model directory")?;
            std::fs::create_dir_all(parent)?;
            let mut temp = tempfile::NamedTempFile::new_in(parent)?;
            temp.write_all(&quantized)?;
            super::publish(temp, &path)
        })
        .await??;
    }
    Ok(path.canonicalize()?)
}

// Weight-only FP16 storage. Casts keep the original FP32 graph compatible with CPU
// and DirectML. Preserve every other field of the pinned ONNX protobuf verbatim.
fn quantize(input: &[u8]) -> Result<Vec<u8>> {
    let mut output = Vec::with_capacity(input.len() / 2 + 1024 * 1024);
    for field in Fields(input) {
        let field = field?;
        if field.tag == 7 && field.wire == 2 {
            // ModelProto.graph
            let mut casts = Vec::new();
            let mut graph = Vec::new();
            for item in Fields(field.data) {
                let item = item?;
                if item.tag == 5 && item.wire == 2 {
                    // GraphProto.initializer
                    if let Some(tensor) = quantize_weight(item.data, &mut casts)? {
                        bytes(&mut graph, 5, &tensor);
                        continue;
                    }
                }
                graph.extend_from_slice(item.encoded);
            }
            ensure!(!casts.is_empty(), "Kim Vocal 2 has no quantizable weights");
            casts.extend_from_slice(&graph);
            bytes(&mut output, 7, &casts);
        } else {
            output.extend_from_slice(field.encoded);
        }
    }
    Ok(output)
}

fn quantize_weight(input: &[u8], casts: &mut Vec<u8>) -> Result<Option<Vec<u8>>> {
    let fields = Fields(input).collect::<Result<Vec<_>>>()?;
    let data_type = fields.iter().find(|field| field.tag == 2);
    let raw = fields.iter().find(|field| field.tag == 9);
    let name = fields.iter().find(|field| field.tag == 8);
    let (Some(raw), Some(name)) = (raw, name) else {
        return Ok(None);
    };
    if !data_type.is_some_and(|field| field.data == [1])
        || raw.data.len() < 4096
        || raw.data.len() % 4 != 0
    {
        return Ok(None);
    }
    let mut packed = Vec::with_capacity(raw.data.len() / 2);
    for value in raw.data.chunks_exact(4) {
        let value = f16::from_f32(f32::from_le_bytes(value.try_into()?));
        if !value.is_finite() {
            return Ok(None);
        }
        packed.extend_from_slice(&value.to_le_bytes());
    }
    let storage_name = [b"onepace_fp16_".as_slice(), name.data].concat();
    let mut attribute = Vec::new();
    bytes(&mut attribute, 1, b"to");
    integer(&mut attribute, 3, 1); // FLOAT
    integer(&mut attribute, 20, 2); // INT attribute
    let mut cast = Vec::new();
    bytes(&mut cast, 1, &storage_name);
    bytes(&mut cast, 2, name.data);
    bytes(&mut cast, 4, b"Cast");
    bytes(&mut cast, 5, &attribute);
    bytes(casts, 1, &cast);
    let mut tensor = Vec::with_capacity(packed.len() + 128);
    for field in fields {
        match field.tag {
            2 => integer(&mut tensor, 2, 10), // FLOAT16
            8 => bytes(&mut tensor, 8, &storage_name),
            9 => bytes(&mut tensor, 9, &packed),
            _ => tensor.extend_from_slice(field.encoded),
        }
    }
    Ok(Some(tensor))
}

struct Field<'a> {
    tag: usize,
    wire: usize,
    data: &'a [u8],
    encoded: &'a [u8],
}

struct Fields<'a>(&'a [u8]);

impl<'a> Iterator for Fields<'a> {
    type Item = Result<Field<'a>>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.0.is_empty() {
            return None;
        }
        let encoded = self.0;
        let result = (|| {
            let key = read_varint(&mut self.0)?;
            let wire = key & 7;
            let len = match wire {
                0 => {
                    let mut value = self.0;
                    read_varint(&mut value)?;
                    self.0.len() - value.len()
                }
                1 => 8,
                2 => read_varint(&mut self.0)?,
                5 => 4,
                _ => bail!("Unsupported ONNX protobuf field"),
            };
            let (data, rest) = self
                .0
                .split_at_checked(len)
                .context("Truncated ONNX field")?;
            self.0 = rest;
            Ok(Field {
                tag: key >> 3,
                wire,
                data,
                encoded: &encoded[..encoded.len() - rest.len()],
            })
        })();
        if result.is_err() {
            self.0 = &[];
        }
        Some(result)
    }
}

fn read_varint(input: &mut &[u8]) -> Result<usize> {
    let mut value = 0_u64;
    for shift in (0..=63).step_by(7) {
        let (&byte, rest) = input.split_first().context("Truncated ONNX varint")?;
        *input = rest;
        value |= u64::from(byte & 127) << shift;
        if byte < 128 {
            return Ok(value.try_into()?);
        }
    }
    bail!("Invalid ONNX varint")
}

fn varint(out: &mut Vec<u8>, mut value: usize) {
    while value >= 128 {
        out.push((value as u8 & 127) | 128);
        value >>= 7;
    }
    out.push(value as u8);
}

fn integer(out: &mut Vec<u8>, tag: usize, value: usize) {
    varint(out, tag << 3);
    varint(out, value);
}

fn bytes(out: &mut Vec<u8>, tag: usize, data: &[u8]) {
    varint(out, tag << 3 | 2);
    varint(out, data.len());
    out.extend_from_slice(data);
}
