import { ShortcutsConfig } from "./shortcuts";

// Mirrors `Settings` in src-tauri/src/settings.rs
export interface VadConfig {
  enabled: boolean;
  sensitivity_rms: number;
  peak_threshold: number;
  silence_ms: number;
  min_speech_ms: number;
  pre_speech_ms: number;
  max_segment_ms: number;
  noise_gate_threshold: number;
  max_recording_duration_secs: number;
}

export interface SelectedDevice {
  id: string;
  name: string;
}

/** Mirrors `pluely::Model`. */
export interface PluelyModel {
  provider: string;
  name: string;
  id: string;
  model: string;
  description: string;
  modality: string;
  isAvailable: boolean;
}

/** Mirrors `provider::Provider`; `id` keys its keychain secrets. */
export interface Provider {
  id: string;
  name: string;
  curl: string;
  responseContentPath: string;
  streaming: boolean;
  variables: Record<string, string>;
}

export interface Providers {
  saved: Provider[];
  selected: string | null;
}

export interface Settings {
  shortcuts: ShortcutsConfig;
  vad: VadConfig;
  systemAudioContext: { useSystemPrompt: boolean; content: string };
  audioDevices: { input: SelectedDevice | null; output: SelectedDevice | null }; // null: system default
  alwaysOnTop: boolean;
  appIconVisible: boolean;
  autostart: boolean;
  pluelyApiEnabled: boolean;
  pluelySelectedModel: PluelyModel | null;
  aiProviders: Providers;
  sttProviders: Providers;
  systemPrompt: { text: string; savedId: number | null };
  responseLength: "short" | "medium" | "auto";
  language: string;
}

export type SettingChange = {
  [K in keyof Settings]: { key: K; value: Settings[K] };
}[keyof Settings];

export type CursorType = "invisible" | "default" | "auto";
