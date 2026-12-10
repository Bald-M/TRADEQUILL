import { invoke, isTauri } from "@tauri-apps/api/core";

export type Client = "claude-code" | "codex" | "dsh";
export type Permission = "read" | "read-submit";
export type AgentStatus = "active" | "disabled";
export type Platform = "macos" | "windows";
export type AuditResult = "ok" | "denied" | "error";

export type ServiceState =
  | { kind: "running"; port: number }
  | { kind: "stopped" }
  | { kind: "failed"; port: number; reason: string };

export interface AgentRecord {
  id: string;
  name: string;
  client: Client;
  platform: Platform;
  permission: Permission;
  status: AgentStatus;
  lastCallAt: string | null;
  createdAt: string;
}

export interface AuditRecord {
  at: string;
  agentName: string | null;
  tool: string;
  result: AuditResult;
  reason: string | null;
  durationMs: number;
}

export interface AgentOverview {
  service: ServiceState;
  port: number;
  platform: Platform;
  agents: AgentRecord[];
  audit: AuditRecord[];
}

export interface NewAgentInput {
  name: string;
  client: Client;
  permission: Permission;
}

/** The token is shown once; callers must not keep it after the dialog closes. */
export interface CreatedAgent {
  agent: AgentRecord;
  token: string;
}

export interface ProbeReport {
  name: string;
  permission: Permission;
  elapsedMs: number;
}

export interface SourceStatus {
  credentialStored: boolean;
  credentialError: string | null;
  endpoint: string;
}

export interface ToolsReport {
  toolCount: number;
  sample: string[];
  elapsedMs: number;
}

export const CLIENT_LABELS: Record<Client, string> = {
  "claude-code": "Claude Code",
  codex: "Codex",
  dsh: "DeepSeek Harness",
};

export const PLATFORM_LABELS: Record<Platform, string> = {
  macos: "Mac",
  windows: "Windows",
};

export const PERMISSION_LABELS: Record<Permission, string> = {
  read: "只读",
  "read-submit": "只读 + 提交",
};

const PREVIEW = "当前为界面预览，请启动桌面应用以配置 Agent 与数据源。";

export async function getAgentOverview(): Promise<AgentOverview> {
  if (!isTauri()) throw new Error(PREVIEW);
  return invoke("agent_overview");
}

export async function startAgentService(): Promise<ServiceState> {
  return invoke("start_agent_service");
}

export async function stopAgentService(): Promise<ServiceState> {
  return invoke("stop_agent_service");
}

export async function setAgentPort(port: number): Promise<ServiceState> {
  return invoke("set_agent_port", { port });
}

export async function createAgent(input: NewAgentInput): Promise<CreatedAgent> {
  return invoke("create_agent", { input });
}

export async function setAgentStatus(
  id: string,
  status: AgentStatus,
): Promise<AgentRecord> {
  return invoke("set_agent_status", { id, status });
}

export async function resetAgentToken(id: string): Promise<CreatedAgent> {
  return invoke("reset_agent_token", { id });
}

export async function testAgentConnection(id: string): Promise<ProbeReport> {
  return invoke("test_agent_connection", { id });
}

export async function getSourceStatus(): Promise<SourceStatus> {
  if (!isTauri()) throw new Error(PREVIEW);
  return invoke("source_status");
}

export async function setSourceCredential(key: string): Promise<void> {
  return invoke("set_source_credential", { key });
}

export async function clearSourceCredential(): Promise<void> {
  return invoke("clear_source_credential");
}

export async function testSourceConnection(): Promise<ToolsReport> {
  return invoke("test_source_connection");
}
