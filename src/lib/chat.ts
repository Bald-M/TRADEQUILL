import { Channel, invoke } from "@tauri-apps/api/core";
import type { AiProvider } from "@/lib/ai";

export interface ModelChoice {
  provider: AiProvider;
  model: string;
}

export interface ChatSession extends ModelChoice {
  id: number;
  title: string;
  createdAt: string;
  updatedAt: string;
}

export type ChatStatus = "complete" | "interrupted" | "truncated";

export interface ChatMessage {
  id: number;
  sessionId: number;
  role: "user" | "assistant";
  content: string;
  status: ChatStatus;
  provider: AiProvider | null;
  model: string | null;
  reportedModel: string | null;
  inputTokens: number | null;
  outputTokens: number | null;
  createdAt: string;
}

/** Once the user's message is stored, failures arrive here, with any partial reply saved. */
export interface SendResult {
  message: ChatMessage | null;
  error: string | null;
}

export function listChatSessions(): Promise<ChatSession[]> {
  return invoke<ChatSession[]>("list_chat_sessions");
}

export function createChatSession(choice: ModelChoice): Promise<ChatSession> {
  return invoke<ChatSession>("create_chat_session", { choice });
}

export function renameChatSession(
  id: number,
  title: string,
): Promise<ChatSession> {
  return invoke<ChatSession>("rename_chat_session", { id, title });
}

export function deleteChatSession(id: number): Promise<void> {
  return invoke("delete_chat_session", { id });
}

export function setChatSessionModel(
  id: number,
  choice: ModelChoice,
): Promise<ChatSession> {
  return invoke<ChatSession>("set_chat_session_model", { id, choice });
}

export function listChatMessages(sessionId: number): Promise<ChatMessage[]> {
  return invoke<ChatMessage[]>("list_chat_messages", { sessionId });
}

function textChannel(onText: (text: string) => void) {
  const channel = new Channel<string>();
  channel.onmessage = onText;
  return channel;
}

/** Rejects only when nothing was stored or sent. */
export function sendChatMessage(
  sessionId: number,
  content: string,
  choice: ModelChoice,
  onText: (text: string) => void,
): Promise<SendResult> {
  return invoke<SendResult>("send_chat_message", {
    input: { sessionId, content, choice },
    onText: textChannel(onText),
  });
}

/** Replaces the last reply, or answers a message whose reply failed. */
export function regenerateChatReply(
  sessionId: number,
  choice: ModelChoice,
  onText: (text: string) => void,
): Promise<SendResult> {
  return invoke<SendResult>("regenerate_chat_reply", {
    input: { sessionId, choice },
    onText: textChannel(onText),
  });
}

export function stopChatReply(): Promise<boolean> {
  return invoke<boolean>("stop_chat_reply");
}

export function chatReplyRunning(): Promise<boolean> {
  return invoke<boolean>("chat_reply_running");
}
