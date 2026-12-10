import { invoke, isTauri } from "@tauri-apps/api/core";

export interface SearchSettings {
  enabled: boolean;
  /** Reading public pages; a separate choice that needs no search key. */
  readPages?: boolean;
}

export interface SearchStatus {
  settings: SearchSettings;
  settingsError: string | null;
  credentialStored: boolean;
  credentialError: string | null;
  testRunning: boolean;
  endpoint: string;
  testQuery: string;
}

export interface SearchReport {
  results: { title: string; url: string; description: string }[];
  omittedResults: number;
  retrievedAt: string;
}

export async function getSearchStatus(): Promise<SearchStatus> {
  if (!isTauri()) {
    throw new Error("当前为界面预览，请启动桌面应用以配置公开搜索服务。");
  }
  return invoke("search_status");
}

export async function saveSearchSettings(
  input: SearchSettings,
): Promise<SearchSettings> {
  return invoke("save_search_settings", { input });
}

export async function setSearchCredential(key: string): Promise<void> {
  return invoke("set_search_credential", { key });
}

export async function clearSearchCredential(): Promise<void> {
  return invoke("clear_search_credential");
}

export async function testSearchConnection(): Promise<SearchReport> {
  return invoke("test_search_connection");
}

export async function cancelSearchTest(): Promise<boolean> {
  return invoke("cancel_search_test");
}
