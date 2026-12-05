//! ═══════════════════════════════════════════════════════════════════════
//!   Prober: GGUF Header & KV Metadata Probing (SSOT Binding)
//! ═══════════════════════════════════════════════════════════════════════

use anyhow::{bail, Result};
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{BufRead, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

#[derive(Debug, Clone, Default)]
pub struct GgufProbeResult {
    pub architecture: Option<String>,
    pub context_window: Option<String>,
    pub chat_template: Option<String>,
    pub quantization: Option<String>,
    pub parameter_count: Option<String>,
    pub think_start_tag: Option<String>,
    pub think_end_tag: Option<String>,
    pub is_embedding: bool,
    pub has_vision: bool,
    pub has_audio: bool,
}

/// One tensor entry from the GGUF tensor table.
#[derive(Debug, Clone)]
pub struct GgufTensor {
    pub name: String,
    pub dims: Vec<usize>,
    pub ggml_type: u32,
    /// Offset inside the tensor data section
    pub offset: u64,
    /// Bytes on disk: distance to the next tensor (or to the end of file for the last one)
    pub size_bytes: u64,
}

/// Everything the GGUF header says, read by the single parser below.
/// The quantization name of a GGUF `general.file_type` number: the `LLAMA_FTYPE_*` enum of llama.cpp
/// (`engine/llama/llama.cpp/include/llama.h:119-161`) without its `MOSTLY_` prefix, so 15 is "Q4_K_M".
/// Numbers llama.cpp removed or does not define give None, never a guess.
pub fn file_type_name(file_type: u32) -> Option<&'static str> {
    Some(match file_type {
        0 => "F32",
        1 => "F16",
        2 => "Q4_0",
        3 => "Q4_1",
        7 => "Q8_0",
        8 => "Q5_0",
        9 => "Q5_1",
        10 => "Q2_K",
        11 => "Q3_K_S",
        12 => "Q3_K_M",
        13 => "Q3_K_L",
        14 => "Q4_K_S",
        15 => "Q4_K_M",
        16 => "Q5_K_S",
        17 => "Q5_K_M",
        18 => "Q6_K",
        19 => "IQ2_XXS",
        20 => "IQ2_XS",
        21 => "Q2_K_S",
        22 => "IQ3_XS",
        23 => "IQ3_XXS",
        24 => "IQ1_S",
        25 => "IQ4_NL",
        26 => "IQ3_S",
        27 => "IQ3_M",
        28 => "IQ2_S",
        29 => "IQ2_M",
        30 => "IQ4_XS",
        31 => "IQ1_M",
        32 => "BF16",
        36 => "TQ1_0",
        37 => "TQ2_0",
        38 => "MXFP4_MOE",
        39 => "NVFP4",
        40 => "Q1_0",
        41 => "Q2_0",
        42 => "F8_E4M3",
        _ => return None,
    })
}

#[derive(Debug, Clone, Default)]
pub struct GgufHeader {
    /// Scalars and strings as text; arrays as a short "[...Array: len=N]" summary
    pub metadata: HashMap<String, String>,
    /// Integer / bool arrays up to MAX_STORED_ARRAY_LEN items (e.g. per-layer head_count_kv, sliding_window_pattern)
    pub int_arrays: HashMap<String, Vec<i64>>,
    /// Codec language names actually present in tokenizer control tokens; no weights loaded.
    pub speech_languages: Vec<String>,
    pub tensors: Vec<GgufTensor>,
}

impl GgufHeader {
    /// Weights in this file: the element count of every tensor, summed. Ollama counts the same way
    /// for its `general.parameter_count` (`fs/gguf/metadata.go`, `parameterCount += tensor.NumValues()`).
    /// A split model needs the sum over all its parts.
    pub fn parameter_count(&self) -> u64 {
        self.tensors
            .iter()
            .map(|tensor| tensor.dims.iter().map(|&dim| dim as u64).product::<u64>())
            .sum()
    }

    /// Tokens in the vocabulary: the length of `tokenizer.ggml.tokens`, which is the size llama.cpp
    /// gives its vocabulary (llama.cpp `src/llama-vocab.cpp:2822,2859`, `id_to_token.resize(n_tokens)`). None when the
    /// file has no token list
    pub fn token_count(&self) -> Option<u64> {
        let summary = self.metadata.get("tokenizer.ggml.tokens")?;
        let rest = summary.strip_prefix(STRING_ARRAY_SUMMARY)?;
        rest[..rest.find(|c: char| !c.is_ascii_digit())?].parse().ok()
    }
}

