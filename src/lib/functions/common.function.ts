/**
 * Derive a conversation title from the first user message.
 * Currently a trim; lives here next to other small text helpers.
 */
export function generateConversationTitle(userMessage: string): string {
  return userMessage.trim();
}
