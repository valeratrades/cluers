import { invoke } from "@tauri-apps/api/core";
import { STORAGE_KEYS } from "@/config";
import type { SelectedDevice, SettingChange, Settings } from "@/types";

// Where settings lived before Rust owned them; imported once, then deleted.
const LEGACY_KEYS = [
  "shortcuts",
  "vad_config_v2",
  "system_audio_context",
  "selected_audio_devices",
  "customizable",
  "autostart_initialized",
  "pluely_api_enabled",
  "supports_images",
  "system_prompt",
  "selected_system_prompt_id",
  "response_settings",
];

export async function importLegacySettings(): Promise<void> {
  const present = LEGACY_KEYS.filter((k) => localStorage.getItem(k) !== null);
  if (present.length === 0) return;
  const raw = (k: string) => localStorage.getItem(k);
  const json = (k: string) => {
    const v = raw(k);
    return v === null ? null : JSON.parse(v);
  };
  const defaults = await invoke<Settings>("default_settings");
  const changes: SettingChange[] = [];

  const shortcuts = json("shortcuts");
  if (shortcuts) {
    const bindings = { ...defaults.shortcuts.bindings, ...shortcuts.bindings };
    changes.push({ key: "shortcuts", value: { bindings } });
  }
  const vad = json("vad_config_v2");
  if (vad) changes.push({ key: "vad", value: vad });
  const context = json("system_audio_context");
  if (context) {
    changes.push({
      key: "systemAudioContext",
      value: { useSystemPrompt: context.useSystemPrompt, content: context.contextContent },
    });
  }
  const devices = json("selected_audio_devices");
  if (devices) {
    const device = (d: SelectedDevice): SelectedDevice | null =>
      d.id === "" || d.id === "default" ? null : { id: d.id, name: d.name };
    changes.push({
      key: "audioDevices",
      value: { input: device(devices.input), output: device(devices.output) },
    });
  }
  const customizable = json("customizable");
  if (customizable) {
    if (customizable.appIcon)
      changes.push({ key: "appIconVisible", value: customizable.appIcon.isVisible });
    if (customizable.alwaysOnTop)
      changes.push({ key: "alwaysOnTop", value: customizable.alwaysOnTop.isEnabled });
    if (customizable.autostart)
      changes.push({ key: "autostart", value: customizable.autostart.isEnabled });
    if (customizable.cursor)
      localStorage.setItem(STORAGE_KEYS.CURSOR_TYPE, customizable.cursor.type);
  }
  if (raw("pluely_api_enabled") !== null)
    changes.push({ key: "pluelyApiEnabled", value: raw("pluely_api_enabled") === "true" });
  if (raw("supports_images") !== null)
    changes.push({ key: "supportsImages", value: raw("supports_images") === "true" });
  const prompt = raw("system_prompt");
  if (prompt !== null) {
    const id = raw("selected_system_prompt_id");
    changes.push({ key: "systemPrompt", value: { text: prompt, savedId: id === null ? null : Number(id) } });
  }
  const response = json("response_settings");
  if (response) {
    changes.push({ key: "responseLength", value: response.responseLength });
    changes.push({ key: "language", value: response.language });
    localStorage.setItem(STORAGE_KEYS.AUTO_SCROLL, String(response.autoScroll));
  }

  await invoke("import_settings", { changes });
  present.forEach((k) => localStorage.removeItem(k));
}
