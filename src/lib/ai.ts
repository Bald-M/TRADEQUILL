import { invoke, isTauri } from "@tauri-apps/api/core";

export type AiProvider = "anthropic" | "openai-compatible";
export type AiProcessing = "local" | "remote" | "unconfigured";

export interface AiSettings {
  enabled: boolean;
  provider: AiProvider;
  model: string;
  baseUrl: string;
}

export interface AiStatus {
  settings: AiSettings;
  credentialStored: boolean;
  credentialError: string | null;
  settingsError: string | null;
  endpoint: string | null;
  processing: AiProcessing;
  testRunning: boolean;
}

export interface ConnectionReport {
  provider: AiProvider;
  endpoint: string;
  processing: AiProcessing;
  requestedModel: string;
  reportedModel: string | null;
  latencyMs: number;
  inputTokens: number | null;
  outputTokens: number | null;
}

export const DEFAULT_ANTHROPIC_MODEL = "claude-opus-5-5";

export const providerLabels: Record<AiProvider, string> = {
  anthropic: "Anthropic",
  "openai-compatible": "OpenAI 兼容接口",
};

function requireDesktop() {
  if (!isTauri()) {
    throw new Error(
      "当前为界面预览。请使用 pnpm desktop:dev 启动桌面应用以配置 AI 服务。",
    );
  }
}

export async function getAiStatus(): Promise<AiStatus> {
  requireDesktop();
  return invoke<AiStatus>("ai_status");
}

export async function saveAiSettings(input: AiSettings): Promise<AiSettings> {
  return invoke<AiSettings>("save_ai_settings", { input });
}

export async function setAiCredential(
  provider: AiProvider,
  key: string,
): Promise<void> {
  return invoke("set_ai_credential", { provider, key });
}

export async function clearAiCredential(provider: AiProvider): Promise<void> {
  return invoke("clear_ai_credential", { provider });
}

export async function testAiConnection(): Promise<ConnectionReport> {
  return invoke<ConnectionReport>("test_ai_connection");
}

export async function cancelAiTest(): Promise<boolean> {
  return invoke<boolean>("cancel_ai_test");
}

export function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
