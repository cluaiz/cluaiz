//! Pooled GGUF text embeddings from the selected model's native context.
use super::{context::SafeBatch, NativeLlama};
use crate::ffi::llama_cpp;
use anyhow::{bail, Context, Result};
use cluaiz_core::{
    contracts::{normalize_embedding, InvalidEmbeddingInput},
    media_limits::MediaLimits,
};

/// One model/context owner. No chat generation or token-logit substitute is used.
pub struct EmbeddingModel {
    llama: NativeLlama,
    dimensions: usize,
    encoder: bool,
}

impl EmbeddingModel {
    /// Takes an embedding-enabled context; pooling stays owned by model metadata.
    pub fn new(llama: NativeLlama) -> Result<Self> {
        // SAFETY: these queries borrow handles owned by llama for the entire call.
        let (pooling, dimensions, encoder, decoder) = unsafe {
            (
                llama_cpp::llama_pooling_type(llama.ctx_ptr),
                llama_cpp::llama_model_n_embd_out(llama.model_ptr),
                llama_cpp::llama_model_has_encoder(llama.model_ptr),
                llama_cpp::llama_model_has_decoder(llama.model_ptr),
            )
        };
        // llama.h: MEAN=1, CLS=2, LAST=3. NONE and RANK are not sentence vectors.
        if !(1..=3).contains(&pooling) || (encoder && decoder) {
            bail!("Selected GGUF does not provide supported sequence embeddings");
        }
        let dimensions = usize::try_from(dimensions).context("Invalid embedding width")?;
        if dimensions == 0 {
            bail!("Embedding width is zero");
        }
        Ok(Self {
            llama,
            dimensions,
            encoder,
        })
    }

    /// The vector of a text of any length: one over the sequence limit is embedded in parts, and
    /// their vectors are averaged by their tokens. Returns the tokens of all parts.
    pub fn embed_long(&mut self, text: &str, limits: MediaLimits) -> Result<(Vec<f32>, usize)> {
        let parts = parts_within(text.trim(), &mut |part| {
            Ok(self.tokens_of(part)?.len() <= self.capacity())
        })?;
        if let [whole] = parts[..] {
            return self.embed(whole, limits);
        }
        let (mut sum, mut tokens) = (vec![0.0; self.dimensions], 0);
        for part in parts {
            let (vector, count) = self.embed(part, limits)?;
            for (total, value) in sum.iter_mut().zip(vector) {
                *total += value * count as f32;
            }
            tokens += count;
        }
        Ok((normalize_embedding(sum)?, tokens))
    }

    /// The most tokens of one sequence
    fn capacity(&self) -> usize {
        self.llama.n_ctx.min(self.llama.n_batch) as usize
    }

    fn tokens_of(&self, text: &str) -> Result<Vec<i32>> {
        // SAFETY: vocabulary belongs to the live owned model; tokenizer returns owned IDs.
        unsafe {
            super::tokenizer::tokenize(
                llama_cpp::llama_model_get_vocab(self.llama.model_ptr),
                text,
                true,
                true,
            )
        }
    }

