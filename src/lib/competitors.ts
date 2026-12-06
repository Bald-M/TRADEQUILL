import { invoke } from "@tauri-apps/api/core";
import { localDateValue } from "@/lib/business";
import type { AiSettings } from "@/lib/ai";
import type {
  AnswerGenerationMetadata,
  GeneratedAnswerPreview,
} from "@/lib/knowledge-answers";

export type SubjectRole = "own" | "direct" | "reference";
export type DimensionKind = "text" | "price";
export type CellStatus = "known" | "unknown" | "not-applicable";
export type EvidenceKind =
  | "verified"
  | "marketing"
  | "user-material"
  | "product-archive"
  | "search-snippet"
  | "web-page";
export type CellFlag = "ok" | "stale" | "archive-changed";

export interface Subject {
  role: SubjectRole;
  name: string;
  model: string;
  company: string;
  website: string;
  productId: number | null;
}

export interface Dimension {
  label: string;
  kind: DimensionKind;
}

export interface Evidence {
  kind: EvidenceKind;
  source: string;
  excerpt: string;
  observedOn: string;
  /** The search a "search-snippet" excerpt was quoted from; only in reports saved before
   *  search results stopped being stored. New snippet citations are refused. */
  searchId?: number | null;
  /** The saved page a "web-page" excerpt was quoted from. */
  pageId?: number | null;
}

export interface PriceTier {
  /** 0 while the field is empty; saving rejects it. */
  minQuantity: number;
  amount: string;
}

export interface Price {
  amount: string;
  currency: string;
  unit: string;
  minQuantity: number | null;
  terms: string;
  /** Further quantity tiers above `minQuantity`. */
  tiers?: PriceTier[];
}

export interface Cell {
  subject: number;
  dimension: number;
  status: CellStatus;
  value: string;
  price: Price | null;
  evidence: Evidence | null;
}

export interface Report {
  title: string;
  subjects: Subject[];
  dimensions: Dimension[];
  cells: Cell[];
  summary: string;
  openQuestions: string;
  /** Present when the summary started from an adopted model preview. */
  summaryGeneration?: AnswerGenerationMetadata | null;
  /** Fingerprint of the cells the adopted summary was generated from. */
  summaryBasis?: string | null;
  /** Fingerprint of the adopted preview text. */
  summaryDigest?: string | null;
}

export interface SummaryState {
  edited: boolean;
  outdated: boolean;
}

export interface CompetitorSummaryPreview extends GeneratedAnswerPreview {
  basis: string;
  bodyDigest: string;
}

export interface PriceCheck {
  dimension: number;
  comparable: boolean;
  reasons: string[];
}

export interface ReportView {
  id: number;
  revision: number;
  report: Report;
  cellFlags: CellFlag[];
  priceChecks: PriceCheck[];
  /** Present when the saved summary started from an adopted model preview. */
  summaryState: SummaryState | null;
  createdAt: string;
  updatedAt: string;
}

export interface ProductFact {
  label: string;
  value: string;
}

export const CURRENCIES = ["USD", "CNY", "EUR", "GBP", "JPY", "HKD"] as const;

export const roleLabels: Record<SubjectRole, string> = {
  own: "本方产品",
  direct: "直接竞品",
  reference: "参考对象",
};

export const statusLabels: Record<CellStatus, string> = {
  known: "已知",
  unknown: "未知",
  "not-applicable": "不适用",
};

export const evidenceLabels: Record<EvidenceKind, string> = {
  verified: "已核实事实",
  marketing: "营销自述",
  "user-material": "用户材料",
  "product-archive": "本方产品档案",
  "search-snippet": "搜索摘要（旧版引用，未读取网站）",
  "web-page": "网页正文（未核实）",
};

export const flagLabels: Record<Exclude<CellFlag, "ok">, string> = {
  stale: "来源超过 180 天，可能过期",
  "archive-changed": "产品档案已变化，与带入时不一致",
};

/** Suggested first dimensions; the user can rename, remove or add more. */
export const defaultDimensions: Dimension[] = [
  { label: "核心规格参数", kind: "text" },
  { label: "应用场景", kind: "text" },
  { label: "目标市场", kind: "text" },
  { label: "MOQ", kind: "text" },
  { label: "交期", kind: "text" },
  { label: "公开价格", kind: "price" },
  { label: "付款与贸易条件", kind: "text" },
  { label: "认证", kind: "text" },
];

