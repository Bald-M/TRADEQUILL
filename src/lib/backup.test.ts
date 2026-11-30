import { invoke, isTauri } from "@tauri-apps/api/core";
import { beforeEach, expect, it, vi } from "vitest";
import {
  cancelRestore,
  cleanupRestorePrevious,
  confirmRestore,
  createBackup,
  prepareRestore,
  verifyBackup,
} from "./backup";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(), isTauri: vi.fn() }));
beforeEach(() => {
  vi.resetAllMocks();
});

it("requires the desktop runtime for every backup and recovery command", async () => {
  vi.mocked(isTauri).mockReturnValue(false);
  for (const command of [
    createBackup,
    verifyBackup,
    prepareRestore,
    () => confirmRestore("token"),
    () => cancelRestore("token"),
    cleanupRestorePrevious,
  ]) {
    await expect(command()).rejects.toThrow("请在 TradeQuill 桌面应用中");
  }
  expect(invoke).not.toHaveBeenCalled();
});

it("opens native file dialogs without accepting frontend file paths and confirms only an opaque token", async () => {
  vi.mocked(isTauri).mockReturnValue(true);
  vi.mocked(invoke).mockResolvedValue(null);
  await createBackup();
  await verifyBackup();
  await prepareRestore();
  await confirmRestore("opaque-token");
  await cancelRestore("opaque-token");
  await cleanupRestorePrevious();
  expect(vi.mocked(invoke).mock.calls).toEqual([
    ["create_backup", undefined],
    ["verify_backup", undefined],
    ["prepare_restore", undefined],
    ["confirm_restore", { token: "opaque-token" }],
    ["cancel_restore", { token: "opaque-token" }],
    ["cleanup_restore_previous", undefined],
  ]);
});
