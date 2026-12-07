// Storage keys
// Renderer-only state; settings Rust reads live in its store (src/lib/settings.ts imports the old keys)
export const STORAGE_KEYS = {
  THEME: "theme",
  TRANSPARENCY: "transparency",
  // add curl_ prefix because we are using curl to store the providers
  CUSTOM_AI_PROVIDERS: "curl_custom_ai_providers",
  CUSTOM_SPEECH_PROVIDERS: "curl_custom_speech_providers",
  SELECTED_AI_PROVIDER: "curl_selected_ai_provider",
  SELECTED_STT_PROVIDER: "curl_selected_stt_provider",
  SYSTEM_AUDIO_QUICK_ACTIONS: "system_audio_quick_actions",
  CURSOR_TYPE: "cursor_type",
  AUTO_SCROLL: "auto_scroll",
} as const;

// Max number of files that can be attached to a message
export const MAX_FILES = 6;

export const DEFAULT_QUICK_ACTIONS = [
  "What should I say?",
  "Follow-up questions",
  "Fact-check",
  "Recap",
];
