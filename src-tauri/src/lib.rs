mod api;
mod cli;
mod conversation;
mod db;
mod llm;
mod logging;
mod prompt;
mod screenshots;
mod settings;
mod shortcuts;
mod window;
use tauri::Manager;
#[cfg(target_os = "macos")]
use tauri::{AppHandle, WebviewWindow};
use tauri_plugin_posthog::{init as posthog_init, PostHogConfig, PostHogOptions};
mod speaker;
pub use speaker::turn;
pub use speaker::vad;
use speaker::vad::VadConfig;

#[cfg(target_os = "macos")]
#[allow(deprecated)]
use tauri_nspanel::{cocoa::appkit::NSWindowCollectionBehavior, panel_delegate, WebviewWindowExt};

#[derive(Default)]
pub struct AudioState {
    capture: tokio::sync::Mutex<Option<speaker::Capture>>,
    vad: tokio::sync::watch::Sender<VadConfig>,
}

#[tauri::command]
fn get_app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Analytics only: nothing waits on it and a failure is just logged, so it is the one capture not awaited.
fn app_started(app: &tauri::AppHandle) {
    use tauri_plugin_posthog::{CaptureRequest, PostHogExt};
    let request = CaptureRequest {
        event: "app_started".into(),
        properties: Some(
            [
                ("app_version", env!("CARGO_PKG_VERSION")),
                ("platform", std::env::consts::OS),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.into()))
            .collect(),
        ),
        distinct_id: None,
        groups: None,
        timestamp: None,
        anonymous: false,
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = app.posthog().capture(request).await {
            tracing::warn!("app_started capture failed: {e}");
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "linux")]
    let (forwarder, system_prompt, screenshots) = match cli::Cli::parse(&std::env::args().collect::<Vec<_>>()).and_then(|c| match c {
        cli::Cli::Action(_) => Ok((true, None, screenshots::ScreenshotState::default())),
        cli::Cli::Launch { system_prompt, screenshots } => {
            let prompt = system_prompt.map(|path| cli::read_system_prompt(&path)).transpose()?;
            let shots = match screenshots {
                Some(monitor) => {
                    cli::check_monitor(&monitor)?;
                    screenshots::ScreenshotState::on(monitor)
                }
                None => screenshots::ScreenshotState::default(),
            };
            Ok((false, prompt, shots))
        }
    }) {
        Ok(x) => x,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    #[cfg(not(target_os = "linux"))]
    let (forwarder, system_prompt, screenshots) = (false, None, screenshots::ScreenshotState::default());
    logging::init(forwarder);

    // Get PostHog API key
    let posthog_api_key = option_env!("POSTHOG_API_KEY").unwrap_or("").to_string();
    let builder = tauri::Builder::default();
    #[cfg(target_os = "linux")]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
        cli::forwarded(app, &argv, &cwd)
    }));
    #[cfg(target_os = "windows")]
    let builder = builder.manage(shortcuts::WindowVisibility {
        is_hidden: std::sync::Mutex::new(false),
    });
    let builder = builder
        .manage(AudioState::default())
        .manage(conversation::SessionState::default())
        .manage(speaker::PushToTalk::default())
        .manage(screenshots)
        .manage(llm::LlmState::new())
        .manage(shortcuts::MoveWindowState::default())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_shell::init()) // Add shell plugin
        .plugin(posthog_init(PostHogConfig {
            api_key: posthog_api_key,
            options: Some(PostHogOptions {
                // disable session recording
                disable_session_recording: Some(true),
                // disable pageview
                capture_pageview: Some(false),
                // disable pageleave
                capture_pageleave: Some(false),
                ..Default::default()
            }),
            ..Default::default()
        }))
        .plugin(tauri_plugin_machine_uid::init());
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(tauri_nspanel::init());
    let handler: fn(tauri::ipc::Invoke) -> bool = tauri::generate_handler![
        get_app_version,
        settings::get_settings,
        settings::set_setting,
        settings::default_settings,
        settings::shortcut_error,
        settings::import_settings,
        logging::js_log,
        window::set_window_height,
        window::set_input_region,
        window::open_dashboard,
        screenshots::screenshot_state,
        screenshots::take_screenshot,
        screenshots::delete_screenshot,
        screenshots::list_monitors,
        llm::commands::check_screenshot_provider,
        llm::commands::provider_template,
        shortcuts::validate_shortcut_key,
        shortcuts::exit_app,
        api::fetch_models,
        api::fetch_prompts,
        api::generate_system_prompt_via_api,
        api::get_activity,
        llm::commands::stream_chat,
        llm::commands::cancel_chat,
        llm::commands::set_provider_secret,
        llm::commands::list_provider_secret_names,
        llm::commands::delete_provider_secret,
        llm::commands::delete_all_provider_secrets,
        db::commands::list_conversation_summaries,
        db::commands::load_conversation,
        conversation::current_conversation,
        conversation::new_conversation,
        conversation::open_conversation,
        db::commands::delete_conversation,
        db::commands::delete_all_conversations,
        db::commands::list_system_prompts,
        db::commands::create_system_prompt,
        db::commands::edit_system_prompt,
        db::commands::delete_system_prompt,
        speaker::start_system_audio_capture,
        speaker::stop_system_audio_capture,
        speaker::record_push_to_talk,
        speaker::finish_push_to_talk,
        speaker::system_audio_control,
        speaker::check_system_audio_access,
        speaker::request_system_audio_access,
        speaker::calibrate_vad_thresholds,
        speaker::get_input_devices,
        speaker::get_output_devices,
    ];
    let builder = builder
        .invoke_handler(move |invoke| {
            let command = invoke.message.command();
            if command != "js_log" {
                tracing::debug!(command, "invoke");
            }
            handler(invoke)
        })
        .setup(move |app| {
            logging::banner(app.handle());
            app_started(app.handle());
            // SQLite (rusqlite) state. Mirrors what tauri-plugin-sql resolved
            // for "sqlite:pluely.db": app_config_dir() + filename.
            let db_path = app
                .path()
                .app_config_dir()
                .expect("resolve app_config_dir")
                .join("pluely.db");
            let db = db::Db::open(db_path).expect("open pluely.db");
            let stored = settings::SettingsState::load(&db).expect("stored settings are readable");
            app.manage(db);
            app.manage(stored);

            // Setup main window positioning
            window::setup_main_window(app).expect("Failed to setup main window");
            #[cfg(target_os = "macos")]
            init(app.app_handle());
            let app_handle = app.handle();
            if app_handle.get_webview_window("dashboard").is_none() {
                if let Err(e) = window::create_dashboard_window(app_handle) {
                    tracing::error!("Failed to pre-create dashboard window on startup: {e}");
                }
            }

            #[cfg(desktop)]
            {
                use tauri_plugin_autostart::MacosLauncher;

                #[allow(deprecated, unexpected_cfgs)]
                app.handle()
                    .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![])))
                    .expect("Failed to initialize autostart plugin");
            }

            app.handle()
                .plugin(tauri_plugin_global_shortcut::Builder::new().build())
                .expect("Failed to initialize global shortcut plugin");
            #[cfg(target_os = "linux")]
            if std::env::var_os("WAYLAND_DISPLAY").is_some() {
                tracing::warn!("global shortcuts use X11 key grabs and fire under Wayland only while an XWayland window has focus; bind `pluely --action <action_id>` in your compositor config instead");
            }
            settings::startup(app.handle(), system_prompt)?;
            Ok(())
        });

    #[cfg(target_os = "macos")]
    let builder = builder.plugin(tauri_plugin_macos_permissions::init());

    builder
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(target_os = "macos")]
#[allow(deprecated, unexpected_cfgs)]
fn init(app_handle: &AppHandle) {
    let window: WebviewWindow = app_handle.get_webview_window("main").unwrap();

    let panel = window.to_panel().unwrap();

    let delegate = panel_delegate!(MyPanelDelegate {
        window_did_become_key,
        window_did_resign_key
    });

    let handle = app_handle.to_owned();

    delegate.set_listener(Box::new(move |delegate_name: String| {
        match delegate_name.as_str() {
            "window_did_become_key" => {
                let app_name = handle.package_info().name.to_owned();

                println!("[info]: {:?} panel becomes key window!", app_name);
            }
            "window_did_resign_key" => {
                println!("[info]: panel resigned from key window!");
            }
            _ => (),
        }
    }));

    // Set the window to float level
    #[allow(non_upper_case_globals)]
    const NSFloatWindowLevel: i32 = 4;
    panel.set_level(NSFloatWindowLevel);

    #[allow(non_upper_case_globals)]
    const NSWindowStyleMaskNonActivatingPanel: i32 = 1 << 7;
    panel.set_style_mask(NSWindowStyleMaskNonActivatingPanel);

    #[allow(deprecated)]
    panel.set_collection_behaviour(
        NSWindowCollectionBehavior::NSWindowCollectionBehaviorFullScreenAuxiliary
            | NSWindowCollectionBehavior::NSWindowCollectionBehaviorCanJoinAllSpaces,
    );

    panel.set_delegate(delegate);
}
