//! What a refused Hugging Face request means, shared by the tree listing and the file download.

/// Hugging Face answers 401 both for a gated repository and for a name that does not
/// exist (or is private); only `X-Error-Code: GatedRepo` means the license must be accepted.
pub(crate) fn error_code(headers: &reqwest::header::HeaderMap) -> Option<String> {
    headers
        .get("x-error-code")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

/// `token_sent`: Hugging Face also answers 401 without `GatedRepo` for an invalid token.
pub(crate) fn refused_message(
    repo_id: &str,
    status: u16,
    code: Option<String>,
    token_sent: bool,
) -> String {
    if code.as_deref() == Some("GatedRepo") {
        return format!(
            "🔒 [Gated Model Authentication Required]\nRepository '{repo_id}' is gated on Hugging Face.\n1. Accept license terms at: https://huggingface.co/{repo_id}\n2. Set your Hugging Face Token:\n   PowerShell:   $env:HF_TOKEN=\"hf_your_token\"\n   Windows CMD:  set HF_TOKEN=hf_your_token\n   Linux / Mac:  export HF_TOKEN=\"hf_your_token\"\n3. Run the command again."
        );
    }
    let token = if token_sent {
        " The HF_TOKEN that was sent may also be invalid or expired."
    } else {
        ""
    };
    format!(
        "Hugging Face refused '{repo_id}' (HTTP {status}): the repository does not exist, or it is private.{token}\nCheck the name at https://huggingface.co/{repo_id}. For a private repository, set HF_TOKEN to a token of an account that can read it."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_gated_repo_code_asks_for_the_license() {
        // Header values seen on 2026-12-15: meta-llama/Llama-3.1-8B answers 401 with
        // `X-Error-Code: GatedRepo`; the missing Edge0-AI/Audio8_TTS answers 401 with none.
        let gated = refused_message("meta-llama/Llama-3.1-8B", 401, Some("GatedRepo".into()), false);
        assert!(gated.contains("is gated on Hugging Face"), "{gated}");
        let missing = refused_message("Edge0-AI/Audio8_TTS", 401, None, false);
        assert!(!missing.contains("gated"), "{missing}");
        assert!(missing.contains("does not exist, or it is private"), "{missing}");
        assert!(!missing.contains("HF_TOKEN that was sent"), "{missing}");
        let with_token = refused_message("Edge0-AI/Audio8_TTS", 401, None, true);
        assert!(with_token.contains("may also be invalid or expired"), "{with_token}");
        let mut headers = reqwest::header::HeaderMap::new();
        assert_eq!(error_code(&headers), None);
        headers.insert("x-error-code", "GatedRepo".parse().unwrap());
        assert_eq!(error_code(&headers).as_deref(), Some("GatedRepo"));
    }
}
