//! Tauri command surface for the LLM subsystem.
//!
//! `stream_chat` is the renderer's streaming entrypoint; it and the system-audio
//! capture task both go through `complete`. Cancellation of `stream_chat` is
//! per-request via the `cancel_chat` command and the `LlmState` cancel registry.

use crate::db::schema::AttachedFile;
use crate::llm::provider::Route;
use crate::llm::{pluely, provider, secrets::ProviderKind, LlmError, LlmState, StreamEvent};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use crate::screenshots::{ScreenshotState, Screenshots};
use tauri::{AppHandle, Manager, State};

pub struct Chat {
    pub message: String,
    pub history: Vec<provider::HistoryMessage>,
    pub attached_files: Vec<AttachedFile>,
}

/// A turn of the current conversation: its history is the session's, and the answer is recorded there.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamChatRequest {
    message: String,
    attached_files: Vec<AttachedFile>,
    request_id: String,
}

/// Routes to the Pluely-hosted or the selected custom provider. Text attachments are inlined into the message
/// so both paths see them uniformly; only images and PDFs survive as structured attachments.
#[tracing::instrument(skip_all, fields(
    provider = tracing::field::Empty,
    history = chat.history.len(),
    attachments = chat.attached_files.len(),
))]
pub(crate) async fn complete(
    app: &AppHandle,
    llm: &LlmState,
    mut chat: Chat,
    asker: crate::prompt::Asker,
    on_delta: &mut impl FnMut(String) -> Result<(), LlmError>,
) -> Result<String, LlmError> {
    let settings = crate::settings::get(app);
    let route = provider::resolve(&settings, ProviderKind::Ai)?;
    tracing::Span::current().record("provider", route.id());
    let system_prompt = crate::prompt::system(&settings, asker);
    let (binary, text): (Vec<_>, Vec<_>) = chat
        .attached_files
        .drain(..)
        .partition(|f| f.mime.starts_with("image/") || f.mime == "application/pdf");
    chat.attached_files = binary;
    for f in &text {
        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&f.base64)
            .map_err(|e| LlmError::TextAttachment(f.name.clone(), e.to_string()))?;
        let content = String::from_utf8(bytes)
            .map_err(|_| LlmError::TextAttachment(f.name.clone(), "not valid UTF-8".into()))?;
        chat.message = format!(
            "{}\n\n--- attached file: {} ---\n{}",
            chat.message, f.name, content
        );
    }
    let screenshots = match app.state::<ScreenshotState>().get() {
        Screenshots::Off { .. } => false,
        Screenshots::On { monitor, shot } => {
            provider::check_screenshot_provider(&route)?;
            if let Some(shot) = shot {
                chat.message = format!("{}\n\n{}", chat.message, shot.caption(&monitor));
                chat.attached_files.push(AttachedFile {
                    id: "screenshot".into(),
                    name: "screenshot.png".into(),
                    mime: "image/png".into(),
                    size: base64::decoded_len_estimate(shot.png_b64.len()) as u64,
                    base64: shot.png_b64,
                });
            }
            true
        }
    };
    tracing::debug!(screenshots, "screenshots");
    let started = std::time::Instant::now();
    let res = match &route {
        Route::Pluely => pluely::stream_pluely(app, &llm.http, chat, &system_prompt, on_delta).await,
        Route::Custom(p) => {
            provider::stream_custom(&llm.http, &llm.secrets, p, chat, &system_prompt, screenshots.then_some(app), on_delta).await
        }
    };
    let ms = started.elapsed().as_millis();
    match &res {
        Ok(full) => tracing::info!(ms, chars = full.len(), "llm ok"),
        Err(e) => tracing::error!(ms, error = e as &dyn std::error::Error, "llm failed"),
    }
    res
}

