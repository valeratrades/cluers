import { invoke } from "@tauri-apps/api/core";
import type { ChatConversation } from "@/types/completion";
import type { SystemPrompt } from "@/types/system-prompts";

// -- IPC-only types ----------------------------------------------------------
// `ChatConversation`, `ChatMessage` (in @/types/completion) and
// `SystemPrompt` (in @/types/system-prompts) are the canonical shapes —
// the Rust IPC schema mirrors them. Nothing else in this module needs to
// re-export them.

export interface ConversationSummary {
  id: string;
  title: string;
  createdAt: number;
  updatedAt: number;
  messageCount: number;
}

// -- chat history ------------------------------------------------------------

export function listConversationSummaries(): Promise<ConversationSummary[]> {
  return invoke("list_conversation_summaries");
}

export function loadConversation(id: string): Promise<ChatConversation> {
  return invoke("load_conversation", { id });
}

export function deleteConversation(id: string): Promise<void> {
  return invoke("delete_conversation", { id });
}

export function deleteAllConversations(): Promise<void> {
  return invoke("delete_all_conversations");
}

// -- system prompts ----------------------------------------------------------

export function listSystemPrompts(): Promise<SystemPrompt[]> {
  return invoke("list_system_prompts");
}

export function createSystemPrompt(
  name: string,
  prompt: string
): Promise<SystemPrompt> {
  return invoke("create_system_prompt", { name, prompt });
}

export function editSystemPrompt(
  id: number,
  name?: string,
  prompt?: string
): Promise<SystemPrompt> {
  return invoke("edit_system_prompt", { id, name, prompt });
}

export function deleteSystemPrompt(id: number): Promise<void> {
  return invoke("delete_system_prompt", { id });
}