/// Start of the summary a string array is stored as (`read_array`), followed by its length
const STRING_ARRAY_SUMMARY: &str = "[StringArray: len=";

/// Per-layer arrays are tiny; vocab-sized arrays (token types, scores) are skipped, not stored.
const MAX_STORED_ARRAY_LEN: u64 = 4096;
/// GGUF default alignment of the tensor data section when `general.alignment` is absent (GGUF spec).
const GGUF_DEFAULT_ALIGNMENT: u64 = 32;
const HEADER_CACHE_CAPACITY: usize = 16;

struct CachedHeader {
    path: PathBuf,
    stamp: (u64, SystemTime),
    header: Arc<GgufHeader>,
}

static HEADER_CACHE: LazyLock<Mutex<VecDeque<CachedHeader>>> =
    LazyLock::new(|| Mutex::new(VecDeque::new()));

pub struct GgufProber;

impl GgufProber {
    /// Codec language control token, independent of a particular model name.
    pub fn speech_language_token(token: &str) -> Option<&str> {
        token.strip_prefix("<|codec_language_")?.strip_suffix("|>")
            .filter(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_' || b == b'-'))
    }
    /// Probes a GGUF file and extracts architectural metadata
    pub fn probe_file(path: &Path) -> Result<GgufProbeResult, String> {
        let header = Self::read_header(path).map_err(|e| e.to_string())?;
        Ok(Self::probe_header(&header))
    }

    /// Metadata interpretation for consumers that already own the parsed header.
    pub fn probe_header(header: &GgufHeader) -> GgufProbeResult {
        let metadata = &header.metadata;

        let architecture = metadata.get("general.architecture").cloned();
        let arch_prefix = architecture.as_deref().unwrap_or("llama");

        let context_window = metadata
            .get(&format!("{}.context_length", arch_prefix))
            .or_else(|| metadata.get("general.context_length"))
            .cloned();

        let chat_template = metadata.get("tokenizer.chat_template").cloned();

        let quantization = metadata
            .get("general.file_type")
            .and_then(|value| value.parse::<u32>().ok())
            .and_then(file_type_name)
            .map(str::to_owned);

        let parameter_count = metadata.get("general.parameter_count").cloned();

        // Attention value tensors are not vision encoders. Positive encoder
        // flags are metadata evidence; package/config resolution adds companions.
        let has_vision = metadata
            .get("clip.has_vision_encoder")
            .is_some_and(|v| v == "true");
        let has_audio = metadata
            .get("clip.has_audio_encoder")
            .is_some_and(|v| v == "true");

        let is_embedding = metadata
            .get("general.architecture")
            .map(|a| a == "bert" || a == "nomic_bert" || a == "jina_bert")
            .unwrap_or(false)
            || header
                .tensors
                .iter()
                .any(|tensor| tensor.name.to_lowercase().contains("pooling"));

        let (think_start_tag, think_end_tag) = (None, None);

        GgufProbeResult {
            architecture,
            context_window,
            chat_template,
            quantization,
            parameter_count,
            think_start_tag,
            think_end_tag,
            is_embedding,
            has_vision,
            has_audio,
        }
    }

    /// The single GGUF header parser: metadata, integer arrays, and the tensor table with byte sizes.
    /// Immutable cached headers are reused only while canonical path, size and mtime match.
    pub fn read_header(path: &Path) -> Result<GgufHeader> {
        let path = path.canonicalize()?;
        let metadata = std::fs::metadata(&path)?;
        let stamp = metadata.modified().ok().map(|time| (metadata.len(), time));
        if let (Some(stamp), Ok(mut cache)) = (stamp, HEADER_CACHE.lock()) {
            if let Some(index) = cache
                .iter()
                .position(|item| item.path == path && item.stamp == stamp)
            {
                if let Some(item) = cache.remove(index) {
                    let header = (*item.header).clone();
                    cache.push_back(item);
                    return Ok(header);
                }
            }
        }
        let header = Self::parse_header(&path, metadata.len())?;
        let after = std::fs::metadata(&path)?;
        if stamp != after.modified().ok().map(|time| (after.len(), time)) {
            bail!("GGUF changed during metadata inspection");
        }
        if let (Some(stamp), Ok(mut cache)) = (stamp, HEADER_CACHE.lock()) {
            cache.retain(|item| item.path != path);
            while cache.len() >= HEADER_CACHE_CAPACITY {
                cache.pop_front();
            }
            cache.push_back(CachedHeader {
                path,
                stamp,
                header: Arc::new(header.clone()),
            });
        }
        Ok(header)
    }

    fn parse_header(path: &Path, file_len: u64) -> Result<GgufHeader> {
        let f = File::open(path)?;
        let mut file = std::io::BufReader::with_capacity(1024 * 1024, f);

        let mut magic = [0u8; 4];
        file.read_exact(&mut magic)?;
        if &magic != b"GGUF" {
            bail!("Not a valid GGUF binary");
        }

        let mut version = [0u8; 4];
        file.read_exact(&mut version)?;

        let mut counts = [0u8; 16];
        file.read_exact(&mut counts)?;
        let tensor_count = u64::from_le_bytes(counts[0..8].try_into().unwrap());
        let metadata_kv_count = u64::from_le_bytes(counts[8..16].try_into().unwrap());

        let mut header = GgufHeader::default();

        for _ in 0..metadata_kv_count {
            let key = Self::read_string(&mut file)?;
            let value_type = Self::read_u32(&mut file)?;
            let (value, array) = Self::read_value(&mut file, value_type, &mut header.speech_languages, key == "tokenizer.ggml.tokens")?;
            if let Some(values) = array {
                header.int_arrays.insert(key.clone(), values);
            }
            header.metadata.insert(key, value);
        }

        for _ in 0..tensor_count {
            let name = Self::read_string(&mut file)?;
            let n_dims = Self::read_u32(&mut file)?;
            let mut dims = Vec::with_capacity(n_dims as usize);
            for _ in 0..n_dims {
                dims.push(Self::read_u64(&mut file)? as usize);
            }
            let ggml_type = Self::read_u32(&mut file)?;
            let offset = Self::read_u64(&mut file)?;
            header.tensors.push(GgufTensor {
                name,
                dims,
                ggml_type,
                offset,
                size_bytes: 0,
            });
        }

        // Tensor data starts at the next aligned position after the tensor table
        let alignment = header
            .metadata
            .get("general.alignment")
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|a| *a > 0)
            .unwrap_or(GGUF_DEFAULT_ALIGNMENT);
        let table_end = file.stream_position()?;
        let data_start = table_end.div_ceil(alignment) * alignment;
        let data_len = file_len.saturating_sub(data_start);

        let mut order: Vec<usize> = (0..header.tensors.len()).collect();
        order.sort_by_key(|&i| header.tensors[i].offset);
        for (k, &i) in order.iter().enumerate() {
            let end = order
                .get(k + 1)
                .map(|&j| header.tensors[j].offset)
                .unwrap_or(data_len);
            header.tensors[i].size_bytes = end.saturating_sub(header.tensors[i].offset);
        }

        Ok(header)
    }

