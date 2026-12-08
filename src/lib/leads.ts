import { invoke } from "@tauri-apps/api/core";
import type { AiSettings } from "@/lib/ai";
import type {
  AnswerGenerationMetadata,
  GeneratedAnswerPreview,
} from "@/lib/knowledge-answers";

export type BuyerType =
  | "any"
  | "importer"
  | "distributor"
  | "wholesaler"
  | "retailer"
  | "manufacturer";
export type CandidateStatus = "saved" | "ignored";

export interface LeadCriteria {
  product: string;
  country: string;
  buyerType: BuyerType;
  exclusions: string[];
}

export interface LeadResult {
  title: string;
  url: string;
  description: string;
}

export interface CustomerMatch {
  customerId: number;
  customerName: string;
  reasons: string[];
}

export interface PoolState {
  candidateId: number;
  status: CandidateStatus;
  /** Equal to the domain while no name has been confirmed. */
  name: string;
}

export interface ResultGroup {
  domain: string;
  results: LeadResult[];
  customerMatches: CustomerMatch[];
  pool: PoolState | null;
  directory: boolean;
  /** First result title as plain text, at most 120 characters. */
  suggestedName: string;
}

/** A search of this run; results are held in memory only and never saved. */
export interface LeadSearch {
  id: number;
  criteria: LeadCriteria;
  query: string;
  retrievedAt: string;
  groups: ResultGroup[];
  omittedResults: number;
  /** Results dropped by the platform because they contain an exclusion word. */
  excludedResults: number;
}

export interface LeadSearchSummary {
  id: number;
  query: string;
  retrievedAt: string;
  domains: number;
}

/** A source the user verified and added; `retrievedAt` is the day they saw it. */
export interface LeadEvidence extends LeadResult {
  retrievedAt: string;
  query: string;
  manual?: boolean;
}

export interface LeadSourceInput {
  title: string;
  url: string;
  excerpt: string;
  observedOn: string;
}

export interface LeadCandidate {
  id: number;
  domain: string;
  name: string;
  status: CandidateStatus;
  /** Every source the user added, newest first; search results are never kept. */
  manualSources: LeadEvidence[];
  customerMatches: CustomerMatch[];
  /** Target of the search the lead was last saved from, not a claim about the company. */
  searchProfile: LeadCriteria | null;
  createdAt: string;
  updatedAt: string;
}

export const buyerTypeLabels: Record<BuyerType, string> = {
  any: "不限",
  importer: "进口商",
  distributor: "分销商",
  wholesaler: "批发商",
  retailer: "零售商",
  manufacturer: "生产商",
};

export function emptyCriteria(): LeadCriteria {
  return { product: "", country: "", buyerType: "importer", exclusions: [] };
}

/** "a, b，c" → ["a","b","c"]; the backend trims and validates again. */
export function parseExclusions(text: string): string[] {
  return text
    .split(/[,，]/)
    .map((word) => word.trim())
    .filter(Boolean);
}

export function formatTime(value: string): string {
  return value.slice(0, 16).replace("T", " ");
}

export async function getLeadCountries(): Promise<[string, string][]> {
  return invoke<[string, string][]>("lead_countries");
}

export async function previewLeadQuery(
  criteria: LeadCriteria,
): Promise<string> {
  return invoke<string>("preview_lead_query", { criteria });
}

export async function searchLeads(input: {
  criteria: LeadCriteria;
  query: string;
}): Promise<LeadSearch> {
  return invoke<LeadSearch>("search_leads", { input });
}

export async function listLeadSearches(): Promise<LeadSearchSummary[]> {
  return invoke<LeadSearchSummary[]>("list_lead_searches");
}

export async function getLeadSearch(searchId: number): Promise<LeadSearch> {
  return invoke<LeadSearch>("get_lead_search", { searchId });
}

/** `name` is the company name the user confirmed; required to save a new lead. */
export async function markLeadCandidate(
  searchId: number,
  domain: string,
  status: CandidateStatus,
  name?: string,
): Promise<LeadCandidate> {
  return invoke<LeadCandidate>("mark_lead_candidate", {
    searchId,
    domain,
    status,
    name: name ?? null,
  });
}

export async function setLeadCandidateStatus(
  candidateId: number,
  status: CandidateStatus,
  name?: string,
): Promise<LeadCandidate> {
  return invoke<LeadCandidate>("set_lead_candidate_status", {
    candidateId,
    status,
    name: name ?? null,
  });
}

export async function listLeadCandidates(): Promise<LeadCandidate[]> {
  return invoke<LeadCandidate[]>("list_lead_candidates");
}

// ---- Lead evaluation (#22) ----

export type Dimension = "product" | "market" | "buyer-type" | "verifiable";
export type FindingStatus =
  "matched" | "unknown" | "conflict" | "not-applicable";
export type Grade = "a" | "b" | "c" | "needs-verification";
export type Priority = "high" | "normal" | "low";
export type LinkMode = "created" | "linked";

export interface Citation {
  evidenceIndex: number;
  title: string;
  url: string;
  retrievedAt: string;
  excerpt: string;
  manual?: boolean;
}

export interface Finding {
  dimension: Dimension;
  label: string;
  weight: number;
  status: FindingStatus;
  explanation: string;
  citations: Citation[];
}

