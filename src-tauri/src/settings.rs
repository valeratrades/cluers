//! The typed settings store: one SQLite `settings` row per field (JSON), held in `SettingsState`. See ARCHITECTURE.md.
use std::sync::Mutex;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use crate::db::{queries, Db, DbError};
use crate::llm::pluely::Model;
use crate::llm::provider::Providers;
use crate::llm::secrets::ProviderKind;
use crate::shortcuts::ShortcutsConfig;
use crate::speaker::vad::VadConfig;

const DEFAULT_SYSTEM_PROMPT: &str = "You are a helpful AI assistant. Be concise, accurate, and friendly in your responses";

/// `Variant field: Type = default`; the row key is the field name, the wire name its camelCase.
macro_rules! settings {
    ($($variant:ident $field:ident: $ty:ty = $default:expr,)*) => {
        #[derive(Clone, Serialize)]
        #[serde(rename_all = "camelCase")]
        pub struct Settings {
            $(pub $field: $ty,)*
        }

        impl Default for Settings {
            fn default() -> Self {
                Self { $($field: $default,)* }
            }
        }

        #[derive(Deserialize)]
        #[serde(tag = "key", content = "value", rename_all = "camelCase")]
        pub enum SettingChange {
            $($variant($ty),)*
        }

        impl Settings {
            fn load(conn: &Connection) -> Result<Self, DbError> {
                Ok(Self {
                    $($field: match queries::setting_get(conn, stringify!($field))? {
                        Some(json) => serde_json::from_str(&json).map_err(|e| DbError::Setting(stringify!($field), e))?,
                        None => $default,
                    },)*
                })
            }
        }

        impl SettingChange {
            fn key(&self) -> &'static str {
                match self {
                    $(Self::$variant(_) => stringify!($field),)*
                }
            }

            fn json(&self) -> String {
                match self {
                    $(Self::$variant(v) => serde_json::to_string(v).expect("settings types serialize infallibly"),)*
                }
            }

            fn store(self, s: &mut Settings) {
                match self {
                    $(Self::$variant(v) => s.$field = v,)*
                }
            }
        }
    };
}

settings! {
    Shortcuts shortcuts: ShortcutsConfig = ShortcutsConfig::default(),
    Vad vad: VadConfig = VadConfig::default(),
    SystemAudioContext system_audio_context: SystemAudioContext = SystemAudioContext { use_system_prompt: true, content: String::new() },
    AudioDevices audio_devices: AudioDevices = AudioDevices { input: None, output: None },
    AlwaysOnTop always_on_top: bool = false,
    AppIconVisible app_icon_visible: bool = true,
    Autostart autostart: bool = true,
    PluelyApiEnabled pluely_api_enabled: bool = false,
    PluelySelectedModel pluely_selected_model: Option<Model> = None,
    AiProviders ai_providers: Providers = Providers { saved: vec![], selected: None },
    SttProviders stt_providers: Providers = Providers { saved: vec![], selected: None },
    SystemPrompt system_prompt: ActivePrompt = ActivePrompt { text: DEFAULT_SYSTEM_PROMPT.into(), saved_id: None },
    ResponseLength response_length: ResponseLength = ResponseLength::Auto,
    Language language: Language = Language::English,
}

/// What a capture asks with: the system prompt, or its own context.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemAudioContext {
    pub use_system_prompt: bool,
    pub content: String,
}

