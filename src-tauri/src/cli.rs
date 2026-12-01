//! `pluely [--action <action_id> | --system-prompt <file>]`. A second launch hands its argv to the
//! running instance (tauri-plugin-single-instance, D-Bus) and exits.
use std::path::Path;
use std::sync::Mutex;

#[cfg(target_os = "linux")]
use {
    crate::shortcuts::{self, Action},
    std::path::PathBuf,
    tauri::{AppHandle, Emitter, Manager, Runtime},
};

#[cfg(target_os = "linux")]
pub(crate) enum Cli {
    Bare,
    Action(Action),
    SystemPrompt(PathBuf),
}

#[cfg(target_os = "linux")]
impl Cli {
    pub(crate) fn parse(argv: &[String]) -> Result<Self, String> {
        match argv {
            [_] => Ok(Self::Bare),
            [_, flag, id] if flag == "--action" => id.parse().map(Self::Action),
            [_, flag, path] if flag == "--system-prompt" => Ok(Self::SystemPrompt(path.into())),
            _ => Err(format!(
                "usage: pluely [--action <action_id> | --system-prompt <file>], got {:?}",
                &argv[1..]
            )),
        }
    }
}

/// A `--system-prompt` file's contents, until the renderer takes it.
#[derive(Default)]
pub(crate) struct CliSystemPrompt(Mutex<Option<String>>);

impl CliSystemPrompt {
    pub(crate) fn read(path: &Path) -> Result<Self, String> {
        let prompt = std::fs::read_to_string(path)
            .map_err(|e| format!("--system-prompt {}: {e}", path.display()))?;
        Ok(Self(Mutex::new(Some(prompt))))
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn forwarded<R: Runtime>(app: &AppHandle<R>, argv: &[String], cwd: &str) {
    let result = Cli::parse(argv).and_then(|cli| match cli {
        Cli::Bare => Ok(()), // the instance is already up
        Cli::Action(a) => shortcuts::run(app, a).map_err(|e| format!("{a:?}: {e:#}")),
        Cli::SystemPrompt(path) => {
            let CliSystemPrompt(prompt) = CliSystemPrompt::read(&Path::new(cwd).join(path))?;
            *app.state::<CliSystemPrompt>().0.lock().unwrap() = prompt.into_inner().unwrap();
            app.emit("cli-system-prompt", ()).map_err(|e| e.to_string())
        }
    });
    if let Err(e) = result {
        tracing::error!("forwarded cli failed: {e}"); // the sending process has already exited: nothing to return to
    }
}

#[tauri::command]
pub(crate) fn take_cli_system_prompt(state: tauri::State<CliSystemPrompt>) -> Option<String> {
    state.0.lock().unwrap().take()
}
