//! `pluely [--action <action_id> | [--system-prompt <file>] [--screenshots <monitor>]]`. A second launch hands
//! its argv to the running instance (tauri-plugin-single-instance, D-Bus) and exits.
#[cfg(target_os = "linux")]
use {
    crate::settings::{ActivePrompt, SettingChange},
    crate::shortcuts::{self, Action},
    std::path::{Path, PathBuf},
    tauri::{AppHandle, Runtime},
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

#[cfg(target_os = "linux")]
pub(crate) fn read_system_prompt(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("--system-prompt {}: {e}", path.display()))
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
                let text = read_system_prompt(&Path::new(cwd).join(path))?;
                crate::settings::set(app, SettingChange::SystemPrompt(ActivePrompt { text, saved_id: None }))?;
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
