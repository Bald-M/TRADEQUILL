import { invoke, isTauri } from "@tauri-apps/api/core";

export interface WorkspaceStatus {
  databasePath: string;
  attachmentsPath: string;
  safetyBackupsPath: string;
  schemaVersion: number;
  /** True when startup rolled back an interrupted database import or restore. */
  interruptedRestore: boolean;
  hasRestorePrevious: boolean;
}

export async function getWorkspaceStatus(): Promise<WorkspaceStatus> {
  if (!isTauri()) {
    throw new Error(
      "当前为界面预览。请使用 pnpm desktop:dev 启动桌面应用以连接本地数据库。",
    );
  }
  return invoke<WorkspaceStatus>("workspace_status");
}

/** Opens a native file picker and confirmation, then replaces local data. Returns the safety backup file name, or null if cancelled. */
export async function importDatabase(): Promise<string | null> {
  return invoke<string | null>("import_database");
}