    /// Metadata map, tensor dims and tensor count (thin view over `read_header`).
    pub fn probe(
        path: &Path,
    ) -> Result<(HashMap<String, String>, HashMap<String, Vec<usize>>, usize)> {
        let header = Self::read_header(path)?;
        let count = header.tensors.len();
        let dims = header
            .tensors
            .into_iter()
            .map(|t| (t.name, t.dims))
            .collect();
        Ok((header.metadata, dims, count))
    }

    fn read_string(file: &mut std::io::BufReader<File>) -> Result<String> {
        let len = Self::read_u64(file)?;
        let mut buf = vec![0u8; len as usize];
        file.read_exact(&mut buf)?;
        Ok(String::from_utf8_lossy(&buf).to_string())
    }

    fn read_u32(file: &mut std::io::BufReader<File>) -> Result<u32> {
        let mut buf = [0u8; 4];
        file.read_exact(&mut buf)?;
        Ok(u32::from_le_bytes(buf))
    }

    fn read_u64(file: &mut std::io::BufReader<File>) -> Result<u64> {
        let mut buf = [0u8; 8];
        file.read_exact(&mut buf)?;
        Ok(u64::from_le_bytes(buf))
    }

    /// Reads one metadata value. Integer/bool arrays up to MAX_STORED_ARRAY_LEN are also returned as numbers.
    fn read_value(
        file: &mut std::io::BufReader<File>,
        value_type: u32,
        languages: &mut Vec<String>,
        vocabulary: bool,
    ) -> Result<(String, Option<Vec<i64>>)> {
        if value_type == 9 {
            return Self::read_array(file, languages, vocabulary);
        }
        Ok((Self::read_scalar(file, value_type)?, None))
    }

