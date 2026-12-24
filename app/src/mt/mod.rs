//! Machine translation with TranslateGemma.

pub mod prompt;
pub mod block;
pub mod hints;

pub use block::{translate_block, translate_block_after, translate_line};
pub use prompt::LangPair;

#[derive(Debug, thiserror::Error)]
pub enum MtError {
    #[error("model load failed: {0}")]
    Load(String),
    #[error("inference failed: {0}")]
    Inference(String),
    #[error("prompt too long: {tokens} tokens, context {ctx}")]
    PromptTooLong { tokens: usize, ctx: usize },
}

/// A text-completion engine. Not `Send`: llama.cpp models live on the thread that loaded them.
pub trait Translator {
    fn complete(&mut self, prompt: &str, max_tokens: u32) -> Result<String, MtError>;
    fn model_id(&self) -> &str;
}
pub mod llama;
