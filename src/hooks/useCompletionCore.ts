import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { cancelChat, generateRequestId, streamChat, type StreamChatRequest } from "@/lib";
import { jsLog } from "@/lib/log";
import { useApp } from "@/contexts";
import type { ChatConversation } from "@/types";

const SCREEN_RECORDING_DENIED =
  "Screen Recording permission required. Please enable it by going to System Settings > Privacy & Security > Screen & System Audio Recording. If you don't see Pluely in the list, click the '+' button to add it. If it's already listed, make sure it's enabled. Then restart the app.";

/** What a user-taken screenshot asks; the image itself is attached by `complete` (src-tauri/src/llm/commands.rs). */
export const SCREENSHOT_PROMPT =
  "I just took a screenshot (attached). Help me with what's on it.";

export type Shot = { pngB64: string; takenAtMs: number };
/** Mirrors `Screenshots` in src-tauri/src/screenshots.rs. */
export type Screenshots =
  | { kind: "off"; monitor: string | null }
  | { kind: "on"; monitor: string; shot: Shot | null };

/** The Rust-held screenshot state. `take` shoots, then `ask`s `SCREENSHOT_PROMPT`. */
export function useScreenshots(ask: (prompt: string) => unknown) {
  const { settings } = useApp();
  const [state, setState] = useState<Screenshots | null>(null);
  const [providerError, setProviderError] = useState<string | null>(null);
  const [takeError, setTakeError] = useState<string | null>(null);
  const [taking, setTaking] = useState(false);
  const latestAsk = useRef(ask);
  useLayoutEffect(() => {
    latestAsk.current = ask;
  });
  const permitted = useRef(false);

  useEffect(() => {
    const changed = listen<Screenshots>("screenshot-changed", (e) => setState(e.payload));
    invoke<Screenshots>("screenshot_state").then(setState, (e) =>
      jsLog("error", "screenshot_state failed:", e)
    );
    return () => void changed.then((f) => f());
  }, []);

  const on = state?.kind === "on";
  useEffect(() => {
    if (!on) return setProviderError(null);
    let live = true;
    invoke("check_screenshot_provider").then(
        () => live && setProviderError(null),
        (e) => {
          if (!live) return;
          setProviderError(String(e));
          void jsLog("error", "screenshot provider check failed:", e);
        }
      );
    return () => {
      live = false;
    };
  }, [on, settings.aiProviders, settings.pluelyApiEnabled]);

  const take = useCallback(async (monitor?: string) => {
    setTaking(true);
    setTakeError(null);
    try {
      if (navigator.platform.toLowerCase().includes("mac") && !permitted.current) {
        const { checkScreenRecordingPermission, requestScreenRecordingPermission } =
          await import("tauri-plugin-macos-permissions-api");
        if (!(await checkScreenRecordingPermission())) {
          await requestScreenRecordingPermission();
          await new Promise((resolve) => setTimeout(resolve, 2000));
          if (!(await checkScreenRecordingPermission())) throw new Error(SCREEN_RECORDING_DENIED);
        }
        permitted.current = true;
      }
      await invoke("take_screenshot", { monitor: monitor ?? null });
    } catch (e) {
      setTakeError(`Screenshot failed: ${e}`);
      void jsLog("error", "take_screenshot failed:", e);
      return;
    } finally {
      setTaking(false);
    }
    try {
      await latestAsk.current(SCREENSHOT_PROMPT);
    } catch (e) {
      setTakeError(`Asking about the screenshot failed: ${e}`);
      void jsLog("error", "screenshot ask failed:", e);
    }
  }, []);

  const remove = useCallback(async () => {
    try {
      await invoke("delete_screenshot");
    } catch (e) {
      setTakeError(`Delete failed: ${e}`);
      void jsLog("error", "delete_screenshot failed:", e);
    }
  }, []);

  return { state, error: providerError ?? takeError, taking, take, remove };
}

export type UseScreenshots = ReturnType<typeof useScreenshots>;

/** The current conversation Rust holds (src-tauri/src/conversation.rs); null until its first turn. */
export function useConversation() {
  const [conversation, setConversation] = useState<ChatConversation | null>(null);
  useEffect(() => {
    const changed = listen<ChatConversation | null>("conversation-changed", (e) =>
      setConversation(e.payload)
    );
    invoke<ChatConversation | null>("current_conversation").then(setConversation, (e) =>
      jsLog("error", "current_conversation failed:", e)
    );
    return () => void changed.then((f) => f());
  }, []);
  return conversation;
}

/** One in-flight LLM request per hook; a new `run` or `cancel` supersedes the previous one. */
export function useStream(): {
  run: (
    req: Omit<StreamChatRequest, "requestId">,
    onDelta: (d: string) => void
  ) => Promise<string | null>;
  cancel: () => void;
} {
  const currentRef = useRef<string | null>(null);

  const run = useCallback(
    async (req: Omit<StreamChatRequest, "requestId">, onDelta: (d: string) => void) => {
      const previous = currentRef.current;
      const requestId = generateRequestId();
      currentRef.current = requestId;
      if (previous) await cancelChat(previous);
      let full = "";
      try {
        for await (const delta of streamChat({ ...req, requestId })) {
          if (currentRef.current !== requestId) return null;
          full += delta;
          onDelta(delta);
        }
      } catch (e) {
        if (currentRef.current !== requestId) return null; // superseded requests reject with `Cancelled`
        currentRef.current = null;
        throw e;
      }
      if (currentRef.current !== requestId) return null;
      currentRef.current = null;
      return full;
    },
    []
  );

  const cancel = useCallback(() => {
    const id = currentRef.current;
    currentRef.current = null;
    if (id) void cancelChat(id);
  }, []);

  useEffect(() => cancel, [cancel]);

  return { run, cancel };
}