    fn read_scalar(file: &mut std::io::BufReader<File>, value_type: u32) -> Result<String> {
        match value_type {
            0 | 1 | 7 => {
                let mut buf = [0u8; 1];
                file.read_exact(&mut buf)?;
                if value_type == 7 {
                    Ok(if buf[0] == 0 {
                        "false".into()
                    } else {
                        "true".into()
                    })
                } else {
                    Ok(format!("{}", buf[0]))
                }
            }
            2 | 3 => {
                let mut buf = [0u8; 2];
                file.read_exact(&mut buf)?;
                Ok(format!("{}", u16::from_le_bytes(buf)))
            }
            4 | 5 | 6 => {
                let mut buf = [0u8; 4];
                file.read_exact(&mut buf)?;
                if value_type == 6 {
                    Ok(format!("{}", f32::from_le_bytes(buf)))
                } else {
                    Ok(format!("{}", u32::from_le_bytes(buf)))
                }
            }
            10 | 11 | 12 => {
                let mut buf = [0u8; 8];
                file.read_exact(&mut buf)?;
                if value_type == 12 {
                    Ok(format!("{}", f64::from_le_bytes(buf)))
                } else {
                    Ok(format!("{}", u64::from_le_bytes(buf)))
                }
            }
            8 => Self::read_string(file),
            _ => bail!("Unknown GGUF value type: {}", value_type),
        }
    }

    fn read_array(file: &mut std::io::BufReader<File>, languages: &mut Vec<String>, vocabulary: bool) -> Result<(String, Option<Vec<i64>>)> {
        let item_type = Self::read_u32(file)?;
        let len = Self::read_u64(file)?;
        match item_type {
            8 => {
                // String array (vocab, merges): read past it, keep a short summary
                let mut first = Vec::new();
                for i in 0..len {
                    let length = Self::read_u64(file)?;
                    // Control tokens are short. Keep at most a bounded set, never the full vocab.
                    if vocabulary && length <= 128 {
                        let mut bytes = [0_u8; 128];
                        let bytes = &mut bytes[..length as usize];
                        file.read_exact(bytes)?;
                        if let Ok(token) = std::str::from_utf8(bytes) {
                            if let Some(name) = Self::speech_language_token(token) {
                                if languages.len() < MAX_STORED_ARRAY_LEN as usize && !languages.iter().any(|v| v == name) {
                                    languages.push(name.to_owned());
                                }
                            }
                        }
                        if i < 10 { first.push(String::from_utf8_lossy(bytes).into_owned()); }
                    } else if i < 10 {
                        let mut bytes = vec![0; usize::try_from(length)?];
                        file.read_exact(&mut bytes)?;
                        let token = String::from_utf8_lossy(&bytes).into_owned();
                        first.push(token);
                    } else {
                        // Discard unretained vocabulary strings without allocating/converting each one.
                        // fill_buf/consume still detects a truncated last string (a seek would not).
                        let mut remaining = length;
                        while remaining > 0 {
                            let available = file.fill_buf()?;
                            if available.is_empty() {
                                bail!("Truncated GGUF string array");
                            }
                            let used = remaining.min(available.len() as u64) as usize;
                            file.consume(used);
                            remaining -= used as u64;
                        }
                    }
                }
                Ok((
                    format!("{STRING_ARRAY_SUMMARY}{}, first_few={:?}]", len, first),
                    None,
                ))
            }
            0 | 1 | 2 | 3 | 4 | 5 | 7 | 10 | 11 => {
                let summary = format!("[PrimitiveArray: len={}, type={}]", len, item_type);
                if len > MAX_STORED_ARRAY_LEN {
                    file.seek(SeekFrom::Current(
                        (Self::scalar_size(item_type) * len) as i64,
                    ))?;
                    return Ok((summary, None));
                }
                let mut values = Vec::with_capacity(len as usize);
                for _ in 0..len {
                    let v = match Self::read_scalar(file, item_type)?.as_str() {
                        "true" => 1,
                        "false" => 0,
                        t => t.parse::<i64>().unwrap_or(0),
                    };
                    values.push(v);
                }
                Ok((summary, Some(values)))
            }
            6 | 12 => {
                // Float arrays are not used for placement; skip them
                file.seek(SeekFrom::Current(
                    (Self::scalar_size(item_type) * len) as i64,
                ))?;
                Ok((
                    format!("[PrimitiveArray: len={}, type={}]", len, item_type),
                    None,
                ))
            }
            _ => bail!("Unsupported GGUF array item type: {}", item_type),
        }
    }

    /// Byte size of one GGUF scalar of the given type (GGUF spec).
    fn scalar_size(value_type: u32) -> u64 {
        match value_type {
            0 | 1 | 7 => 1,
            2 | 3 => 2,
            4 | 5 | 6 => 4,
            10 | 11 | 12 => 8,
            _ => 0,
        }
    }