/// `None` is the system default device.
#[derive(Clone, Serialize, Deserialize)]
pub struct AudioDevices {
    pub input: Option<SelectedDevice>,
    pub output: Option<SelectedDevice>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SelectedDevice {
    pub id: String,
    pub name: String, // shown while the device is unplugged
}

/// `saved_id`: the `system_prompts` row `text` follows (edits update it, deleting it clears the id).
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivePrompt {
    pub text: String,
    pub saved_id: Option<i64>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResponseLength {
    Short,
    Medium,
    Auto,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    English,
    Spanish,
    French,
    German,
    Italian,
    Portuguese,
    Dutch,
    Russian,
    Chinese,
    Japanese,
    Korean,
    Arabic,
    Turkish,
    Polish,
    Swedish,
    Norwegian,
    Danish,
    Finnish,
    Greek,
    Czech,
    Hungarian,
    Romanian,
    Ukrainian,
    Vietnamese,
    Thai,
    Indonesian,
    Malay,
    Hebrew,
    Filipino,
}

pub(crate) struct SettingsState {
    settings: Mutex<Settings>,
    shortcut_error: Mutex<Option<String>>, // the stored shortcuts failed to register; shown in the main bar
}

impl SettingsState {
    pub(crate) fn load(db: &Db) -> Result<Self, DbError> {
        let settings = db.blocking(|c| Settings::load(c))?;
        Ok(Self { settings: Mutex::new(settings), shortcut_error: Mutex::new(None) })
    }
}

pub(crate) fn get<R: Runtime>(app: &AppHandle<R>) -> Settings {
    app.state::<SettingsState>().settings.lock().expect("no panics while held").clone()
}

/// The only write path: stored only once applied; every window gets `settings-changed`.
pub(crate) fn set<R: Runtime>(app: &AppHandle<R>, change: SettingChange) -> Result<(), String> {
    let state = app.state::<SettingsState>();
    let mut current = state.settings.lock().expect("no panics while held"); // serializes writers across apply/persist
    apply(app, &change)?;
    let (key, json) = (change.key(), change.json());
    app.state::<Db>()
        .blocking(|c| queries::setting_set(c, key, &json))
        .map_err(|e| e.to_string())?;
    change.store(&mut current);
    app.emit("settings-changed", &*current).map_err(|e| e.to_string())
}

fn apply<R: Runtime>(app: &AppHandle<R>, change: &SettingChange) -> Result<(), String> {
    match change {
        SettingChange::Shortcuts(config) => crate::shortcuts::register(app, config),
        SettingChange::Vad(config) => {
            config.validate()?;
            app.state::<crate::AudioState>().vad.send_replace(config.clone());
            Ok(())
        }
        SettingChange::AlwaysOnTop(on) => crate::shortcuts::set_always_on_top(app, *on),
        SettingChange::AppIconVisible(visible) => crate::shortcuts::set_app_icon_visibility(app, *visible),
        SettingChange::Autostart(on) => {
            use tauri_plugin_autostart::ManagerExt;
            let launch = app.autolaunch();
            let enabled = launch.is_enabled().map_err(|e| format!("autostart: {e}"))?;
            match (enabled, *on) {
                (false, true) => launch.enable(),
                (true, false) => launch.disable(),
                _ => Ok(()),
            }
            .map_err(|e| format!("autostart: {e}"))
        }
        SettingChange::AiProviders(p) => p.validate(ProviderKind::Ai),
        SettingChange::SttProviders(p) => p.validate(ProviderKind::Stt),
        SettingChange::SystemAudioContext(_)
        | SettingChange::AudioDevices(_)
        | SettingChange::PluelyApiEnabled(_)
        | SettingChange::PluelySelectedModel(_)
        | SettingChange::SystemPrompt(_)
        | SettingChange::ResponseLength(_)
        | SettingChange::Language(_) => Ok(()),
    }
}

/// Applies what is stored. Shortcuts and autostart depend on the environment (a key taken by another app, the OS refusing), so their failure is reported, not fatal.
fn apply_stored<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let s = get(app);
    let shortcuts = apply(app, &SettingChange::Shortcuts(s.shortcuts));
    if let Err(e) = &shortcuts {
        tracing::error!("stored shortcuts: {e}");
    }
    *app.state::<SettingsState>().shortcut_error.lock().expect("no panics while held") = shortcuts.err();
    if let Err(e) = apply(app, &SettingChange::Autostart(s.autostart)) {
        tracing::error!("{e}"); // the toggle still shows the stored choice
    }
    apply(app, &SettingChange::AlwaysOnTop(s.always_on_top))?;
    apply(app, &SettingChange::AppIconVisible(s.app_icon_visible))
}

/// Before any webview mounts; then a `--system-prompt` file.
pub(crate) fn startup<R: Runtime>(app: &AppHandle<R>, cli_prompt: Option<String>) -> Result<(), String> {
    apply_stored(app)?;
    match cli_prompt {
        Some(text) => set(app, SettingChange::SystemPrompt(ActivePrompt { text, saved_id: None })),
        None => Ok(()),
    }
}

#[tauri::command]
pub fn get_settings(app: AppHandle) -> Settings {
    get(&app)
}

#[tauri::command]
#[tracing::instrument(skip_all, fields(key = change.key()), err)]
pub fn set_setting(app: AppHandle, change: SettingChange) -> Result<(), String> {
    set(&app, change)
}

#[tauri::command]
pub fn default_settings() -> Settings {
    Settings::default()
}

#[tauri::command]
pub fn shortcut_error(state: State<SettingsState>) -> Option<String> {
    state.shortcut_error.lock().expect("no panics while held").clone()
}

/// The one-time localStorage import: stored as given, then applied like at startup.
#[tauri::command]
#[tracing::instrument(skip_all, fields(n = changes.len()), err)]
pub fn import_settings(app: AppHandle, changes: Vec<SettingChange>) -> Result<(), String> {
    {
        let state = app.state::<SettingsState>();
        let mut current = state.settings.lock().expect("no panics while held");
        app.state::<Db>()
            .blocking(|c| {
                let tx = c.transaction()?;
                for change in &changes {
                    queries::setting_set(&tx, change.key(), &change.json())?;
                }
                Ok(tx.commit()?)
            })
            .map_err(|e| e.to_string())?;
        changes.into_iter().for_each(|change| change.store(&mut current));
        app.emit("settings-changed", &*current).map_err(|e| e.to_string())?;
    }
    apply_stored(&app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_round_trip_and_a_corrupt_row_is_an_error() {
        let mut conn = Connection::open_in_memory().unwrap();
        crate::db::migrations::run_migrations(&mut conn).unwrap();
        let json = |s: &Settings| serde_json::to_value(s).unwrap();
        assert_eq!(json(&Settings::load(&conn).unwrap()), json(&Settings::default()));

        let change = SettingChange::Language(Language::German);
        queries::setting_set(&conn, change.key(), &change.json()).unwrap();
        let mut expected = Settings::default();
        change.store(&mut expected);
        assert_eq!(json(&Settings::load(&conn).unwrap()), json(&expected));

        queries::setting_set(&conn, "language", "\"klingon\"").unwrap();
        assert!(matches!(Settings::load(&conn), Err(DbError::Setting("language", _))));
    }
}
