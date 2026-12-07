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

export interface Settings {
  shortcuts: ShortcutsConfig;
  vad: VadConfig;
  systemAudioContext: { useSystemPrompt: boolean; content: string };
  audioDevices: { input: SelectedDevice | null; output: SelectedDevice | null }; // null: system default
  alwaysOnTop: boolean;
  appIconVisible: boolean;
  autostart: boolean;
  pluelyApiEnabled: boolean;
  supportsImages: boolean;
  systemPrompt: { text: string; savedId: number | null };
  responseLength: "short" | "medium" | "auto";
  language: string;
}

export type SettingChange = {
  [K in keyof Settings]: { key: K; value: Settings[K] };
}[keyof Settings];

export type CursorType = "invisible" | "default" | "auto";