    /// ⚡ Checks if the model has Native MTP (Multi-Token Prediction) support
    pub fn check_native_mtp(tensor_infos: &HashMap<String, Vec<usize>>) -> bool {
        tensor_infos
            .keys()
            .any(|k| k.contains(".mtp") || k.ends_with("mtp"))
    }

    /// ⚡ Checks if the model has recurrent/SSM (State Space Model) layers.
    pub fn check_recurrent_ssm(
        metadata: &HashMap<String, String>,
        tensor_infos: &HashMap<String, Vec<usize>>,
    ) -> bool {
        if let Some(arch) = metadata.get("general.architecture") {
            let arch_lower = arch.to_lowercase();
            let recurrent_archs = ["mamba", "rwkv", "ssm", "falcon_mamba", "jamba", "zamba"];
            if recurrent_archs.iter().any(|a| arch_lower.contains(a)) {
                return true;
            }
        }

        let hybrid_meta_signals = [
            "layer_types",
            "ssm_state_size",
            "d_state",
            "conv_kernel",
            "time_mix_extra_dim",
        ];
        if metadata
            .keys()
            .any(|k| hybrid_meta_signals.iter().any(|sig| k.contains(sig)))
        {
            return true;
        }

        let ssm_tensor_patterns = [
            ".ssm", "ssm_", ".conv_1d", ".a_log", ".dt_", "time_mix", ".mamba", "rwkv_",
        ];
        if tensor_infos
            .keys()
            .any(|k| ssm_tensor_patterns.iter().any(|p| k.contains(p)))
        {
            return true;
        }

        false
    }

    /// Reads model geometry from the GGUF header. Missing required keys are an error, never a guess.
    /// Optional keys fall back to the same defaults llama.cpp uses (llama-model.cpp load_hparams).
    pub fn probe_geometry(path: &Path) -> Result<crate::gguf::ModelGeometry> {
        let header = Self::read_header(path)?;
        Self::geometry_from_header(path, &header)
    }

