use crate::ffi::{llama_cpp, sampler as checked};
use cluaiz_models::types::StructuralDNA;
use tracing::info;

/// One token the way llama.cpp's `common_sampler_sample` picks it: the chain picks, the grammar
/// checks only that token, and only when it rejects it does the grammar go over the whole
/// vocabulary before the chain picks again. A grammar first in the chain would go over every
/// token of the vocabulary for every token generated (262k for Gemma 4: half the speed). The
/// token is then accepted by the grammar and the chain (`common_sampler_accept`). An error of
/// llama.cpp on the way ends this answer only (`crate::ffi::sampler`).
///
/// # Safety
/// `chain` and `grammar` (null = none) are live samplers of this generation thread; `ctx` holds
/// the logits of the last decoded token.
pub unsafe fn sample_token(chain: *mut std::ffi::c_void, grammar: *mut std::ffi::c_void, ctx: *mut std::ffi::c_void, n_vocab: i32) -> anyhow::Result<i32> {
    sample_token_at(chain, grammar, ctx, n_vocab, -1)
}

/// `sample_token` over the logits of batch row `idx` (-1 = the last): MTP checks each guess at its own row
///
/// # Safety
/// As `sample_token`; row `idx` of the last decode has logits.
pub unsafe fn sample_token_at(chain: *mut std::ffi::c_void, grammar: *mut std::ffi::c_void, ctx: *mut std::ffi::c_void, n_vocab: i32, idx: i32) -> anyhow::Result<i32> {
    // No grammar of its own: llama.cpp's own sampling, unchanged
    if grammar.is_null() {
        return checked::sample(chain, ctx, idx);
    }
    let logits = llama_cpp::llama_get_logits_ith(ctx, idx);
    if logits.is_null() {
        return checked::sample(chain, ctx, idx);
    }
    match sample_logits(chain, grammar, std::slice::from_raw_parts(logits, n_vocab.max(0) as usize))? {
        Some(id) => Ok(id),
        None => checked::sample(chain, ctx, idx),
    }
}

/// One token from `logits` under `grammar`, accepted by both; None when the chain picked nothing
///
/// # Safety
/// As `sample_token`; `logits` holds one value per token of the vocabulary.
pub(super) unsafe fn sample_logits(chain: *mut std::ffi::c_void, grammar: *mut std::ffi::c_void, logits: &[f32]) -> anyhow::Result<Option<i32>> {
    // The picked token and its logit after the samplers (-inf: every token was refused)
    let pick = |with_grammar: bool| -> anyhow::Result<Option<(i32, f32)>> {
        let mut data: Vec<llama_cpp::LlamaTokenData> =
            logits.iter().enumerate().map(|(id, &logit)| llama_cpp::LlamaTokenData { id: id as i32, logit, p: 0.0 }).collect();
        let mut cur = llama_cpp::LlamaTokenDataArray { data: data.as_mut_ptr(), size: data.len(), selected: -1, sorted: false };
        if with_grammar {
            checked::apply(grammar, &mut cur)?;
        }
        checked::apply(chain, &mut cur)?;
        if cur.selected < 0 || cur.selected as usize >= cur.size {
            return Ok(None);
        }
        let token = &*cur.data.add(cur.selected as usize);
        Ok(Some((token.id, token.logit)))
    };
    let Some((mut id, _)) = pick(false)? else { return Ok(None) };
    let mut single = llama_cpp::LlamaTokenData { id, logit: 1.0, p: 0.0 };
    let mut one = llama_cpp::LlamaTokenDataArray { data: &mut single, size: 1, selected: -1, sorted: false };
    checked::apply(grammar, &mut one)?;
    if (*one.data).logit == f32::NEG_INFINITY {
        // Resampling: the grammar over every candidate, then the chain
        let Some((token, logit)) = pick(true)? else { return Ok(None) };
        // The chain allows only tokens the grammar refuses. Whatever was picked is not an answer, and
        // llama.cpp aborts the process when the grammar is given an end token it refused
        if logit == f32::NEG_INFINITY {
            anyhow::bail!("The answer was stopped: no token fits both its grammar and its samplers");
        }
        id = token;
    }
    checked::accept(grammar, id)?;
    checked::accept(chain, id)?;
    Ok(Some(id))
}

