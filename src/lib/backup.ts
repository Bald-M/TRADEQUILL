import { invoke, isTauri } from "@tauri-apps/api/core";

export interface BackupCounts {
  customers: number;
  orders: number;
  knowledgeDocuments: number;
}

export interface BackupSummary {
  schemaVersion: number;
  createdAt: string;
  sourcePlatform: "macos" | "windows";
  counts: BackupCounts;
}

export interface RestorePreparation {
  token: string;
  backup: BackupSummary;
  current: BackupCounts;
  targetSchemaVersion: number;
}

export interface CreatedBackup {
  fileName: string;
  size: number;
  schemaVersion: number;
  createdAt: string;
}

function desktopCommand<T>(command: string, args?: { token: string }) {
  if (!isTauri()) {
    return Promise.reject<T>(
      new Error(
        "当前为界面预览。请在 TradeQuill 桌面应用中创建、校验或恢复备份。",
      ),
    );
  }
  return invoke<T>(command, args);
}

/** File locations are chosen only by native Rust dialogs. */
export const createBackup = () =>
  desktopCommand<CreatedBackup | null>("create_backup");
export const verifyBackup = () =>
  desktopCommand<BackupSummary | null>("verify_backup");
export const prepareRestore = () =>
  desktopCommand<RestorePreparation | null>("prepare_restore");
export const confirmRestore = (token: string) =>
  desktopCommand<{ safetyBackupFileName: string }>("confirm_restore", {
    token,
  });
export const cancelRestore = (token: string) =>
  desktopCommand<void>("cancel_restore", { token });
export const cleanupRestorePrevious = () =>
  desktopCommand<void>("cleanup_restore_previous");
