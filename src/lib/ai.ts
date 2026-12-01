import { invoke, isTauri } from "@tauri-apps/api/core";

export type AiProvider = "deepseek" | "openai" | "anthropic";

export interface AiSettings {
  enabled: boolean;
  provider: AiProvider;
  model: string;
}

export interface CredentialStatus {
  provider: AiProvider;
  stored: boolean;
  error: string | null;
}

export interface AiStatus {
  settings: AiSettings;
  credentials: CredentialStatus[];
  settingsError: string | null;
  testRunning: boolean;
}

export interface ModelOption {
  id: string;
  label: string;
}

export interface ConnectionReport {
  provider: AiProvider;
  endpoint: string;
  requestedModel: string;
  reportedModel: string | null;
  latencyMs: number;
  inputTokens: number | null;
  outputTokens: number | null;
}

export const providers: readonly AiProvider[] = [
  "deepseek",
  "openai",
  "anthropic",
];

export const providerLabels: Record<AiProvider, string> = {
  deepseek: "DeepSeek",
  openai: "ChatGPT（OpenAI）",
  anthropic: "Claude（Anthropic）",
};

/** Fixed official endpoints; requests never go anywhere else. */
export const providerEndpoints: Record<AiProvider, string> = {
  deepseek: "https://api.deepseek.com",
  openai: "https://api.openai.com/v1",
  anthropic: "https://api.anthropic.com",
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

export async function listAiModels(
  provider: AiProvider,
): Promise<ModelOption[]> {
  return invoke<ModelOption[]>("list_ai_models", { provider });
}

export async function cancelAiTest(): Promise<boolean> {
  return invoke<boolean>("cancel_ai_test");
}

export function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
