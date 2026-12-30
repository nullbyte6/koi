//! The models that answer and what Ollama says each of the installed ones can do.

use ollama_rs::Ollama;
use ollama_rs::models::{LocalModel, ModelInfo};
use serde_json::Value;

/// Small model that chats, unless the user chose another.
pub const DEFAULT_CONVERSATION_MODEL: &str = "qwen3.5:4b";

/// Large model that reasons and uses the tools, unless the user chose another.
pub const DEFAULT_AGENT_MODEL: &str = "qwen3.5:9b";

/// Capability of a model that can call tools, which both roles need.
const TOOLS_CAPABILITY: &str = "tools";

/// Capability of a model that can reason before answering.
const THINKING_CAPABILITY: &str = "thinking";

/// Names of the two models in use.
#[derive(Clone)]
pub struct Models {
    pub conversation: String,
    pub agent: String,
}

impl Default for Models {
    /// The models of an untouched installation.
    fn default() -> Self {
        Self {
            conversation: DEFAULT_CONVERSATION_MODEL.to_string(),
            agent: DEFAULT_AGENT_MODEL.to_string(),
        }
    }
}

/// Names of the installed models that can call tools, in alphabetical order.
pub async fn installed() -> Result<Vec<String>, String> {
    let local: Vec<LocalModel> = Ollama::default()
        .list_local_models()
        .await
        .map_err(|error: ollama_rs::error::OllamaError| error.to_string())?;
    let mut names: Vec<String> = Vec::new();
    for model in local {
        if has_capability(&model.name, TOOLS_CAPABILITY).await != Some(false) {
            names.push(model.name);
        }
    }
    names.sort();
    Ok(names)
}

/// Largest context window that both models admit, in tokens, or nothing if Ollama does not
/// say for either.
pub async fn context_limit(models: &Models) -> Option<u64> {
    let conversation: Option<u64> = context_length(&models.conversation).await;
    let agent: Option<u64> = context_length(&models.agent).await;
    conversation.into_iter().chain(agent).min()
}

/// Largest context window of the model, which Ollama lists under its architecture.
async fn context_length(model: &str) -> Option<u64> {
    let info: ModelInfo = Ollama::default()
        .show_model_info(model.to_string())
        .await
        .ok()?;
    info.model_info
        .iter()
        .find(|(name, _): &(&String, &Value)| name.ends_with(".context_length"))
        .and_then(|(_, length): (&String, &Value)| length.as_u64())
}

/// Whether the model can reason before answering. It is taken to when Ollama does not say,
/// as the default model can.
pub async fn can_think(model: &str) -> bool {
    has_capability(model, THINKING_CAPABILITY).await != Some(false)
}

/// Whether Ollama lists the capability for the model, or nothing if it cannot tell.
async fn has_capability(model: &str, capability: &str) -> Option<bool> {
    let info: ModelInfo = Ollama::default()
        .show_model_info(model.to_string())
        .await
        .ok()?;
    (!info.capabilities.is_empty()).then(|| {
        info.capabilities
            .iter()
            .any(|listed: &String| listed == capability)
    })
}
