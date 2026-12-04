//! The current screenshot of one chosen monitor, attached to every ask while on (ARCHITECTURE.md "Screenshots").
use base64::Engine as _;
use serde::Serialize;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// Claude's own long-edge limit; also keeps a 4K PNG under the 5MB image cap.
const MAX_EDGE: u32 = 1568;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Shot {
    pub png_b64: String,
    pub taken_at_ms: u64,
}

impl Shot {
    /// `[screenshot of eDP-1, taken 3s ago]`
    pub(crate) fn caption(&self, monitor: &str) -> String {
        let ago = std::time::Duration::from_millis(now_ms().saturating_sub(self.taken_at_ms)).as_secs();
        format!("[screenshot of {monitor}, taken {ago}s ago]")
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub(crate) enum Screenshots {
    Off { monitor: Option<String> },
    On { monitor: String, shot: Option<Shot> },
}

impl Default for Screenshots {
    fn default() -> Self {
        Self::Off { monitor: None }
    }
}

impl Screenshots {
    fn monitor(&self) -> Option<&str> {
        match self {
            Self::Off { monitor } => monitor.as_deref(),
            Self::On { monitor, .. } => Some(monitor),
        }
    }
}

#[derive(Default)]
pub(crate) struct ScreenshotState(Mutex<Screenshots>);

impl ScreenshotState {
    pub(crate) fn on(monitor: String) -> Self {
        Self(Mutex::new(Screenshots::On { monitor, shot: None }))
    }

    pub(crate) fn get(&self) -> Screenshots {
        self.0.lock().unwrap().clone()
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after 1970")
        .as_millis() as u64
}

fn set<R: Runtime>(app: &AppHandle<R>, next: Screenshots) -> Result<Screenshots, String> {
    *app.state::<ScreenshotState>().0.lock().unwrap() = next.clone();
    app.emit("screenshot-changed", &next)
        .map_err(|e| format!("emit screenshot-changed: {e}"))?;
    Ok(next)
}

/// Turns screenshots on for `monitor`; a shot of the same monitor is kept.
pub(crate) fn turn_on<R: Runtime>(app: &AppHandle<R>, monitor: String) -> Result<(), String> {
    let next = match app.state::<ScreenshotState>().get() {
        Screenshots::On { monitor: m, shot } if m == monitor => Screenshots::On { monitor, shot },
        _ => Screenshots::On { monitor, shot: None },
    };
    set(app, next).map(drop)
}

/// A fresh shot of `monitor` (or the current one), which turns screenshots on.
pub(crate) async fn take<R: Runtime>(
    app: &AppHandle<R>,
    monitor: Option<String>,
) -> Result<(String, Shot), String> {
    let monitor = match monitor {
        Some(m) => m,
        None => app
            .state::<ScreenshotState>()
            .get()
            .monitor()
            .ok_or("no monitor chosen")?
            .to_string(),
    };
    let m = monitor.clone();
    let png_b64 = tokio::task::spawn_blocking(move || encode(capture(&m)?))
        .await
        .expect("capture spawn_blocking join")?;
    let shot = Shot {
        png_b64,
        taken_at_ms: now_ms(),
    };
    set(
        app,
        Screenshots::On {
            monitor: monitor.clone(),
            shot: Some(shot.clone()),
        },
    )?;
    Ok((monitor, shot))
}

fn encode(image: image::DynamicImage) -> Result<String, String> {
    let image = if image.width().max(image.height()) > MAX_EDGE {
        image.resize(MAX_EDGE, MAX_EDGE, image::imageops::FilterType::Triangle)
    } else {
        image
    };
    let mut png = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut png, image::ImageFormat::Png)
        .map_err(|e| format!("encode PNG: {e}"))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(png.into_inner()))
}

#[cfg(target_os = "linux")]
fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
}

