//! The device's current Claude login (`~/.claude/accounts/current`, owned by ask_llm), for subscription-billed calls.
use std::path::Path;

use crate::llm::LlmError;

pub(crate) const VAR: &str = "CLAUDE_ACCOUNT_TOKEN";

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Credentials {
    claude_ai_oauth: Oauth,
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Oauth {
    access_token: String,
    expires_at: i64,
}

pub(crate) async fn access_token() -> Result<String, LlmError> {
    let account = std::env::home_dir()
        .expect("a desktop session has a home")
        .join(".claude/accounts/current");
    if let Some(token) = fresh(&account)? {
        return Ok(token);
    }
    refresh(&account).await?;
    fresh(&account)?.ok_or_else(|| LlmError::ClaudeAccount("still expired after `claude -p` ran on it".into()))
}

fn fresh(account: &Path) -> Result<Option<String>, LlmError> {
    let path = account.join(".credentials.json");
    let read = std::fs::read_to_string(&path).map_err(|e| LlmError::ClaudeAccount(format!("{}: {e}", path.display())))?;
    let oauth = serde_json::from_str::<Credentials>(&read)?.claude_ai_oauth;
    let margin_ms = 60_000; // a stream must not outlive its token's first check by much
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock after 1970")
        .as_millis() as i64;
    Ok((oauth.expires_at > now_ms + margin_ms).then_some(oauth.access_token))
}

/// Only the CLI may refresh: it holds the login's lock, and refresh tokens rotate.
async fn refresh(account: &Path) -> Result<(), LlmError> {
    tracing::info!(account = %account.display(), "claude token expired, refreshing through the cli");
    let out = tokio::process::Command::new("claude")
        .args(["-p", "--model", "haiku", "--tools", "", "--no-session-persistence", "--safe-mode", "."])
        .env("CLAUDE_SECURESTORAGE_CONFIG_DIR", account)
        .current_dir(account) // no project around it to pull into the prompt
        .env_remove("CLAUDE_CODE_OAUTH_TOKEN") // would outrank the account
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("CLAUDE_TOKEN")
        .stdin(std::process::Stdio::null())
        .output()
        .await
        .map_err(|e| LlmError::ClaudeAccount(format!("running claude: {e}")))?;
    if !out.status.success() {
        return Err(LlmError::ClaudeAccount(format!(
            "claude -p {}: {}",
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}