    /// Interpret a header already owned by package discovery; placement math is unchanged.
    pub fn geometry_from_header(
        path: &Path,
        header: &GgufHeader,
    ) -> Result<crate::gguf::ModelGeometry> {
        let meta = &header.metadata;
        let architecture = meta.get("general.architecture").cloned().ok_or_else(|| {
            anyhow::anyhow!("GGUF has no general.architecture: {}", path.display())
        })?;
        let key = |k: &str| format!("{}.{}", architecture, k);
        let get_u32 = |k: &str| meta.get(&key(k)).and_then(|v| v.parse::<u32>().ok());
        let required = |k: &str| {
            get_u32(k)
                .ok_or_else(|| anyhow::anyhow!("GGUF is missing {} ({})", key(k), path.display()))
        };

        let block_count = required("block_count")?;
        let context_length = required("context_length")?;
        let embedding_length = required("embedding_length")?;
        let head_count = required("attention.head_count")?;

        // head_count_kv is a scalar or a per-layer array; absent means no GQA (llama.cpp: n_head_kv = n_head)
        let head_count_kv_per_layer: Vec<u32> =
            match header.int_arrays.get(&key("attention.head_count_kv")) {
                Some(arr) => arr.iter().map(|v| *v as u32).collect(),
                None => vec![
                    get_u32("attention.head_count_kv").unwrap_or(head_count);
                    block_count as usize
                ],
            };
        let head_count_kv = head_count_kv_per_layer
            .first()
            .copied()
            .unwrap_or(head_count);

        // llama.cpp default head size: n_embd / n_head
        let default_head = if head_count > 0 {
            embedding_length / head_count
        } else {
            0
        };
        let key_length = get_u32("attention.key_length").unwrap_or(default_head);
        let value_length = get_u32("attention.value_length").unwrap_or(default_head);
        let key_length_swa = get_u32("attention.key_length_swa").unwrap_or(key_length);
        let value_length_swa = get_u32("attention.value_length_swa").unwrap_or(value_length);

        // Sliding window layers, marked the way llama.cpp marks them (load_swa_pattern): the listed
        // array, else a period (the scalar key, else the architecture's default). An architecture
        // with no known default counts every layer as full attention (an over-estimate of KV, never
        // an under-estimate)
        let sliding_window = get_u32("attention.sliding_window").filter(|w| *w > 0);
        let swa_trunk = block_count.saturating_sub(get_u32("nextn_predict_layers").unwrap_or(0));
        let swa_layers: Vec<bool> = match header.int_arrays.get(&key("attention.sliding_window_pattern")) {
            Some(arr) => arr.iter().map(|v| *v != 0).collect(),
            None => sliding_window
                .and_then(|_| {
                    let (default_period, dense_first) = default_swa_pattern(&architecture)?;
                    Some((get_u32("attention.sliding_window_pattern").unwrap_or(default_period), dense_first))
                })
                .map(|(period, dense_first)| swa_pattern(block_count, swa_trunk, period, dense_first))
                .unwrap_or_default(),
        };
        let shared_kv_layers = get_u32("attention.shared_kv_layers").unwrap_or(0);

        // Hybrid models (Qwen3.5, Qwen3-Next): linear-attention layers keep a fixed state, not a KV
        // cache. Marked the way llama.cpp marks them (the listed array, else every layer of the trunk
        // but each `full_attention_interval`-th; next-token-prediction layers are attention), and only
        // when the state size is known (ssm.* keys); otherwise every layer counts as full attention
        let trunk = block_count.saturating_sub(get_u32("nextn_predict_layers").unwrap_or(0));
        let (recurrent_layers, recurrent_state_bytes) =
            match (get_u32("ssm.conv_kernel"), get_u32("ssm.inner_size"), get_u32("ssm.state_size")) {
                (Some(d_conv), Some(d_inner), Some(d_state)) if d_inner > 0 && d_state > 0 => {
                    let listed = header
                        .int_arrays
                        .get(&key("attention.recurrent_layers"))
                        .map(|arr| arr.iter().map(|v| *v != 0).collect::<Vec<_>>());
                    let layers = listed.or_else(|| {
                        get_u32("full_attention_interval").filter(|i| *i > 0).map(|interval| {
                            (0..block_count).map(|i| i < trunk && (i + 1) % interval != 0).collect()
                        })
                    });
                    match layers {
                        // llama.cpp n_embd_r + n_embd_s, both f32: conv state (d_conv - 1 columns of
                        // the inner size and the B/C groups) and the SSM state (d_state x d_inner)
                        Some(layers) => {
                            let groups = get_u32("ssm.group_count").unwrap_or(0) as u64;
                            let conv = d_conv.saturating_sub(1) as u64
                                * (d_inner as u64 + 2 * groups * d_state as u64);
                            (layers, (conv + d_state as u64 * d_inner as u64) * 4)
                        }
                        None => (Vec::new(), 0),
                    }
                }
                _ => (Vec::new(), 0),
            };

        let mut weights = crate::gguf::WeightBytes {
            layer: vec![0; block_count as usize],
            layer_experts: vec![0; block_count as usize],
            ..Default::default()
        };
        let mut token_embd_bytes = 0u64;
        let mut has_output_weight = false;
        let mut vocab_size = 0u32;
        // A gguf-split set: llama.cpp loads every file of the set (llama-model-loader.cpp, `files`), so
        // the weights and the size are the sum over all of them. Qwen4-35B-A3B keeps its 11.5 GB n-gram
        // table (`per_layer_token_embd.weight`) alone in file 2; counting file 1 only hid it (run 104)
        let mut file_size_bytes = std::fs::metadata(path)?.len();
        let mut other_parts: Vec<GgufHeader> = Vec::new();
        for part in Self::split_siblings(path) {
            file_size_bytes += std::fs::metadata(&part)?.len();
            other_parts.push(Self::read_header(&part)?);
        }
        for t in header.tensors.iter().chain(other_parts.iter().flat_map(|h| h.tensors.iter())) {
            weights.total += t.size_bytes;
            let block = t
                .name
                .strip_prefix("blk.")
                .and_then(|rest| rest.split('.').next())
                .and_then(|n| n.parse::<usize>().ok());
            match block {
                Some(b) if b < weights.layer.len() => {
                    if Self::is_routed_expert(&t.name) {
                        weights.layer_experts[b] += t.size_bytes;
                    } else {
                        weights.layer[b] += t.size_bytes;
                    }
                }
                _ if Self::is_input_embedding(&t.name) => {
                    weights.input_cpu += t.size_bytes;
                    if t.name == "token_embd.weight" {
                        token_embd_bytes = t.size_bytes;
                        // shape is [n_embd, n_vocab]
                        vocab_size = t.dims.get(1).copied().unwrap_or(0) as u32;
                    }
                }
                _ => {
                    if t.name == "output.weight" {
                        has_output_weight = true;
                    }
                    weights.output += t.size_bytes;
                }
            }
        }
        if !has_output_weight {
            weights.tied_output_copy = token_embd_bytes;
        }

        Ok(crate::gguf::ModelGeometry {
            architecture: architecture.clone(),
            context_length,
            embedding_length,
            block_count,
            head_count,
            head_count_kv,
            head_count_kv_per_layer,
            key_length,
            value_length,
            key_length_swa,
            value_length_swa,
            sliding_window,
            swa_layers,
            shared_kv_layers,
            recurrent_layers,
            recurrent_state_bytes,
            expert_count: get_u32("expert_count"),
            expert_used_count: get_u32("expert_used_count"),
            file_size_bytes,
            vocab_size,
            weights,
        })
    }

