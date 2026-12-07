import { invoke } from "@tauri-apps/api/core";
import { AI_PROVIDERS, SPEECH_TO_TEXT_PROVIDERS, STORAGE_KEYS } from "@/config";
import { setProviderSecret } from "@/lib/llm";
import type { Provider, SelectedDevice, SettingChange, Settings } from "@/types";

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
  "curl_custom_ai_providers",
  "curl_custom_speech_providers",
  "curl_selected_ai_provider",
  "curl_selected_stt_provider",
];

const LEGACY_PROVIDERS = [
  { kind: "ai", key: "aiProviders", custom: "curl_custom_ai_providers", selected: "curl_selected_ai_provider", presets: AI_PROVIDERS },
  { kind: "stt", key: "sttProviders", custom: "curl_custom_speech_providers", selected: "curl_selected_stt_provider", presets: SPEECH_TO_TEXT_PROVIDERS },
] as const;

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

  for (const l of LEGACY_PROVIDERS) {
    const custom: { id: string; curl: string; responseContentPath: string; streaming?: boolean }[] | null = json(l.custom);
    const selected: { provider: string; variables: Record<string, string> } | null = json(l.selected);
    if (!custom && !selected) continue;
    const saved: Provider[] = (custom ?? []).map((p) => ({
      id: p.id,
      name: p.curl.match(/https?:\/\/[^\s'"]+/)?.[0] ?? p.id,
      curl: p.curl.replace(/AUDIO_BASE64/g, "AUDIO"),
      responseContentPath: p.responseContentPath,
      streaming: l.kind === "ai" && !!p.streaming,
      variables: {},
    }));
    const preset = l.presets.find((p) => p.id === selected?.provider);
    if (preset && !saved.some((p) => p.id === preset.id)) {
      // same id, so its keychain secrets still match
      const { id, curl, responseContentPath, streaming } = preset;
      saved.push({ id, name: id, curl, responseContentPath, streaming, variables: {} });
    }
    const target = saved.find((p) => p.id === selected?.provider); // absent: a deleted provider stayed selected
    if (target && selected) {
      const { api_key, ...vars } = selected.variables;
      if (api_key) await setProviderSecret(l.kind, target.id, "API_KEY", api_key);
      target.variables = Object.fromEntries(
        Object.entries(vars)
          .filter(([, v]) => v !== "")
          .map(([k, v]) => [k.toUpperCase(), v])
      );
    }
    changes.push({ key: l.key, value: { saved, selected: target?.id ?? null } });
  }

  await invoke("import_settings", { changes });
  present.forEach((k) => localStorage.removeItem(k));
}