#[tauri::command]
#[tracing::instrument(skip_all, fields(request_id = %request.request_id), err)]
pub async fn stream_chat(
    app: AppHandle,
    state: State<'_, LlmState>,
    request: StreamChatRequest,
    channel: Channel<StreamEvent>,
) -> Result<String, String> {
    let StreamChatRequest { message, attached_files, request_id } = request;
    let (asked, history) = app.state::<crate::conversation::SessionState>().ask();
    let chat = Chat { message: message.clone(), history, attached_files: attached_files.clone() };
    let mut reg = state
        .cancels
        .register(request_id.clone())
        .map_err(|e| e.to_string())?;

    let mut on_delta = |delta| {
        channel
            .send(StreamEvent::Chunk { delta })
            .map_err(|e| LlmError::Channel(e.to_string()))
    };
    let result = tokio::select! {
        biased;
        _ = &mut reg.rx => Err(LlmError::Cancelled),
        r = complete(&app, &state, chat, crate::prompt::Asker::Chat, &mut on_delta) => r,
    };
    drop(reg);

    let full_response = match result {
        Ok(full) => {
            let turn = crate::db::queries::NewTurn { user: message, attached_files, assistant: full.clone() };
            crate::conversation::record(&app, asked, turn).await?;
            full
        }
        Err(LlmError::Cancelled) => {
            tracing::info!("cancelled");
            String::new()
        }
        Err(e) => return Err(e.to_string()),
    };
    channel
        .send(StreamEvent::Done {
            full_response,
            request_id: request_id.clone(),
        })
        .map_err(|e| e.to_string())?;
    Ok(request_id)
}

#[tauri::command]
pub fn check_screenshot_provider(app: AppHandle) -> Result<(), String> {
    provider::resolve(&crate::settings::get(&app), ProviderKind::Ai)
        .and_then(|route| provider::check_screenshot_provider(&route))
        .map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct Template {
    method: String,
    url: String,
    variables: Vec<String>,
}

/// What the settings form shows of a curl template.
#[tauri::command]
pub fn provider_template(curl: String) -> Result<Template, String> {
    let parsed = provider::parse_curl(&curl).map_err(|e| e.to_string())?;
    Ok(Template { method: parsed.method, url: parsed.url, variables: provider::extract_variables(&curl) })
}

#[tauri::command]
pub fn cancel_chat(state: State<'_, LlmState>, request_id: String) {
    state.cancels.cancel(&request_id)
}

#[tauri::command]
#[tracing::instrument(skip_all, fields(kind = ?kind, provider = %provider_id, name = %name), err)]
pub async fn set_provider_secret(
    state: State<'_, LlmState>,
    kind: ProviderKind,
    provider_id: String,
    name: String,
    value: String,
) -> Result<(), String> {
    if value.is_empty() {
        return Err("value must be non-empty".to_string());
    }
    state
        .secrets
        .set(kind, &provider_id, &name, &value)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[tracing::instrument(skip_all, fields(kind = ?kind, provider = %provider_id), err)]
pub async fn list_provider_secret_names(
    state: State<'_, LlmState>,
    kind: ProviderKind,
    provider_id: String,
) -> Result<Vec<String>, String> {
    let mut names: Vec<String> = state
        .secrets
        .provider(kind, &provider_id)
        .await
        .map_err(|e| e.to_string())?
        .into_keys()
        .collect();
    names.sort();
    Ok(names)
}

#[tauri::command]
#[tracing::instrument(skip_all, fields(kind = ?kind, provider = %provider_id, name = %name), err)]
pub async fn delete_provider_secret(
    state: State<'_, LlmState>,
    kind: ProviderKind,
    provider_id: String,
    name: String,
) -> Result<(), String> {
    state
        .secrets
        .delete(kind, &provider_id, &name)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
#[tracing::instrument(skip_all, fields(kind = ?kind, provider = %provider_id), err)]
pub async fn delete_all_provider_secrets(
    state: State<'_, LlmState>,
    kind: ProviderKind,
    provider_id: String,
) -> Result<(), String> {
    state
        .secrets
        .delete_all(kind, &provider_id)
        .await
        .map_err(|e| e.to_string())
}
