//! The embedding runtime's shapes, as the engine defines them (`Sources/DigUpKit/Worker.swift`).
//!
//! `WorkerInfo` goes into index fingerprints, so its strings are part of the contract: vectors
//! from a different model, revision, runtime or precision must never share an index. `Embedding`
//! carries a vector *or* why the file got none — one unreadable file must not sink its neighbours.

/// What every embedder reports (`WorkerInfo`, Worker.swift:4-26). `runtime` names the vector
/// pipeline version, so a llama.cpp update that keeps the vectors keeps the index.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkerInfo {
    pub model: String,
    pub revision: String,
    pub runtime: String,
    pub dtype: String,
    pub dim: usize,
    pub text_only: bool,
    pub load_seconds: Option<f64>,
}

impl WorkerInfo {
    /// `vectorSource`: written into `meta`, so an index never mixes vectors from two pipelines.
    pub fn vector_source(&self) -> String {
        let revision: String = self.revision.chars().take(7).collect();
        format!("{}@{revision} {} {}", self.model, self.runtime, self.dtype)
    }
}

/// `LlamaEmbedder.vectorVersion`: what this pipeline's vectors are (the model files, llama.cpp,
/// the resizing, the prompts). Indexes record this, not the llama.cpp build, so an update that
/// leaves the vectors alone keeps them (b11461 made version 1). Lives in the ungated `worker`
/// module (the review's §1.3): the CLI's status lines quote it on BOTH build kinds — a
/// degraded build still reports the schema its store carries.
pub const VECTOR_VERSION: i32 = 1;

/// One file's vector, or why it has none (`Embedding`, Worker.swift:95-103). The error text is
/// capped at 300 characters by the engine, and goes into the file's `detail`.
#[derive(Debug, Clone, PartialEq)]
pub struct Embedding {
    pub vector: Option<Vec<f32>>,
    pub error: Option<String>,
}

impl Embedding {
    pub fn made(vector: Vec<f32>) -> Self {
        Self {
            vector: Some(vector),
            error: None,
        }
    }

    pub fn failed(error: impl Into<String>) -> Self {
        Self {
            vector: None,
            error: Some(error.into()),
        }
    }
}

/// The four calls every embedding runtime answers (the `Embedder` protocol, Worker.swift:31-38):
/// the model in this process (llama.cpp), or a JSON-lines worker process (Phase 3+).
///
/// One thread at a time, as in the engine: llama.cpp's context is not re-entrant.
pub trait Embedder {
    fn info(&self) -> &WorkerInfo;
    fn embed_texts(&self, texts: &[String]) -> crate::Result<Vec<Vec<f32>>>;
    fn embed_images(&self, paths: &[String], budget: i32) -> crate::Result<Vec<Embedding>>;
    fn embed_audio(&self, paths: &[String]) -> crate::Result<Vec<Embedding>>;
    /// Frees the model (about 1 GB, or 0.25 GB text-only). Safe to call twice.
    fn close(&mut self);
}

/// The embedder this build can start: the vendored llama.cpp's, when `Vendor/llama` is
/// there; otherwise the honest refusal (build.rs's `cfg(llama_unavailable)`). The daemons
/// answer the same wire shapes either way — `ready:false`, the `encoder unavailable`
/// event — with the refusal's text riding the same error fields, so a vendor-less clone
/// builds and says why it cannot embed (build.rs:5-7's promise).
pub fn new_embedder(
    models: &crate::models::LlamaModels,
    text_only: bool,
    context_tokens: Option<usize>,
    log: Option<&std::path::Path>,
) -> crate::Result<Box<dyn Embedder>> {
    #[cfg(not(llama_unavailable))]
    {
        Ok(Box::new(crate::embedder::LlamaEmbedder::new(
            models,
            text_only,
            context_tokens,
            log,
        )?))
    }
    #[cfg(llama_unavailable)]
    {
        let _ = (models, text_only, context_tokens, log);
        Err(crate::Error::Llama(
            "llama.cpp is not vendored (scripts/build-llama.sh)".into(),
        ))
    }
}
