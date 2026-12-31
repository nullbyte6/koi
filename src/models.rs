//! The models that answer and what Ollama says each of the installed ones can do.

use std::collections::HashMap;

use ollama_rs::Ollama;
use ollama_rs::models::pull::{PullModelStatus, PullModelStatusStream};
use ollama_rs::models::{LocalModel, ModelInfo};
use serde_json::Value;
use tokio_stream::StreamExt;

/// Small model that chats, unless the user chose another.
pub const DEFAULT_CONVERSATION_MODEL: &str = "qwen3.5:4b";

/// Large model that reasons and uses the tools, unless the user chose another.
pub const DEFAULT_AGENT_MODEL: &str = "qwen3.5:9b";

/// Capability of a model that can call tools, which both roles need.
const TOOLS_CAPABILITY: &str = "tools";

/// Capability of a model that can reason before answering.
const THINKING_CAPABILITY: &str = "thinking";

/// Models with tools offered on the first start, with their download sizes in bytes,
/// from the smallest one.
pub const CATALOG: [(&str, u64); 9] = [
    ("granite4:3b", 2_099_520_968),
    ("qwen3.5:2b", 2_683_396_637),
    (DEFAULT_CONVERSATION_MODEL, 3_324_173_757),
    ("qwen3:8b", 5_225_387_677),
    ("ministral-3:8b", 6_022_236_102),
    (DEFAULT_AGENT_MODEL, 6_550_825_373),
    ("gemma4:e4b", 6_583_656_264),
    ("gpt-oss:20b", 13_793_441_427),
    ("qwen3.5:27b", 17_478_556_413),
];

/// Downloads the models one after another through Ollama and reports the model in turn
/// with the bytes downloaded among all of them.
pub async fn pull(names: &[String], mut report: impl FnMut(&str, u64)) -> Result<(), String> {
    let describe = |error: ollama_rs::error::OllamaError| error.to_string();
    let mut layers: HashMap<String, u64> = HashMap::new();
    for name in names {
        let mut stream: PullModelStatusStream = Ollama::default()
            .pull_model_stream(name.clone(), false)
            .await
            .map_err(describe)?;
        let mut finished: bool = false;
        while let Some(status) = stream.next().await {
            let status: PullModelStatus = status.map_err(describe)?;
            finished = status.message == "success";
            if let (Some(layer), Some(completed)) = (status.digest, status.completed) {
                layers.insert(layer, completed);
                report(name, layers.values().sum());
            }
        }
        if !finished {
            return Err(format!("{name}: the download did not finish"));
        }
    }
    Ok(())
}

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
