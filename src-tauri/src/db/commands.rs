use tauri::{AppHandle, State};

use crate::settings::{self, ActivePrompt, SettingChange};

use super::queries;
use super::schema::{Conversation, ConversationSummary, SystemPrompt};
use super::{Db, DbError};

// -- chat history --------------------------------------------------------

#[tauri::command]
pub async fn list_conversation_summaries(
    db: State<'_, Db>,
) -> Result<Vec<ConversationSummary>, DbError> {
    db.with_conn(|c| queries::list_conversation_summaries(c)).await
}

#[tauri::command]
pub async fn load_conversation(
    db: State<'_, Db>,
    id: String,
) -> Result<Conversation, DbError> {
    db.with_conn(move |c| queries::load_conversation(c, &id)).await
}

#[tauri::command]
pub async fn delete_conversation(app: AppHandle, db: State<'_, Db>, id: String) -> Result<(), String> {
    let deleted = id.clone();
    db.with_conn(move |c| queries::delete_conversation(c, &deleted)).await.map_err(|e| e.to_string())?;
    crate::conversation::forget(&app, Some(&id))
}

#[tauri::command]
pub async fn delete_all_conversations(app: AppHandle, db: State<'_, Db>) -> Result<(), String> {
    db.with_conn(queries::delete_all_conversations).await.map_err(|e| e.to_string())?;
    crate::conversation::forget(&app, None)
}

// -- system prompts ------------------------------------------------------

#[tauri::command]
pub async fn list_system_prompts(db: State<'_, Db>) -> Result<Vec<SystemPrompt>, DbError> {
    db.with_conn(|c| queries::list_system_prompts(c)).await
}

#[tauri::command]
pub async fn create_system_prompt(
    db: State<'_, Db>,
    name: String,
    prompt: String,
) -> Result<SystemPrompt, DbError> {
    db.with_conn(move |c| queries::create_system_prompt(c, &name, &prompt)).await
}

/// Editing the active saved prompt changes what is asked with.
#[tauri::command]
pub async fn edit_system_prompt(
    app: AppHandle,
    db: State<'_, Db>,
    id: i64,
    name: Option<String>,
    prompt: Option<String>,
) -> Result<SystemPrompt, String> {
    let edited = db
        .with_conn(move |c| queries::edit_system_prompt(c, id, name.as_deref(), prompt.as_deref()))
        .await
        .map_err(|e| e.to_string())?;
    if settings::get(&app).system_prompt.saved_id == Some(id) {
        let active = ActivePrompt { text: edited.prompt.clone(), saved_id: Some(id) };
        settings::set(&app, SettingChange::SystemPrompt(active))?;
    }
    Ok(edited)
}

/// Deleting the active saved prompt keeps its text as an unsaved one.
#[tauri::command]
pub async fn delete_system_prompt(app: AppHandle, db: State<'_, Db>, id: i64) -> Result<(), String> {
    db.with_conn(move |c| queries::delete_system_prompt(c, id)).await.map_err(|e| e.to_string())?;
    let active = settings::get(&app).system_prompt;
    if active.saved_id == Some(id) {
        settings::set(&app, SettingChange::SystemPrompt(ActivePrompt { saved_id: None, ..active }))?;
    }
    Ok(())
}
