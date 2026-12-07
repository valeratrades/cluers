// LLM IPC wrapper. The only TS module that talks to the Rust `llm::*`
// command surface. Streaming uses Tauri 2 `Channel<T>` — no events, no
// polling. Cancellation is by per-request UUID via `cancelChat`.

import { Channel, invoke } from "@tauri-apps/api/core";
import type { AttachedFile, ProviderKind } from "@/types";

interface HistoryMessage {
  role: "user" | "assistant" | "system";
  content: string;
}

export interface StreamChatRequest {
  message: string;
  history: HistoryMessage[];
  attachedFiles: AttachedFile[];
  requestId: string;
}

type StreamChunk =
  | { kind: "chunk"; delta: string }
  | { kind: "done"; fullResponse: string; requestId: string };

type Msg = StreamChunk | { kind: "failed"; error: unknown };

export function generateRequestId(): string {
  // Browser crypto.randomUUID is available in Tauri's webview.
  return crypto.randomUUID();
}

/**
 * Stream an LLM chat turn. The generator yields token deltas as they
 * arrive and returns when the stream completes. Any failure, including
 * the command rejecting before streaming (e.g. duplicate `requestId`),
 * is thrown. Cancellation is by calling `cancelChat(request.requestId)`
 * from another async context.
 */
export async function* streamChat(
  request: StreamChatRequest
): AsyncGenerator<string, void, void> {
  const channel = new Channel<StreamChunk>();
  const queue: Msg[] = [];
  let pending: ((msg: Msg) => void) | null = null;
  const deliver = (msg: Msg) => {
    if (pending) {
      const resolve = pending;
      pending = null;
      resolve(msg);
    } else {
      queue.push(msg);
    }
  };
  channel.onmessage = deliver;
  invoke("stream_chat", { request, channel }).catch((error) =>
    deliver({ kind: "failed", error }) // unread if the consumer abandoned the stream
  );

  while (true) {
    const msg: Msg = queue.length
      ? queue.shift()!
      : await new Promise<Msg>((r) => {
          pending = r;
        });
    if (msg.kind === "chunk") {
      yield msg.delta;
    } else if (msg.kind === "done") {
      return;
    } else {
      throw new Error(String(msg.error));
    }
  }
}

/**
 * Idempotent: unknown/finished ids are a no-op. Rejects only on IPC
 * failure (a bug) — do not catch.
 */
export function cancelChat(requestId: string): Promise<void> {
  return invoke("cancel_chat", { requestId });
}

// -- Provider secrets --------------------------------------------------------

export function setProviderSecret(
  kind: ProviderKind,
  providerId: string,
  name: string,
  value: string
): Promise<void> {
  return invoke("set_provider_secret", { kind, providerId, name, value });
}

export function listProviderSecretNames(
  kind: ProviderKind,
  providerId: string
): Promise<string[]> {
  return invoke("list_provider_secret_names", { kind, providerId });
}

export function deleteProviderSecret(
  kind: ProviderKind,
  providerId: string,
  name: string
): Promise<void> {
  return invoke("delete_provider_secret", { kind, providerId, name });
}

export function deleteAllProviderSecrets(
  kind: ProviderKind,
  providerId: string
): Promise<void> {
  return invoke("delete_all_provider_secrets", { kind, providerId });
}
