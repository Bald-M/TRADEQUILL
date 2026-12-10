import { invoke } from "@tauri-apps/api/core";

/** 选品看板状态列（需求-01 第 4.2 节），顺序即看板列顺序。 */
export const STAGES = [
  ["pending", "待领取"],
  ["screening", "初筛中"],
  ["pricing", "待补价"],
  ["shortlisted", "简化表完成"],
  ["reporting", "报告生成中"],
  ["reviewing", "待评审"],
  ["kept", "已留"],
  ["dropped", "已砍"],
  ["undecided", "待定"],
  ["vetting", "排雷中"],
  ["finalized", "定款"],
] as const;

export type Stage = (typeof STAGES)[number][0];
export type Hold = "paused" | "cancelled" | "exception";
export type ExceptionKind =
  "sourceError" | "quotaExhausted" | "dataMissing" | "rateExpired";
export type Source = "category" | "keyword" | "asin";

export const stageLabels = Object.fromEntries(STAGES) as Record<Stage, string>;

export const exceptionLabels: Record<ExceptionKind, string> = {
  sourceError: "数据源报错",
  quotaExhausted: "次数不足",
  dataMissing: "数据缺失",
  rateExpired: "费率过期",
};

export const sourceLabels: Record<Source, string> = {
  category: "类目节点",
  keyword: "关键词",
  asin: "竞品 ASIN",
};

export interface SelectionInput {
  source: Source;
  value: string;
}

export interface BoardCard {
  id: string;
  title: string;
  input: SelectionInput;
  status: Stage;
  hold: Hold | null;
  exception: ExceptionKind | null;
  holdNote: string | null;
  assignee: string | null;
  agent: string | null;
  version: number;
  updatedBy: string;
  updatedAt: string;
  candidates: number;
  p2Pending: number;
}

export type QuotaEstimate =
  | {
      kind: "ready";
      units: string;
      paramId: string;
      paramVersion: number;
      effectiveFrom: string;
    }
  | { kind: "unavailable"; reason: string };

export type TaskAction =
  | { action: "assign"; assignee: string | null; agent: string | null }
  | { action: "pause" }
  | { action: "resume" }
  | { action: "cancel" }
  | { action: "rerun" }
  | { action: "resolveException" };

export interface NewSelectionTask {
  input: SelectionInput;
  assignee: string | null;
  agent: string | null;
}

export function listBoard(): Promise<BoardCard[]> {
  return invoke<BoardCard[]>("list_ops_board");
}

export function estimateQuota(source: Source): Promise<QuotaEstimate> {
  return invoke<QuotaEstimate>("estimate_ops_task_quota", { source });
}

export function createSelectionTask(task: NewSelectionTask): Promise<unknown> {
  return invoke("create_ops_task", {
    input: {
      module: "selection",
      input: task.input,
      assignee: task.assignee,
      agent: task.agent,
    },
  });
}

export function actOnTask(
  card: Pick<BoardCard, "id" | "version">,
  action: TaskAction,
): Promise<unknown> {
  return invoke("update_ops_task", {
    input: { id: card.id, version: card.version, ...action },
  });
}

/** 操作人编号转成界面文字；#71 团队登录前本机操作人记为 human:local。 */
export function actorLabel(actor: string) {
  if (actor === "human:local") return "本机";
  if (actor === "platform") return "平台";
  return actor.replace(/^agent:/, "Agent ").replace(/^human:/, "");
}

export function errorText(error: unknown) {
  return typeof error === "string"
    ? error
    : error instanceof Error
      ? error.message
      : "操作失败，请重试。";
}