    /// The other files of the gguf-split set `path` belongs to (`<prefix>-NNNNN-of-NNNNN.gguf`, the
    /// name llama.cpp's `llama_split_path` builds), in index order; empty for a single file. A missing
    /// part is an error later in llama.cpp too, so it is an error here, not a smaller model.
    pub fn split_siblings(path: &Path) -> Vec<PathBuf> {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return Vec::new() };
        let Some((_, index, count)) = crate::taxonomy::UniversalQuantization::gguf_split(name) else { return Vec::new() };
        // "-00001-of-00002.gguf" is 20 bytes; the prefix keeps its own spelling
        let Some(prefix) = name.get(..name.len().saturating_sub(20)) else { return Vec::new() };
        (1..=count)
            .filter(|i| *i != index)
            .map(|i| path.with_file_name(format!("{prefix}-{i:05}-of-{count:05}.gguf")))
            .collect()
    }

    /// Routed-expert tensors, same match as llama.cpp `LLM_FFN_EXPS_REGEX` (`.ffn_(up|down|gate|gate_up)_(ch|)exps`).
    pub fn is_routed_expert(name: &str) -> bool {
        name.contains(".ffn_") && (name.contains("_exps") || name.contains("_chexps"))
    }

    /// Input-layer embedding tensors, which llama.cpp keeps on CPU regardless of n_gpu_layers.
    fn is_input_embedding(name: &str) -> bool {
        name.starts_with("token_embd.") || name.starts_with("per_layer_token_embd.")
    }
}

/// The sliding-window period llama.cpp gives an architecture whose file sets a window but lists no
/// layers (`load_swa_pattern(ml, n, dense_first)` in `src/models/<arch>.cpp`), and whether the
/// full-attention layer comes first in each period. Only architectures that take the window from the
/// file; the ones where llama.cpp sets the window itself are left out.
fn default_swa_pattern(architecture: &str) -> Option<(u32, bool)> {
    Some(match architecture {
        "gemma2" | "gpt-oss" => (2, false),
        "gemma3n" => (5, false),
        "gemma3" | "gemma-embedding" => (6, false),
        "cohere2" | "olmo2" | "mellum" | "afmoe" | "exaone-moe" | "limite" | "muse-glimmer" => (4, false),
        "cohere2moe" | "laguna" => (4, true),
        "plamo3" => (8, false),
        _ => return None,
    })
}