export function newReport(): Report {
  return {
    title: "",
    subjects: [emptySubject("own"), { ...emptySubject("direct"), name: "" }],
    dimensions: defaultDimensions.map((d) => ({ ...d })),
    cells: [],
    summary: "",
    openQuestions: "",
  };
}

export function emptySubject(role: SubjectRole): Subject {
  return {
    role,
    name: "",
    model: "",
    company: "",
    website: "",
    productId: null,
  };
}

export function subjectLabel(subject: Subject): string {
  return [subject.name, subject.model].filter(Boolean).join(" ") || "未命名";
}

export function priceText(price: Price): string {
  const quantity =
    price.minQuantity === null ? "起订量未知" : `≥ ${price.minQuantity}`;
  // A tier still being filled in is not shown as zero.
  const tiers = (price.tiers ?? [])
    .filter((t) => t.minQuantity > 0 && t.amount.trim())
    .map((t) => `；≥ ${t.minQuantity}：${price.currency} ${t.amount}`)
    .join("");
  return `${price.currency} ${price.amount} / ${price.unit}（${quantity}，${price.terms}）${tiers}`;
}

export function cellText(cell: Cell | undefined): string {
  if (!cell) return "未填写";
  if (cell.status !== "known") return statusLabels[cell.status];
  return cell.price ? priceText(cell.price) : cell.value;
}

/** Removes a subject or dimension and renumbers the cells that point past it. */
export function removeAxis(
  report: Report,
  axis: "subject" | "dimension",
  index: number,
): Report {
  const cells = report.cells
    .filter((cell) => cell[axis] !== index)
    .map((cell) =>
      cell[axis] > index ? { ...cell, [axis]: cell[axis] - 1 } : cell,
    );
  return axis === "subject"
    ? {
        ...report,
        subjects: report.subjects.filter((_, i) => i !== index),
        cells,
      }
    : {
        ...report,
        dimensions: report.dimensions.filter((_, i) => i !== index),
        cells,
      };
}

function escapeCell(text: string): string {
  return text.replace(/\\/g, "\\\\").replace(/\|/g, "\\|").replace(/\n/g, " ");
}

/** Plain Markdown for copying. Copies saved text only; it adds no conclusions. */
/** How an adopted model summary relates to the saved report, in words. */
export function summaryProvenance(state: SummaryState | null | undefined) {
  if (!state) return "状态未知，需人工核对";
  const parts = [state.edited ? "已经人工修改" : "采用后未经人工修改"];
  if (state.outdated) parts.push("生成后单元格已有改动，需重新核对");
  return parts.join("，");
}

export function reportMarkdown(view: ReportView): string {
  const { report } = view;
  const notes: string[] = [];
  const header = `| 对比项 | ${report.subjects
    .map((s) => `${escapeCell(subjectLabel(s))}（${roleLabels[s.role]}）`)
    .join(" | ")} |`;
  const divider = `|${" --- |".repeat(report.subjects.length + 1)}`;
  const rows = report.dimensions.map((dimension, d) => {
    const cells = report.subjects.map((_, s) => {
      const index = report.cells.findIndex(
        (c) => c.subject === s && c.dimension === d,
      );
      const cell = report.cells[index];
      let text = escapeCell(cellText(cell));
      if (cell?.evidence) {
        notes.push(
          `- [${notes.length + 1}] ${evidenceLabels[cell.evidence.kind]}｜${cell.evidence.source}｜${cell.evidence.observedOn}｜摘录：${cell.evidence.excerpt.replace(/\n/g, " ")}`,
        );
        text += ` [${notes.length}]`;
      }
      const flag = view.cellFlags[index];
      if (flag && flag !== "ok") text += `（${flagLabels[flag]}）`;
      return text;
    });
    return `| ${escapeCell(dimension.label)} | ${cells.join(" | ")} |`;
  });
  const checks = view.priceChecks.map(
    (check) =>
      `- ${report.dimensions[check.dimension]?.label}：${
        check.comparable
          ? "条件一致，可直接对照（平台不做高低排名）"
          : `不可直接比较：${check.reasons.join("")}`
      }`,
  );
  return [
    `# ${report.title}`,
    "",
    report.summaryGeneration
      ? `人工整理的竞品对比；差异摘要由模型辅助起草，${summaryProvenance(view.summaryState)}。每个已知单元格附来源。`
      : "人工整理的竞品对比，未经 AI 生成；每个已知单元格附来源。",
    "",
    "## 对象",
    ...report.subjects.map(
      (s) =>
        `- ${subjectLabel(s)}（${roleLabels[s.role]}）${s.company ? `｜企业：${s.company}` : ""}${s.website ? `｜网址：${s.website}` : ""}`,
    ),
    "",
    header,
    divider,
    ...rows,
    "",
    ...(checks.length ? ["## 价格可比性", ...checks, ""] : []),
    "## 来源",
    ...(notes.length ? notes : ["- （无）"]),
    "",
    report.summaryGeneration
      ? `## 差异摘要（模型辅助、人工核对：${report.summaryGeneration.model} · 生成于 ${report.summaryGeneration.generatedAt}）`
      : "## 差异摘要（人工）",
    report.summary || "（未填写）",
    "",
    "## 待核实问题",
    report.openQuestions || "（无）",
  ].join("\n");
}