export interface Assessment {
  ruleVersion: string;
  findings: Finding[];
  matchScore: number;
  evidenceScore: number;
  grade: Grade;
  conflicts: string[];
  nextSteps: string[];
}

export interface RuleSet {
  version: string;
  weights: [Dimension, string, number][];
  thresholds: string[];
  missing: string;
}

export interface Review {
  priority: Priority;
  reason: string;
  note: string;
  updatedAt: string;
}

export interface CustomerLink {
  customerId: number;
  customerName: string;
  mode: LinkMode;
  linkedAt: string;
}

export interface LeadReview {
  candidateId: number;
  /** A stored evaluation could not be read; never use a search target as its replacement. */
  evaluationError: string | null;
  evaluation: {
    profile: LeadCriteria;
    assessment: Assessment;
    evaluatedAt: string;
    stale: boolean;
  } | null;
  review: Review | null;
  /** An adopted model brief, kept apart from the human note. */
  brief: SavedBrief | null;
  link: CustomerLink | null;
}

export interface SavedBrief {
  body: string;
  generation: AnswerGenerationMetadata;
  evaluatedAt: string;
  edited: boolean;
  outdated: boolean;
  updatedAt: string;
}

export interface LeadBriefPreview extends GeneratedAnswerPreview {
  bodyDigest: string;
}

export interface CustomerDraft {
  id: null;
  name: string;
  company: string;
  email: string;
  phone: string;
  country: string;
  source: string;
  notes: string;
}

export interface ConversionPreview {
  candidate: LeadCandidate;
  draft: CustomerDraft;
  duplicates: CustomerMatch[];
  link: CustomerLink | null;
}

export const gradeLabels: Record<Grade, string> = {
  a: "A 级",
  b: "B 级",
  c: "C 级",
  "needs-verification": "待核实",
};

export const statusLabels: Record<FindingStatus, string> = {
  matched: "符合",
  unknown: "未知/待核实",
  conflict: "矛盾",
  "not-applicable": "画像未设定",
};

export const priorityLabels: Record<Priority, string> = {
  high: "优先跟进",
  normal: "正常",
  low: "暂缓",
};

export async function getLeadRules(): Promise<RuleSet> {
  return invoke<RuleSet>("lead_rules");
}

export async function getLeadDefaultProfile(
  candidateId: number,
): Promise<LeadCriteria | null> {
  return invoke<LeadCriteria | null>("lead_default_profile", { candidateId });
}

export async function evaluateLead(
  candidateId: number,
  profile: LeadCriteria,
): Promise<LeadReview> {
  return invoke<LeadReview>("evaluate_lead", { candidateId, profile });
}

export interface LeadQueryPreview extends GeneratedAnswerPreview {
  criteria: LeadCriteria;
  /** Parts of the request the conditions cannot express. */
  unresolved: string[];
}

/** Reads search conditions out of a plain-language request; sends and saves nothing else. */
export async function parseLeadRequest(input: {
  request: string;
  expectedSettings: AiSettings;
}): Promise<LeadQueryPreview> {
  return invoke<LeadQueryPreview>("parse_lead_request", { input });
}

/** A model-drafted verification brief for the current evaluation; never saved by itself. */
export async function generateLeadBrief(input: {
  candidateId: number;
  expectedEvaluatedAt: string;
  expectedSettings: AiSettings;
}): Promise<LeadBriefPreview> {
  return invoke<LeadBriefPreview>("generate_lead_brief", { input });
}

export async function saveLeadBrief(
  candidateId: number,
  input: {
    body: string;
    generation: AnswerGenerationMetadata;
    evaluatedAt: string;
    /** The adopted preview's digest; null keeps the stored one when saving edits. */
    adoptedDigest: string | null;
  },
): Promise<LeadReview> {
  return invoke<LeadReview>("save_lead_brief", { candidateId, input });
}

export async function clearLeadBrief(candidateId: number): Promise<LeadReview> {
  return invoke<LeadReview>("clear_lead_brief", { candidateId });
}

export async function listLeadReviews(): Promise<LeadReview[]> {
  return invoke<LeadReview[]>("list_lead_reviews");
}

export interface LeadSourceChange {
  candidate: LeadCandidate;
  review: LeadReview;
}

export async function addLeadSource(
  candidateId: number,
  input: LeadSourceInput,
): Promise<LeadSourceChange> {
  return invoke<LeadSourceChange>("add_lead_source", { candidateId, input });
}

export async function deleteLeadSource(
  candidateId: number,
  source: LeadEvidence,
): Promise<LeadSourceChange> {
  return invoke<LeadSourceChange>("delete_lead_source", {
    candidateId,
    source,
  });
}

export async function saveLeadReview(
  candidateId: number,
  input: { priority: Priority; reason: string; note: string },
): Promise<LeadReview> {
  return invoke<LeadReview>("save_lead_review", { candidateId, input });
}

export async function previewLeadConversion(
  candidateId: number,
): Promise<ConversionPreview> {
  return invoke<ConversionPreview>("preview_lead_conversion", { candidateId });
}

export async function convertLead(
  candidateId: number,
  input:
    | { mode: "create"; customer: CustomerDraft }
    | { mode: "link"; customerId: number },
): Promise<LeadReview> {
  return invoke<LeadReview>("convert_lead", { candidateId, input });
}
