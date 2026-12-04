import { listen } from "@tauri-apps/api/event";
import { jsLog } from "@/lib/log";
import { useEffect } from "react";

let inputEl: HTMLInputElement | null = null;
let onAudio: (() => void) | null = null;
let onScreenshot: (() => void | Promise<void>) | null = null;
let onAsk: ((prompt: string) => unknown) | null = null;
let onSystemAudio: (() => void) | null = null;

const registry = {
  registerInputRef: (input: HTMLInputElement | null) => {
    inputEl = input;
  },
  registerAudioCallback: (callback: () => void) => {
    onAudio = callback;
  },
  registerScreenshotCallback: (callback: () => void | Promise<void>) => {
    onScreenshot = callback;
  },
  registerSystemAudioCallback: (callback: () => void) => {
    onSystemAudio = callback;
  },
  /** The overlay's typed-chat turn (useCompletion), for asks that do not come from its input. */
  registerAskCallback: (callback: (prompt: string) => unknown) => {
    onAsk = callback;
  },
  ask: (prompt: string) => onAsk!(prompt),
};

export const useGlobalShortcuts = () => registry;

/** Mount once per webview, from the main-window root hook. */
export const useGlobalShortcutListeners = (isCapturing: () => boolean) =>
  useEffect(() => {
    // Non-null: callbacks are registered by child/earlier effects before this one runs.
    const pending = [
      listen("focus-text-input", () => setTimeout(() => inputEl!.focus(), 100)),
      listen("start-audio-recording", () =>
        isCapturing() // capture mode hides the completion row its popover belongs to
          ? void jsLog("info", "push-to-talk ignored: a capture is running")
          : onAudio!()
      ),
      listen("trigger-screenshot", () => void onScreenshot!()),
      listen("toggle-system-audio", () => onSystemAudio!()),
    ];
    return () => pending.forEach((p) => p.then((unlisten) => unlisten()));
  }, []);
