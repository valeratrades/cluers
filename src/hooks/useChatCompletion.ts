import { useState, useCallback, useRef } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useApp } from "@/contexts";
import { safeLocalStorage } from "@/lib";
import type { AttachedFile, ChatMessage } from "@/types";
import { STORAGE_KEYS } from "@/config";
import { useScreenshots, useStream } from "./useCompletionCore";

interface ChatCompletionState {
  input: string;
  isLoading: boolean;
  error: string | null;
}

/** Chat in a saved conversation: sending makes it Rust's current one, which records the turn. */
export const useChatCompletion = (conversationId: string) => {
  const {
    attachedFiles,
    removeAttachedFile,
    clearAttachedFiles,
    handleAttachedFileSelect,
    handleAttachedPaste,
    isFilesPopoverOpen,
    setIsFilesPopoverOpen,
  } = useApp();
  const stream = useStream();

  const [state, setState] = useState<ChatCompletionState>({
    input: "",
    isLoading: false,
    error: null,
  });
  const [micOpen, setMicOpen] = useState(false);
  const [isRecording, setIsRecording] = useState(false);
  const [pending, setPending] = useState<ChatMessage[]>([]); // the turn in flight, until Rust records it

  const inputRef = useRef<HTMLTextAreaElement | null>(null);
  const messagesEndRef = useRef<HTMLDivElement>(null);

  const scrollToBottom = () => {
    if (safeLocalStorage.getItem(STORAGE_KEYS.AUTO_SCROLL) !== "false") {
      messagesEndRef.current?.scrollIntoView({ behavior: "smooth" });
    }
  };

  const setInput = useCallback((value: string) => {
    setState((prev) => ({ ...prev, input: value }));
  }, []);

  const runTurn = useCallback(
    async (message: string, files: AttachedFile[]) => {
      const user: ChatMessage = {
        id: "pending_user",
        role: "user",
        content: message,
        timestamp: Date.now(),
        attachedFiles: files.length > 0 ? files : undefined,
      };
      setPending([user]);
      setState((prev) => ({ ...prev, input: "", isLoading: true, error: null }));
      setTimeout(scrollToBottom, 100);

      let text = "";
      try {
        await invoke("open_conversation", { id: conversationId });
        const full = await stream.run({ message, attachedFiles: files }, (d) => {
          text += d;
          setPending([
            user,
            { id: "pending_assistant", role: "assistant", content: text, timestamp: Date.now() },
          ]);
          scrollToBottom();
        });
        setPending([]);
        if (full === null) return;
        setState((prev) => ({ ...prev, isLoading: false }));
        setTimeout(() => inputRef.current?.focus(), 100);
      } catch (e) {
        setPending([]);
        setState((prev) => ({
          ...prev,
          input: message,
          isLoading: false,
          error: e instanceof Error ? e.message : String(e),
        }));
      }
    },
    [stream.run, conversationId]
  );

  const submit = useCallback(
    async (speechText?: string) => {
      const text = speechText || state.input;
      if (!text.trim()) return;
      const files = attachedFiles;
      clearAttachedFiles();
      await runTurn(text, files);
    },
    [state.input, attachedFiles, clearAttachedFiles, runTurn]
  );

  const screenshots = useScreenshots((prompt) => runTurn(prompt, []));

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

  return {
    input: state.input,
    setInput,
    isLoading: state.isLoading,
    error: state.error,
    attachedFiles,
    removeFile: removeAttachedFile,
    submit,
    isRecording,
    setIsRecording,
    micOpen,
    setMicOpen,
    handleFileSelect: handleAttachedFileSelect,
    handleKeyPress,
    handlePaste: handleAttachedPaste,
    isFilesPopoverOpen,
    setIsFilesPopoverOpen,
    onRemoveAllFiles,
    inputRef,
    screenshots,
    messagesEndRef,
    pending,
  };
};