    /// Executes one whole sequence. Oversize inputs fail instead of being truncated.
    pub fn embed(&mut self, text: &str, limits: MediaLimits) -> Result<(Vec<f32>, usize)> {
        limits.check_input_bytes(u64::try_from(text.len())?)?;
        if text.trim().is_empty() {
            return Err(InvalidEmbeddingInput("Embedding text is empty".into()).into());
        }
        let tokens = self.tokens_of(text)?;
        let capacity = self.capacity();
        if tokens.is_empty() || tokens.len() > capacity {
            return Err(InvalidEmbeddingInput(format!(
                "Embedding input has {} tokens; active sequence limit is {capacity}",
                tokens.len()
            ))
            .into());
        }
        limits.check_decoded_bytes(
            u64::try_from(tokens.len())?
                .checked_mul(4)
                .context("Token size overflow")?,
        )?;
        limits.check_decoded_bytes(
            u64::try_from(self.dimensions)?
                .checked_mul(4)
                .context("Vector size overflow")?,
        )?;
        // SAFETY: native batch factory allocates one sequence; SafeBatch frees it once.
        let mut batch = SafeBatch {
            batch: unsafe { llama_cpp::llama_batch_init(i32::try_from(tokens.len())?, 0, 1) },
        };
        // SAFETY: the batch has capacity for every token and one ID per token. Model/context
        // are exclusively borrowed. Native outputs are copied before another evaluation.
        let vector = unsafe {
            for (index, token) in tokens.iter().enumerate() {
                *batch.batch.token.add(index) = *token;
                *batch.batch.pos.add(index) = i32::try_from(index)?;
                *batch.batch.n_seq_id.add(index) = 1;
                *batch.batch.seq_id.add(index).read() = 0;
                *batch.batch.logits.add(index) = 1;
            }
            batch.batch.n_tokens = i32::try_from(tokens.len())?;
            llama_cpp::llama_memory_clear(llama_cpp::llama_get_memory(self.llama.ctx_ptr), true);
            let result = if self.encoder {
                llama_cpp::llama_encode(self.llama.ctx_ptr, batch.batch)
            } else {
                llama_cpp::llama_decode(self.llama.ctx_ptr, batch.batch)
            };
            if result != 0 {
                bail!("Native embedding evaluation failed ({result})");
            }
            let output = llama_cpp::llama_get_embeddings_seq(self.llama.ctx_ptr, 0);
            if output.is_null() {
                bail!("Native sequence embedding is unavailable");
            }
            std::slice::from_raw_parts(output, self.dimensions).to_vec()
        };
        Ok((normalize_embedding(vector)?, tokens.len()))
    }
}

/// `text` in parts that each fit: one that does not is halved at the last space before its middle
/// (at the middle when it has none), and its halves again
fn parts_within<'a>(
    text: &'a str,
    fits: &mut impl FnMut(&str) -> Result<bool>,
) -> Result<Vec<&'a str>> {
    if fits(text)? {
        return Ok(vec![text]);
    }
    let middle = text.floor_char_boundary(text.len() / 2);
    let at = text[..middle]
        .rfind(char::is_whitespace)
        .unwrap_or(middle);
    let (first, second) = (text[..at].trim(), text[at..].trim());
    if first.is_empty() || second.is_empty() {
        return Err(InvalidEmbeddingInput(
            "Embedding text cannot be split to fit the active sequence limit".into(),
        )
        .into());
    }
    let mut parts = parts_within(first, fits)?;
    parts.extend(parts_within(second, fits)?);
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_is_split_at_spaces_and_loses_no_word() -> Result<()> {
        let text = (0..652).map(|n| format!("w{n}")).collect::<Vec<_>>().join(" ");
        let words = |t: &str| t.split_whitespace().count();
        let parts = parts_within(&text, &mut |t| Ok(words(t) <= 512))?;
        assert_eq!(parts.len(), 2);
        assert_eq!(parts.join(" "), text);
        assert_eq!(parts_within("short", &mut |t| Ok(words(t) <= 512))?, ["short"]);
        Ok(())
    }

    #[test]
    fn a_long_text_without_spaces_is_split_between_letters() -> Result<()> {
        let text = "\u{0928}\u{092e}".repeat(50);
        let parts = parts_within(&text, &mut |t| Ok(t.chars().count() <= 30))?;
        assert!(parts.iter().all(|p| p.chars().count() <= 30));
        assert_eq!(parts.concat(), text);
        Ok(())
    }

    #[test]
    fn a_text_that_never_fits_is_refused() {
        let error = parts_within("ab cd", &mut |_| Ok(false)).unwrap_err();
        assert!(error.is::<InvalidEmbeddingInput>());
    }
}
