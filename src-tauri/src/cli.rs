//! `pluely [--action <action_id> | [--system-prompt <file>] [--screenshots <monitor>]]`. A second launch hands
//! its argv to the running instance (tauri-plugin-single-instance, D-Bus) and exits.
use std::path::Path;
use std::sync::Mutex;

#[cfg(target_os = "linux")]
use {
    crate::shortcuts::{self, Action},
    std::path::PathBuf,
    tauri::{AppHandle, Emitter, Manager, Runtime},
};

#[cfg(target_os = "linux")]
const USAGE: &str = "usage: pluely [--action <action_id> | [--system-prompt <file>] [--screenshots <monitor>]]";

#[cfg(target_os = "linux")]
pub(crate) enum Cli {
    Action(Action),
    Launch {
        system_prompt: Option<PathBuf>,
        screenshots: Option<String>,
    },
}

#[cfg(target_os = "linux")]
impl Cli {
    pub(crate) fn parse(argv: &[String]) -> Result<Self, String> {
        if let [_, flag, id] = argv {
            if flag == "--action" {
                return id.parse().map(Self::Action);
            }
        }
        let (mut system_prompt, mut screenshots) = (None, None);
        for pair in argv[1..].chunks(2) {
            match pair {
                [flag, v] if flag == "--system-prompt" && system_prompt.is_none() => system_prompt = Some(v.into()),
                [flag, v] if flag == "--screenshots" && screenshots.is_none() => screenshots = Some(v.clone()),
                _ => return Err(format!("{USAGE}, got {:?}", &argv[1..])),
            }
        }
        Ok(Self::Launch {
            system_prompt,
            screenshots,
        })
    }
}

/// `--screenshots` must name a monitor that exists now.
#[cfg(target_os = "linux")]
pub(crate) fn check_monitor(monitor: &str) -> Result<(), String> {
    let all = crate::screenshots::monitors().map_err(|e| format!("--screenshots {monitor}: {e}"))?;
    if all.iter().any(|m| m == monitor) {
        Ok(())
    } else {
        Err(format!("--screenshots {monitor}: no such monitor; available: {}", all.join(", ")))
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
        Cli::Action(a) => shortcuts::run(app, a).map_err(|e| format!("{a:?}: {e:#}")),
        Cli::Launch {
            system_prompt,
            screenshots,
        } => {
            if let Some(path) = system_prompt {
                let CliSystemPrompt(prompt) = CliSystemPrompt::read(&Path::new(cwd).join(path))?;
                *app.state::<CliSystemPrompt>().0.lock().unwrap() = prompt.into_inner().unwrap();
                app.emit("cli-system-prompt", ()).map_err(|e| e.to_string())?;
            }
            match screenshots {
                Some(monitor) => crate::screenshots::turn_on(app, monitor),
                None => Ok(()), // a bare relaunch: the instance is already up
            }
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
