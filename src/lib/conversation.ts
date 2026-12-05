import { invoke } from "@tauri-apps/api/core";
import type { AiSettings } from "@/lib/ai";
import type { GeneratedAnswerPreview } from "@/lib/knowledge-answers";

export const MAX_DIALOGUE_CHARS = 12000;
export const MAX_BACKGROUND_CHARS = 2000;

export interface ConversationDraft {
  dialogue: string;
  background: string;
  customerId: number | null;
  inquiryId: number | null;
  includeInquiry: boolean;
  /** The analysis the user adopted and edited; the basis for a reply draft later. */
  analysis: string;
}

export function emptyConversation(): ConversationDraft {
  return {
    dialogue: "",
    background: "",
    customerId: null,
    inquiryId: null,
    includeInquiry: false,
    analysis: "",
  };
}

// Kept in memory only: it survives switching pages but not closing the app, and is
// never written to disk.
let memory = emptyConversation();

export function rememberedConversation(): ConversationDraft {
  return memory;
}

export function rememberConversation(draft: ConversationDraft) {
  memory = draft;
}

/** Sends the reviewed conversation once; the reply is a preview and nothing is saved. */
export async function analyzeConversation(input: {
  dialogue: string;
  background: string;
  customerId: number | null;
  inquiryId: number | null;
  includeInquiry: boolean;
  expectedSettings: AiSettings;
}): Promise<GeneratedAnswerPreview> {
  return invoke<GeneratedAnswerPreview>("analyze_conversation", { input });
}
