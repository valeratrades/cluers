import { useState, useCallback, useRef, useEffect } from "react";
import { useWindowResize } from "./useWindow";
import { useGlobalShortcuts } from "@/hooks";
import { useApp } from "@/contexts";
import { invoke } from "@tauri-apps/api/core";
import { safeLocalStorage } from "@/lib";
import type { AttachedFile } from "@/types";
import { STORAGE_KEYS } from "@/config";
import { useConversation, useStream } from "./useCompletionCore";

interface CompletionState {
  input: string;
  response: string;
  isLoading: boolean;
  error: string | null;
}

export const useCompletion = () => {
  const {
    attachedFiles,
    addAttachedFile,
    removeAttachedFile,
    clearAttachedFiles,
    handleAttachedFileSelect,
    handleAttachedPaste,
    isFilesPopoverOpen,
    setIsFilesPopoverOpen,
  } = useApp();
  const globalShortcuts = useGlobalShortcuts();
  const stream = useStream();
  const conversation = useConversation();

  const [state, setState] = useState<CompletionState>({
    input: "",
    response: "",
    isLoading: false,
    error: null,
  });
  const [micOpen, setMicOpen] = useState(false);
  const [messageHistoryOpen, setMessageHistoryOpen] = useState(false);
  const [keepEngaged, setKeepEngaged] = useState(false);
  const inputRef = useRef<HTMLInputElement | null>(null);
  const scrollAreaRef = useRef<HTMLDivElement>(null);

  const { resizeWindow } = useWindowResize();

  const setInput = useCallback((value: string) => {
    setState((prev) => ({ ...prev, input: value }));
  }, []);

  const setResponse = useCallback((value: string) => {
    setState((prev) => ({ ...prev, response: value }));
  }, []);

  const runTurn = useCallback(
    async (message: string, files: AttachedFile[]): Promise<boolean> => {
      setState((prev) => ({
        ...prev,
        input: message,
        isLoading: true,
        error: null,
        response: "",
      }));
      try {
        const full = await stream.run({ message, attachedFiles: files }, (d) =>
          setState((prev) => ({ ...prev, response: prev.response + d }))
        );
        if (full === null) return false;
        setState((prev) => ({ ...prev, input: "", isLoading: false }));
        setTimeout(() => inputRef.current?.focus(), 100);
        return true;
      } catch (e) {
        setState((prev) => ({
          ...prev,
          error: e instanceof Error ? e.message : String(e),
          isLoading: false,
        }));
        return false;
      }
    },
    [stream.run]
  );

  const submit = useCallback(
    async (speechText?: string) => {
      const text = speechText || state.input;
      if (!text.trim()) return;
      if (await runTurn(text, attachedFiles)) clearAttachedFiles();
    },
    [state.input, attachedFiles, runTurn, clearAttachedFiles]
  );

  const cancel = useCallback(() => {
    stream.cancel();
    setState((prev) => ({ ...prev, isLoading: false }));
  }, [stream.cancel]);

  const reset = useCallback(() => {
    if (keepEngaged) {
      return;
    }
    cancel();
    setState((prev) => ({
      ...prev,
      input: "",
      response: "",
      error: null,
    }));
    clearAttachedFiles();
  }, [cancel, keepEngaged, clearAttachedFiles]);

  const startNewConversation = useCallback(() => {
    stream.cancel();
    setState((prev) => ({
      ...prev,
      input: "",
      response: "",
      error: null,
      isLoading: false,
    }));
    clearAttachedFiles();
    invoke("new_conversation").catch((e) =>
      setState((prev) => ({ ...prev, error: `Failed to start a new conversation: ${e}` }))
    );
  }, [stream.cancel, clearAttachedFiles]);

  const onRemoveAllFiles = () => {
    clearAttachedFiles();
    setIsFilesPopoverOpen(false);
  };

  const handleKeyPress = (e: React.KeyboardEvent) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      if (!state.isLoading && state.input.trim()) {
        submit();
      }
    }
  };

  const isPopoverOpen =
    state.isLoading ||
    state.response !== "" ||
    state.error !== null ||
    keepEngaged;

  useEffect(() => {
    resizeWindow(
      isPopoverOpen || micOpen || messageHistoryOpen || isFilesPopoverOpen
    );
  }, [
    isPopoverOpen,
    micOpen,
    messageHistoryOpen,
    resizeWindow,
    isFilesPopoverOpen,
  ]);

  // Auto scroll to bottom when response updates
  useEffect(() => {
    if (
      !keepEngaged &&
      state.response &&
      scrollAreaRef.current &&
      safeLocalStorage.getItem(STORAGE_KEYS.AUTO_SCROLL) !== "false"
    ) {
      const scrollElement = scrollAreaRef.current.querySelector(
        "[data-radix-scroll-area-viewport]"
      );
      if (scrollElement) {
        scrollElement.scrollTo({
          top: scrollElement.scrollHeight,
          behavior: "smooth",
        });
      }
    }
  }, [state.response, keepEngaged]);

  // Keyboard arrow key support for scrolling
  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (!isPopoverOpen) return;

      const scrollElement = scrollAreaRef.current?.querySelector(
        "[data-radix-scroll-area-viewport]"
      ) as HTMLElement | null;

      if (!scrollElement) return;

      const scrollAmount = 100; // pixels to scroll

      if (e.key === "ArrowDown") {
        e.preventDefault();
        scrollElement.scrollBy({ top: scrollAmount, behavior: "smooth" });
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        scrollElement.scrollBy({ top: -scrollAmount, behavior: "smooth" });
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [isPopoverOpen]);

  // Keyboard shortcut for toggling keep engaged mode (Cmd+K / Ctrl+K)
  useEffect(() => {
    const handleToggleShortcut = (e: KeyboardEvent) => {
      if (!isPopoverOpen) return;

      if ((e.metaKey || e.ctrlKey) && e.key === "k") {
        e.preventDefault();
        setKeepEngaged((prev) => !prev);
        setTimeout(() => {
          inputRef.current?.focus();
        }, 100);
      }
    };

    window.addEventListener("keydown", handleToggleShortcut);
    return () => window.removeEventListener("keydown", handleToggleShortcut);
  }, [isPopoverOpen]);

  const toggleRecording = useCallback(() => setMicOpen((open) => !open), []);

  // register callbacks for global shortcuts
  useEffect(() => {
    globalShortcuts.registerAudioCallback(toggleRecording);
    globalShortcuts.registerInputRef(inputRef.current);
    globalShortcuts.registerAskCallback((prompt) => runTurn(prompt, []));
  }, [
    globalShortcuts.registerAudioCallback,
    globalShortcuts.registerInputRef,
    globalShortcuts.registerAskCallback,
    toggleRecording,
    runTurn,
    inputRef,
  ]);

  return {
    input: state.input,
    setInput,
    response: state.response,
    setResponse,
    isLoading: state.isLoading,
    error: state.error,
    attachedFiles,
    addFile: addAttachedFile,
    removeFile: removeAttachedFile,
    clearFiles: clearAttachedFiles,
    submit,
    cancel,
    reset,
    setState,
    micOpen,
    setMicOpen,
    currentConversationId: conversation?.id ?? null, // null: no turn yet
    conversationHistory: conversation?.messages ?? [],
    startNewConversation,
    messageHistoryOpen,
    setMessageHistoryOpen,
    handleFileSelect: handleAttachedFileSelect,
    handleKeyPress,
    handlePaste: handleAttachedPaste,
    isPopoverOpen,
    scrollAreaRef,
    resizeWindow,
    isFilesPopoverOpen,
    setIsFilesPopoverOpen,
    onRemoveAllFiles,
    inputRef,
    keepEngaged,
    setKeepEngaged,
  };
};
