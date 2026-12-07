//! LLM streaming + secret storage subsystem.
//!
//! - `stream_chat` (in `commands`) is the single command surface the
//!   frontend uses to drive both the Pluely-hosted path and arbitrary
//!   custom provider templates. Streaming is over a Tauri `Channel<T>`.
//! - `transcribe` is the STT counterpart (`stt::transcribe`), same routing.
//! - `stream_chat` cancellation is an outer `tokio::select!` against an
//!   `oneshot::Receiver` whose `Sender` lives in `LlmState` keyed by
//!   `request_id`; dropping the stream future cancels it. Duplicate
//!   in-flight ids are rejected; cancel is idempotent.
//! - Which provider answers is resolved from the settings store per call
//!   (`provider::resolve`); the renderer never sends one.
//! - Custom-provider secrets (API keys etc.) live in the OS keychain via
//!   `secrets.rs`; everything else about a provider is a setting.

mod claude_account;
pub mod commands;
pub mod pluely;
pub mod provider;
pub mod secrets;
pub mod state;
pub mod stream;
pub mod stt;

pub use state::LlmState;

use serde::Serialize;

/// Event payload sent over the per-request `Channel<StreamEvent>`.
/// Zero or more `Chunk`s, terminated by `Done`; failures are the command's `Err`.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum StreamEvent {
    Chunk {
        delta: String,
    },
    Done {
        full_response: String,
        request_id: String,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    #[error(transparent)]
    Reqwest(reqwest::Error),
    #[error("keychain: {0}")]
    Keychain(#[from] keyring::Error),
    #[error(transparent)]
    Db(#[from] crate::db::DbError),
    #[error("missing variable: {0}")]
    MissingVariable(String),
    #[error("invalid curl: {0}")]
    InvalidCurl(&'static str),
    #[error("pluely config: {0}")]
    PluelyConfig(String),
    #[error("provider api {status}: {body}")]
    ProviderApi { status: u16, body: String },
    #[error("curl parse: {0}")]
    CurlParse(String),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("channel: {0}")]
    Channel(String),
    #[error("text attachment {0}: {1}")]
    TextAttachment(String, String),
    #[error("provider template has no {{{{{0}}}}} slot — add one to the curl template to enable this attachment type")]
    UnsupportedAttachment(&'static str),
    #[error("pluely stt: {0}")]
    PluelyStt(String),
    #[error("stt response: {0}")]
    SttResponse(String),
    #[error("request id already in flight: {0}")]
    DuplicateRequestId(String),
    #[error("cancelled")]
    Cancelled,
    #[error("no {} provider selected", match .0 { secrets::ProviderKind::Ai => "AI", secrets::ProviderKind::Stt => "STT" })]
    NoProvider(secrets::ProviderKind),
    #[error("claude account: {0}")]
    ClaudeAccount(String),
    #[error("provider {0} cannot take screenshots: it needs an Anthropic Messages template (…/v1/messages) with an {{{{IMAGE}}}} slot")]
    ToolsUnsupported(String),
    #[error("the model kept calling tools after {0} rounds")]
    ToolLoop(usize),
    #[error("provider protocol: {0}")]
    Protocol(String),
}

/// Provider error bodies kept in errors and logs.
pub(crate) const BODY_CLIP: usize = 2000;

impl From<reqwest::Error> for LlmError {
    fn from(e: reqwest::Error) -> Self {
        Self::Reqwest(e.without_url()) // the substituted url can carry a `?key=` secret
    }
}

impl serde::Serialize for LlmError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}
