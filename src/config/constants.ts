// Storage keys
// Renderer-only state; settings Rust reads live in its store (src/lib/settings.ts imports the old keys)
export const STORAGE_KEYS = {
  THEME: "theme",
  TRANSPARENCY: "transparency",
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