export async function listCompetitorReports(): Promise<ReportView[]> {
  return invoke<ReportView[]>("list_competitor_reports");
}

export async function saveCompetitorReport(input: {
  id: number | null;
  expectedRevision: number | null;
  requestKey: string;
  report: Report;
}): Promise<ReportView> {
  return invoke<ReportView>("save_competitor_report", { input });
}

export async function deleteCompetitorReport(reportId: number): Promise<void> {
  return invoke("delete_competitor_report", { reportId });
}

/** Summarises the saved revision of a report; the reply is a preview, never saved. */
export async function generateCompetitorSummary(input: {
  id: number;
  expectedRevision: number;
  expectedSettings: AiSettings;
}): Promise<CompetitorSummaryPreview> {
  return invoke<CompetitorSummaryPreview>("generate_competitor_summary", {
    input,
  });
}

/** One public search of this run, held in memory only; results are plain text and never opened. */
export interface CompetitorSearch {
  id: number;
  name: string;
  model: string;
  company: string;
  query: string;
  retrievedAt: string;
  results: {
    title: string;
    url: string;
    description: string;
    /** A platform or directory page, not one company's own site. */
    directory: boolean;
  }[];
  omittedResults: number;
}

export interface SearchSubject {
  name: string;
  model: string;
  company: string;
}

/** The query the platform would send for a subject; shown before sending. */
export async function previewCompetitorQuery(
  subject: SearchSubject,
): Promise<string> {
  return invoke<string>("preview_competitor_query", { subject });
}

/** Sends the reviewed query to the configured public search; results are not saved. */
export async function searchCompetitor(input: {
  subject: SearchSubject;
  query: string;
}): Promise<CompetitorSearch> {
  return invoke<CompetitorSearch>("search_competitor", { input });
}

export async function listCompetitorSearches(): Promise<CompetitorSearch[]> {
  return invoke<CompetitorSearch[]>("list_competitor_searches");
}

/** The text of one public page the user had the app read. */
export interface CompetitorPage {
  id: number;
  name: string;
  model: string;
  company: string;
  url: string;
  title: string;
  text: string;
  truncated: boolean;
  /** A platform or directory page, not one company's own site. */
  directory: boolean;
  retrievedAt: string;
}

/** Visits the reviewed address and saves the page's text. */
export async function readCompetitorPage(input: {
  subject: SearchSubject;
  url: string;
  requestId: string;
}): Promise<CompetitorPage> {
  return invoke<CompetitorPage>("read_competitor_page", { input });
}

export async function cancelPageRead(requestId: string): Promise<boolean> {
  return invoke<boolean>("cancel_page_read", { requestId });
}

export async function listCompetitorPages(
  subject: SearchSubject,
): Promise<CompetitorPage[]> {
  return invoke<CompetitorPage[]>("list_competitor_pages", { subject });
}

/** Local calendar date of a search, used as the date of evidence quoted from it. */
export function searchDate(retrievedAt: string) {
  return localDateValue(new Date(retrievedAt));
}

export async function getCompetitorProductFacts(
  productId: number,
): Promise<ProductFact[]> {
  return invoke<ProductFact[]>("competitor_product_facts", { productId });
}
