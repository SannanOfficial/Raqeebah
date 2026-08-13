use model2vec_rs::model::StaticModel;
use std::fmt;
use std::path::Path;

/// Static distilled embeddings, computed in this process.
///
/// Model2Vec is a token lookup followed by pooling — there is no neural forward
/// pass — which is what makes embedding every log line affordable at all. It
/// costs quality against a full transformer, and that trade is recorded in the
/// README rather than hidden here.
///
/// Loaded from a local directory only. The `local-only` feature compiles out
/// `hf-hub` entirely, so a self-hosted server never reaches the network to make
/// this work, at build time or at run time.
pub struct Embedder {
    model: StaticModel,
    dimensions: usize,
}

#[derive(Debug)]
pub enum EmbedderError {
    Missing(String),
    Load(String),
    /// The model produced no dimensions, which would make every stored vector
    /// meaningless. Better to refuse than to fill a table with empty rows.
    Degenerate,
}

impl fmt::Display for EmbedderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EmbedderError::Missing(path) => write!(
                f,
                "no embedding model at {path}. It needs config.json, tokenizer.json \
                 and model.safetensors — see the similarity search section of the README"
            ),
            EmbedderError::Load(e) => write!(f, "could not load the embedding model: {e}"),
            EmbedderError::Degenerate => {
                write!(f, "the embedding model produced a zero-width vector")
            }
        }
    }
}

impl std::error::Error for EmbedderError {}

impl Embedder {
    pub fn load(path: &Path) -> Result<Self, EmbedderError> {
        if !path.is_dir() {
            return Err(EmbedderError::Missing(path.display().to_string()));
        }

        // `normalize: None` keeps whatever the model's own config asks for.
        // potion models set `normalize: true`, which is what makes cosine
        // distance and inner product agree.
        let model = StaticModel::from_pretrained(path, None, None, None)
            .map_err(|e| EmbedderError::Load(e.to_string()))?;

        // The crate exposes no dimension accessor and its fields are private,
        // so the width is measured rather than declared. That is the more
        // honest number regardless: it is what will actually be stored.
        let dimensions = model.encode_single("dimension probe").len();
        if dimensions == 0 {
            return Err(EmbedderError::Degenerate);
        }

        tracing::info!(
            path = %path.display(),
            dimensions,
            "embedding model loaded"
        );

        Ok(Embedder { model, dimensions })
    }

    pub fn dimensions(&self) -> usize {
        self.dimensions
    }

    /// Embeds a batch.
    ///
    /// CPU-bound and synchronous, so callers must run it inside
    /// `spawn_blocking` rather than on a runtime worker thread.
    pub fn embed(&self, texts: &[String]) -> Vec<Vec<f32>> {
        self.model.encode(texts)
    }
}

impl fmt::Debug for Embedder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Embedder")
            .field("dimensions", &self.dimensions)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The dev model lives outside the crate and is not committed, so these
    /// skip when it is absent rather than failing on a fresh checkout.
    fn model_path() -> Option<std::path::PathBuf> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .map(|root| root.join("models/potion-base-8M"))?;

        path.is_dir().then_some(path)
    }

    #[test]
    fn a_missing_directory_is_named_in_the_error() {
        let err = Embedder::load(Path::new("/nonexistent/model")).unwrap_err();
        let rendered = err.to_string();
        assert!(rendered.contains("/nonexistent/model"));
        // The message has to say what a model directory even is, since the
        // most likely reader is someone switching the feature on for the
        // first time.
        assert!(rendered.contains("model.safetensors"));
    }

    #[test]
    fn the_model_loads_and_reports_a_stable_width() {
        let Some(path) = model_path() else { return };
        let embedder = Embedder::load(&path).expect("the dev model should load");

        assert!(embedder.dimensions() > 0);

        let vectors = embedder.embed(&["hello world".to_string()]);
        assert_eq!(vectors.len(), 1);
        assert_eq!(
            vectors[0].len(),
            embedder.dimensions(),
            "every vector must match the declared width, or the column will reject it"
        );
    }

    /// The property the whole feature rests on: related text lands closer
    /// together than unrelated text. If this fails the model is loaded wrong,
    /// however plausible the vectors look.
    #[test]
    fn similar_text_is_closer_than_unrelated_text() {
        let Some(path) = model_path() else { return };
        let embedder = Embedder::load(&path).expect("the dev model should load");

        let vectors = embedder.embed(&[
            "connection refused to postgres".to_string(),
            "could not connect to the postgres database".to_string(),
            "user alice updated her profile picture".to_string(),
        ]);

        let related = cosine(&vectors[0], &vectors[1]);
        let unrelated = cosine(&vectors[0], &vectors[2]);

        assert!(
            related > unrelated,
            "two database errors ({related:.3}) should sit closer than a database \
             error and a profile update ({unrelated:.3})"
        );
    }

    #[test]
    fn embedding_is_deterministic() {
        let Some(path) = model_path() else { return };
        let embedder = Embedder::load(&path).expect("the dev model should load");

        let once = embedder.embed(&["repeatable".to_string()]);
        let twice = embedder.embed(&["repeatable".to_string()]);
        assert_eq!(once, twice);
    }

    fn cosine(a: &[f32], b: &[f32]) -> f32 {
        let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
        let na: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
        let nb: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
        dot / (na * nb)
    }
}