/// 🎲 Builds a dynamic sampler chain based on model DNA (handles BitNet 1-bit logic natively).
pub unsafe fn build_sampler_chain(
    dna: &StructuralDNA,
    tokens: &[i32],
    req_samplers: Option<&serde_json::Value>,
    logit_bias: &[(i32, f32)],
    n_vocab: i32,
    grammar: *mut std::ffi::c_void,
) -> anyhow::Result<*mut std::ffi::c_void> {
    let sparams = llama_cpp::LlamaSamplerChainParams { no_perf: true };
    let sampler_chain = llama_cpp::llama_sampler_chain_init(sparams);
    
    if sampler_chain.is_null() {
        if !grammar.is_null() {
            llama_cpp::llama_sampler_free(grammar);
        }
        return Err(anyhow::anyhow!("💀 Failed to initialize sampler chain"));
    }
    // A tool-call grammar (null = none) masks the candidates first; the chain owns it from here
    if !grammar.is_null() {
        llama_cpp::llama_sampler_chain_add(sampler_chain, grammar);
    }
    // OpenAI `logit_bias`: before the penalties and every cut, where llama.cpp's
    // `common_sampler_init` puts it (common/sampling.cpp:330-343, ahead of its sampler list).
    // Ids outside the vocabulary are dropped, as llama-server does (tools/server/server-schema.cpp:433);
    // the API refuses them earlier with a 400
    let biases: Vec<llama_cpp::LlamaLogitBias> = logit_bias
        .iter()
        .filter(|(token, _)| (0..n_vocab).contains(token))
        .map(|&(token, bias)| llama_cpp::LlamaLogitBias { token, bias })
        .collect();
    if !biases.is_empty() {
        llama_cpp::llama_sampler_chain_add(
            sampler_chain,
            llama_cpp::llama_sampler_init_logit_bias(n_vocab, biases.len() as i32, biases.as_ptr()),
        );
        info!("🎲 [Native-Llama] Logit bias on {} token(s)", biases.len());
    }

    // Order: chat request value -> user default (settings) -> model DNA -> llama.cpp default
    let user = cluaiz_core::Settings::current().samplers;
    let req_f32 = |k: &str| req_samplers.and_then(|s| s.get(k)).and_then(|v| v.as_f64()).map(|v| v as f32);
    let req_temp = req_f32("temp").or(user.temp);
    let req_top_p = req_f32("top_p").or(user.top_p);
    let req_top_k = req_samplers.and_then(|s| s.get("top_k")).and_then(|v| v.as_i64()).map(|k| k as i32).or(user.top_k);
    let req_min_p = req_f32("min_p").or(user.min_p);
    let req_presence_penalty = req_f32("presence_penalty").or(user.presence_penalty).unwrap_or(0.0);
    let req_frequency_penalty = req_f32("frequency_penalty").or(user.frequency_penalty).unwrap_or(0.0);
    let req_repeat_penalty = req_f32("repeat_penalty").or(user.repeat_penalty);
    let req_seed = req_samplers.and_then(|s| s.get("seed")).and_then(|v| v.as_u64()).map(|s| s as u32).or(user.seed);

    if !dna.signature.is_bitnet {
        let temp = req_temp
            .or_else(|| dna.inference_params.get("temperature").and_then(|t: &String| t.parse::<f32>().ok()))
            .unwrap_or(0.8); // llama.cpp default
        let top_p = req_top_p
            .or_else(|| dna.inference_params.get("top_p").and_then(|p: &String| p.parse::<f32>().ok()))
            .unwrap_or(0.95);
        let top_k = req_top_k
            .or_else(|| dna.inference_params.get("top_k").and_then(|k: &String| k.parse::<i32>().ok()))
            .unwrap_or(40);
        let min_p = req_min_p
            .or_else(|| dna.inference_params.get("min_p").and_then(|mp: &String| mp.parse::<f32>().ok()))
            .unwrap_or(0.05);
        let repeat_last_n = dna.inference_params.get("repeat_last_n").and_then(|n: &String| n.parse::<i32>().ok()).unwrap_or(64);
        let repeat_penalty = req_repeat_penalty
            .or_else(|| dna.inference_params.get("repeat_penalty").and_then(|p: &String| p.parse::<f32>().ok()))
            .unwrap_or(1.0); // llama.cpp default (1.0 = off)
        
        llama_cpp::llama_sampler_chain_add(
            sampler_chain,
            llama_cpp::llama_sampler_init_penalties(
                n_vocab,
                repeat_last_n,
                repeat_penalty,
                req_frequency_penalty,
                req_presence_penalty,
            )
        );

        if temp <= 0.0 {
            llama_cpp::llama_sampler_chain_add(sampler_chain, llama_cpp::llama_sampler_init_greedy());
            info!("🎲 [Native-Llama] Temperature is zero ({:.2}): Forcing Greedy Sampler.", temp);
        } else {
            if top_k > 0 {
                llama_cpp::llama_sampler_chain_add(sampler_chain, llama_cpp::llama_sampler_init_top_k(top_k));
            }
            llama_cpp::llama_sampler_chain_add(sampler_chain, llama_cpp::llama_sampler_init_top_p(top_p, 1));
            if min_p > 0.0 {
                llama_cpp::llama_sampler_chain_add(sampler_chain, llama_cpp::llama_sampler_init_min_p(min_p, 1));
            }
            llama_cpp::llama_sampler_chain_add(sampler_chain, llama_cpp::llama_sampler_init_temp(temp));
            let seed = req_seed.unwrap_or_else(|| {
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(1234)
            });
            llama_cpp::llama_sampler_chain_add(sampler_chain, llama_cpp::llama_sampler_init_dist(seed));
            info!("🎲 [Native-Llama] Dynamic Sampler Chain (Penalties -> Top-K({}) -> Top-P({}) -> Min-P({}) -> Temp({}) -> Dist): seed={}", top_k, top_p, min_p, temp, seed);
        }
    } else {
        let repeat_last_n = dna.inference_params.get("repeat_last_n").and_then(|n: &String| n.parse::<i32>().ok()).unwrap_or(64);
        let repeat_penalty = req_repeat_penalty
            .or_else(|| dna.inference_params.get("repeat_penalty").and_then(|p: &String| p.parse::<f32>().ok()))
            .unwrap_or(1.1);
        
        llama_cpp::llama_sampler_chain_add(
            sampler_chain,
            llama_cpp::llama_sampler_init_penalties(
                n_vocab,
                repeat_last_n,
                repeat_penalty,
                0.0,
                req_presence_penalty,
            )
        );

        llama_cpp::llama_sampler_chain_add(sampler_chain, llama_cpp::llama_sampler_init_greedy());
        info!("🎲 [Native-Llama] 1-Bit Model Detected: Forcing Greedy-Only Sampler with Repetition Penalty.");
    }

    for &token in tokens {
        llama_cpp::llama_sampler_accept(sampler_chain, token);
    }

    Ok(sampler_chain)
}