/// Monitor names, as `--screenshots` and `take_screenshot` take them.
pub(crate) fn monitors() -> Result<Vec<String>, String> {
    #[cfg(target_os = "linux")]
    if wayland() {
        return wl_outputs::names();
    }
    Ok(xcap::Monitor::all()
        .map_err(|e| format!("list monitors: {e}"))?
        .iter()
        .map(|m| m.name().to_string())
        .collect())
}

fn capture(monitor: &str) -> Result<image::DynamicImage, String> {
    #[cfg(target_os = "linux")]
    if wayland() {
        // xcap goes through the desktop portal on Wayland: absent on wlroots without xdg-desktop-portal-wlr, and its names are XWayland's
        let out = std::process::Command::new("grim")
            .args(["-l", "0", "-o", monitor, "-"])
            .output()
            .map_err(|e| format!("grim: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "grim -o {monitor}: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        return image::load_from_memory(&out.stdout).map_err(|e| format!("grim output: {e}"));
    }
    let m = xcap::Monitor::all()
        .map_err(|e| format!("list monitors: {e}"))?
        .into_iter()
        .find(|m| m.name() == monitor)
        .ok_or_else(|| format!("no monitor {monitor}"))?;
    m.capture_image()
        .map(image::DynamicImage::ImageRgba8)
        .map_err(|e| format!("capture {monitor}: {e}"))
}

#[cfg(target_os = "linux")]
mod wl_outputs {
    use wayland_client::protocol::{wl_output, wl_registry};
    use wayland_client::{Connection, Dispatch, QueueHandle};

    #[derive(Default)]
    struct Outputs {
        names: Vec<String>,
        old: Option<u32>,
    }

    impl Dispatch<wl_registry::WlRegistry, ()> for Outputs {
        fn event(
            state: &mut Self,
            registry: &wl_registry::WlRegistry,
            event: wl_registry::Event,
            _: &(),
            _: &Connection,
            qh: &QueueHandle<Self>,
        ) {
            if let wl_registry::Event::Global { name, interface, version } = event {
                if interface == "wl_output" {
                    if version < 4 {
                        state.old = Some(version); // names arrived in wl_output v4
                    } else {
                        registry.bind::<wl_output::WlOutput, _, _>(name, 4, qh, ());
                    }
                }
            }
        }
    }

    impl Dispatch<wl_output::WlOutput, ()> for Outputs {
        fn event(
            state: &mut Self,
            _: &wl_output::WlOutput,
            event: wl_output::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            if let wl_output::Event::Name { name } = event {
                state.names.push(name);
            }
        }
    }

    pub(super) fn names() -> Result<Vec<String>, String> {
        let conn = Connection::connect_to_env().map_err(|e| format!("wayland: {e}"))?;
        let mut queue = conn.new_event_queue();
        conn.display().get_registry(&queue.handle(), ());
        let mut outputs = Outputs::default();
        for _ in 0..2 { // globals, then each bound output's events
            queue
                .roundtrip(&mut outputs)
                .map_err(|e| format!("wayland: {e}"))?;
        }
        match outputs.old {
            Some(v) => Err(format!("compositor's wl_output is v{v}: no output names before v4")),
            None => Ok(outputs.names),
        }
    }
}

#[tauri::command]
pub(crate) fn screenshot_state(state: tauri::State<ScreenshotState>) -> Screenshots {
    state.get()
}

#[tauri::command]
#[tracing::instrument(skip(app), err)]
pub(crate) async fn take_screenshot(
    app: AppHandle,
    monitor: Option<String>,
) -> Result<Screenshots, String> {
    take(&app, monitor).await?;
    Ok(app.state::<ScreenshotState>().get())
}

#[tauri::command]
#[tracing::instrument(skip(app), err)]
pub(crate) fn delete_screenshot(app: AppHandle) -> Result<(), String> {
    let monitor = app.state::<ScreenshotState>().get().monitor().map(String::from);
    set(&app, Screenshots::Off { monitor }).map(drop)
}

#[tauri::command]
#[tracing::instrument(err)]
pub(crate) async fn list_monitors() -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(monitors)
        .await
        .expect("list_monitors spawn_blocking join")
}
