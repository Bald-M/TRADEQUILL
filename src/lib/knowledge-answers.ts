import { invoke } from "@tauri-apps/api/core";
import type { AiProvider, AiSettings } from "./ai";

export interface AnswerGenerationMetadata {
  provider: AiProvider;
  model: string;
  reportedModel: string | null;
  endpoint: string;
  generatedAt: string;
  inputTokens: number | null;
  outputTokens: number | null;
}

export interface GeneratedAnswerPreview {
  body: string;
  generation: AnswerGenerationMetadata;
}

export interface AnswerGenerationInput {
  question: string;
  scope: AnswerScope;
  citations: CitationSelection[];
  expectedSettings: AiSettings;
}

export function generateKnowledgeAnswer(
  input: AnswerGenerationInput,
): Promise<GeneratedAnswerPreview> {
  return invoke("generate_knowledge_answer", { input });
}

export interface AnswerScope {
  productIds: number[];
  documentIds: number[];
  includeGeneral: boolean;
}

export type AnswerReference =
  | { kind: "product"; productId: number; field: string }
  | { kind: "document"; documentId: number; version: number; page: number };

export interface AnswerSource {
  reference: AnswerReference;
  fingerprint: string;
  title: string;
  text: string;
  source: string;
  conflictNote: string;
  updatedAt: string;
}

export interface CitationSelection {
  reference: AnswerReference;
  fingerprint: string;
  quote: string;
}

export interface AnswerCitation extends CitationSelection {
  title: string;
  source: string;
  capturedAt: string;
  conflictNote: string;
}

export type ReferenceState =
  "current" | "deleted" | "archived" | "old-version" | "changed" | "missing";

export const referenceStateLabels: Record<ReferenceState, string> = {
  current: "原文一致",
  deleted: "来源已删除",
  archived: "来源已归档",
  "old-version": "旧版本，需核对",
  changed: "产品字段已变化",
  missing: "来源或字段不存在",
};

export interface KnowledgeAnswer {
  id: number;
  revision: number;
  origin: "manual";
  generation?: AnswerGenerationMetadata | null;
  question: string;
  body: string;
  scope: AnswerScope;
  citations: AnswerCitation[];
  referenceStates: ReferenceState[];
  createdAt: string;
  updatedAt: string;
}

export interface AnswerInput {
  generation?: AnswerGenerationMetadata | null;
  id: number | null;
  expectedRevision: number | null;
  requestKey: string;
  question: string;
  body: string;
  scope: AnswerScope;
  citations: CitationSelection[];
}

export interface LocatedAnswerSource {
  state: ReferenceState;
  title: string;
  quote: string;
  text: string | null;
}

export function referenceKey(ref: AnswerReference) {
  return ref.kind === "product"
    ? `product/${ref.productId}/${ref.field}`
    : `document/${ref.documentId}/${ref.version}/${ref.page}`;
}

export function findAnswerSources(question: string, scope: AnswerScope) {
  return invoke<{ sources: AnswerSource[]; reachedLimit: boolean }>(
    "find_answer_sources",
    { input: { question, scope } },
  );
}

export function listKnowledgeAnswers(): Promise<KnowledgeAnswer[]> {
  return invoke("list_knowledge_answers");
}

export function saveKnowledgeAnswer(
  input: AnswerInput,
): Promise<KnowledgeAnswer> {
  return invoke("save_knowledge_answer", { input });
}

export function locateAnswerSource(
  answerId: number,
  citationIndex: number,
): Promise<LocatedAnswerSource> {
  return invoke("locate_answer_source", { answerId, citationIndex });
}

export function deleteKnowledgeAnswer(answerId: number): Promise<void> {
  return invoke("delete_knowledge_answer", { answerId });
}

export function answerCopyText(answer: KnowledgeAnswer) {
  return [
    `问题：${answer.question}`,
    answer.generation
      ? `模型辅助、人工核对草稿（不构成商业承诺）\n模型：${answer.generation.model}（服务返回 ${answer.generation.reportedModel ?? "未提供"}） · 生成时间 ${answer.generation.generatedAt}`
      : "人工问答草稿（未使用模型生成，不构成商业承诺）",
    answer.body,
    "来源：",
    ...answer.citations.map(
      (citation, index) =>
        `[${index + 1}] ${citation.title} · ${referenceStateLabels[answer.referenceStates[index]]}\n${citation.quote}\n${citation.source || "未填写来源说明"} · 保存时核对 ${citation.capturedAt}`,
    ),
  ].join("\n\n");
}