/// llama.cpp `llama_hparams::set_swa_pattern`: in each period of `n` trunk layers one layer is full
/// attention (the last, or the first when `dense_first`); `n == 0` makes every trunk layer sliding.
/// Layers after the trunk (next-token prediction) are full attention.
fn swa_pattern(block_count: u32, trunk: u32, n: u32, dense_first: bool) -> Vec<bool> {
    (0..block_count)
        .map(|il| {
            il < trunk && (n == 0 || if dense_first { il % n != 0 } else { il % n < n - 1 })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliding_window_layers_follow_llama_cpp_when_the_file_lists_none() {
        // Gemma 3: five sliding layers, then one full (llama.cpp `load_swa_pattern(ml, 6)`)
        let gemma3 = swa_pattern(12, 12, 6, false);
        assert_eq!(gemma3, [true, true, true, true, true, false, true, true, true, true, true, false]);
        // dense_first: the full layer opens each period
        assert_eq!(swa_pattern(8, 8, 4, true), [false, true, true, true, false, true, true, true]);
        // next-token-prediction layers after the trunk stay full; period 0 = every trunk layer sliding
        assert_eq!(swa_pattern(4, 3, 0, false), [true, true, true, false]);
        assert_eq!(default_swa_pattern("gemma3"), Some((6, false)));
        assert_eq!(default_swa_pattern("gpt-oss"), Some((2, false)));
        assert_eq!(default_swa_pattern("llama"), None);
    }

    #[test]
    fn file_type_numbers_become_llama_cpp_quantization_names() {
        assert_eq!(file_type_name(15), Some("Q4_K_M"));
        assert_eq!(file_type_name(7), Some("Q8_0"));
        assert_eq!(file_type_name(32), Some("BF16"));
        // removed from llama.cpp (Q4_2) and undefined numbers are unknown, not guessed
        assert_eq!(file_type_name(5), None);
        assert_eq!(file_type_name(1024), None);
    }

    #[test]
    fn parameter_count_is_the_sum_of_tensor_elements() {
        let tensor = |dims: Vec<usize>| GgufTensor { name: String::new(), dims, ggml_type: 0, offset: 0, size_bytes: 0 };
        let header = GgufHeader { tensors: vec![tensor(vec![2048, 50304]), tensor(vec![2048]), tensor(vec![4, 3, 2])], ..Default::default() };
        assert_eq!(header.parameter_count(), 2048 * 50304 + 2048 + 24);
        assert_eq!(GgufHeader::default().parameter_count(), 0);
    }

    #[test]
    fn split_siblings_are_the_other_files_of_the_set_in_their_own_spelling() {
        let p = Path::new("/m/UD-IQ2_XXS/Qwen4-35B-A3B-UD-IQ2_XXS-00001-of-00002.gguf");
        assert_eq!(
            GgufProber::split_siblings(p),
            vec![PathBuf::from("/m/UD-IQ2_XXS/Qwen4-35B-A3B-UD-IQ2_XXS-00002-of-00002.gguf")]
        );
        let p3 = Path::new("/m/BF16-00002-of-00003.gguf");
        assert_eq!(
            GgufProber::split_siblings(p3),
            vec![PathBuf::from("/m/BF16-00001-of-00003.gguf"), PathBuf::from("/m/BF16-00003-of-00003.gguf")]
        );
        assert!(GgufProber::split_siblings(Path::new("/m/model-Q4_K_M.gguf")).is_empty());
        assert!(GgufProber::split_siblings(Path::new("/m/model-00001-of-00001.gguf")).is_empty());
    }

    #[test]
    fn test_header_cache_is_immutable_and_refreshes_replaced_or_deleted_files() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = crate::test_fixtures::primary(dir.path());
        let mut first = GgufProber::read_header(&path)?;
        let original_bytes = first.tensors[0].size_bytes;
        first
            .metadata
            .insert("general.architecture".into(), "caller mutation".into());
        assert_eq!(
            GgufProber::read_header(&path)?.metadata["general.architecture"],
            "opaque"
        );
        use std::io::Write;
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)?
            .write_all(&[0])?;
        assert_eq!(
            GgufProber::read_header(&path)?.tensors[0].size_bytes,
            original_bytes + 1
        );
        std::fs::write(&path, b"not a model")?;
        assert!(GgufProber::read_header(&path).is_err());
        std::fs::remove_file(path.clone())?;
        assert!(GgufProber::read_header(&path).is_err());
        Ok(())
    }

    #[test]
    fn test_unretained_vocab_strings_preserve_summary_and_reject_truncation() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("array.gguf");
        let mut bytes = b"GGUF".to_vec();
        bytes.extend(3u32.to_le_bytes());
        bytes.extend(0u64.to_le_bytes());
        bytes.extend(1u64.to_le_bytes());
        let key = "tokenizer.ggml.tokens";
        bytes.extend((key.len() as u64).to_le_bytes());
        bytes.extend(key.as_bytes());
        bytes.extend(9u32.to_le_bytes()); // GGUF array of strings.
        bytes.extend(8u32.to_le_bytes());
        bytes.extend(20u64.to_le_bytes());
        for index in 0..20 {
            let value = if index == 12 { "<|codec_language_english|>".to_owned() } else { format!("token-{index}") };
            bytes.extend((value.len() as u64).to_le_bytes());
            bytes.extend(value.as_bytes());
        }
        std::fs::write(&path, &bytes)?;
        let header = GgufProber::read_header(&path)?;
        assert!(header.metadata[key].contains("len=20"));
        assert_eq!(header.token_count(), Some(20));
        assert!(header.metadata[key].contains("token-9"));
        assert!(!header.metadata[key].contains("token-19"));
        assert_eq!(header.speech_languages, ["english"]);
        assert!(GgufProber::speech_language_token("<|codec_language_|>").is_none());
        assert!(GgufProber::speech_language_token("ordinary text").is_none());
        bytes.pop();
        std::fs::write(&path, bytes)?;
        assert!(GgufProber::read_header(&path).is_err());
        Ok(())
    }
}
