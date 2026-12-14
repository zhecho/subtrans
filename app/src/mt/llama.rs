//! TranslateGemma inside the process via llama.cpp (Metal).

use super::{MtError, Translator};
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::sampling::LlamaSampler;
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::OnceLock;

const N_CTX: u32 = 4096;
/// Offload every layer to the GPU.
const GPU_LAYERS: u32 = 999;

static BACKEND: OnceLock<LlamaBackend> = OnceLock::new();

fn backend() -> Result<&'static LlamaBackend, MtError> {
    if let Some(b) = BACKEND.get() {
        return Ok(b);
    }
    // llama.cpp's own logging prints thousands of lines per model load; keep it quiet unless
    // SUBTRANS_LLAMA_LOG is set.
    let verbose = std::env::var_os("SUBTRANS_LLAMA_LOG").is_some();
    llama_cpp_2::send_logs_to_tracing(llama_cpp_2::LogOptions::default().with_logs_enabled(verbose));
    let b = LlamaBackend::init().map_err(|e| MtError::Load(e.to_string()))?;
    Ok(BACKEND.get_or_init(|| b))
}

type Ctx<'a> = LlamaContext<'a>;

self_cell::self_cell!(
    /// The context borrows the model; both live and die together.
    struct ModelAndCtx {
        owner: LlamaModel,
        #[not_covariant]
        dependent: Ctx,
    }
);

pub struct LlamaTranslator {
    inner: ModelAndCtx,
    model_id: String,
}

impl LlamaTranslator {
    pub fn load(path: &Path, model_id: &str) -> Result<Self, MtError> {
        let backend = backend()?;
        let params = LlamaModelParams::default().with_n_gpu_layers(GPU_LAYERS);
        let model =
            LlamaModel::load_from_file(backend, path, &params).map_err(|e| MtError::Load(e.to_string()))?;
        // Flash attention stays on llama.cpp's default (auto), which enables it on Metal.
        let inner = ModelAndCtx::try_new(model, |m| {
            let ctx_params = LlamaContextParams::default()
                .with_n_ctx(NonZeroU32::new(N_CTX))
                .with_n_batch(N_CTX);
            m.new_context(backend, ctx_params).map_err(|e| MtError::Load(e.to_string()))
        })?;
        Ok(Self { inner, model_id: model_id.to_string() })
    }
}

impl Translator for LlamaTranslator {
    fn complete(&mut self, prompt: &str, max_tokens: u32) -> Result<String, MtError> {
        self.inner.with_dependent_mut(|model, ctx| {
            let vocab = model.vocab();
            // add_special adds BOS; parse_special turns `<start_of_turn>` etc. into control tokens.
            let tokens = vocab.tokenize(prompt.as_bytes(), true, true);
            let budget = tokens.len() + max_tokens as usize;
            if budget > N_CTX as usize {
                return Err(MtError::PromptTooLong { tokens: tokens.len(), ctx: N_CTX as usize });
            }
            ctx.clear_kv_cache();
            let inference = |e: &dyn std::fmt::Display| MtError::Inference(e.to_string());

            let mut batch = LlamaBatch::new(tokens.len().max(1), 1);
            let last = tokens.len() - 1;
            for (i, t) in tokens.iter().enumerate() {
                batch.add(*t, i as i32, &[0], i == last).map_err(|e| inference(&e))?;
            }
            ctx.decode(&mut batch).map_err(|e| inference(&e))?;

            let mut sampler = LlamaSampler::greedy();
            let mut out: Vec<u8> = Vec::new();
            let mut pos = tokens.len() as i32;
            for _ in 0..max_tokens {
                let token = sampler.sample(ctx, batch.n_tokens() - 1);
                if vocab.is_eog(token) {
                    break;
                }
                out.extend(vocab.token_to_piece(token, false, None));
                batch.clear();
                batch.add(token, pos, &[0], true).map_err(|e| inference(&e))?;
                pos += 1;
                ctx.decode(&mut batch).map_err(|e| inference(&e))?;
            }
            let text = String::from_utf8_lossy(&out);
            Ok(text.split("<end_of_turn>").next().unwrap_or("").trim().to_string())
        })
    }

    fn model_id(&self) -> &str {
        &self.model_id
    }
}
