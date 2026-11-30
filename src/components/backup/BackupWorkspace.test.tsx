// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import {
  act,
  cleanup,
  render,
  screen,
  within,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import * as backup from "@/lib/backup";
import { BackupWorkspace } from "./BackupWorkspace";

vi.mock("@/lib/backup", () => ({
  createBackup: vi.fn(),
  verifyBackup: vi.fn(),
  prepareRestore: vi.fn(),
  confirmRestore: vi.fn(),
  cancelRestore: vi.fn(),
  cleanupRestorePrevious: vi.fn(),
}));
afterEach(cleanup);
beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(backup.cancelRestore).mockResolvedValue();
});

const prepared = {
  token: "restore-test-token",
  backup: {
    schemaVersion: 3,
    createdAt: "2026-11-29T10:00:00Z",
    sourcePlatform: "windows" as const,
    counts: { customers: 7, orders: 9, knowledgeDocuments: 11 },
  },
  current: { customers: 2, orders: 4, knowledgeDocuments: 6 },
  targetSchemaVersion: 4,
};

it("shows a completed backup only after creation succeeds, and cancellation leaves no result", async () => {
  const user = userEvent.setup();
  vi.mocked(backup.createBackup).mockResolvedValueOnce(null).mockResolvedValue({
    fileName: "TradeQuill-test.tqbackup",
    size: 2048,
    schemaVersion: 4,
    createdAt: "2026-11-30T10:00:00Z",
  });
  render(
    <BackupWorkspace
      disabled={false}
      onBusyChange={vi.fn()}
      onRestored={vi.fn()}
      onRestoreFailed={vi.fn()}
    />,
  );
  await user.click(screen.getByRole("button", { name: "创建备份" }));
  expect(screen.queryByText("备份已完成")).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "创建备份" }));
  expect(await screen.findByText("备份已完成")).toBeVisible();
  expect(screen.getByText("TradeQuill-test.tqbackup")).toBeVisible();
  expect(screen.getByText(/2,048 字节/)).toBeVisible();
  expect(
    screen.getByText(/备份包含全部客户与业务资料，请存放在可信位置/),
  ).toBeVisible();
});

it("blocks duplicate commands while the native picker and backup are running", async () => {
  const user = userEvent.setup();
  let complete!: (value: null) => void;
  vi.mocked(backup.createBackup).mockReturnValue(
    new Promise((resolve) => {
      complete = resolve;
    }),
  );
  const onBusyChange = vi.fn();
  render(
    <BackupWorkspace
      disabled={false}
      onBusyChange={onBusyChange}
      onRestored={vi.fn()}
      onRestoreFailed={vi.fn()}
    />,
  );
  const create = screen.getByRole("button", { name: "创建备份" });
  await user.dblClick(create);
  expect(backup.createBackup).toHaveBeenCalledOnce();
  expect(create).toBeDisabled();
  expect(screen.getByRole("button", { name: "从备份恢复" })).toBeDisabled();
  expect(screen.getByRole("button", { name: "校验备份文件" })).toBeDisabled();
  expect(onBusyChange).toHaveBeenLastCalledWith(true);
  await act(async () => complete(null));
  expect(create).toBeEnabled();
  expect(onBusyChange).toHaveBeenLastCalledWith(false);
});

it("verifies an archive without restoring it and allows picker cancellation", async () => {
  const user = userEvent.setup();
  vi.mocked(backup.verifyBackup)
    .mockResolvedValueOnce(null)
    .mockResolvedValue(prepared.backup);
  render(
    <BackupWorkspace
      disabled={false}
      onBusyChange={vi.fn()}
      onRestored={vi.fn()}
      onRestoreFailed={vi.fn()}
    />,
  );
  await user.click(screen.getByRole("button", { name: "校验备份文件" }));
  expect(screen.queryByText("备份校验通过")).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "校验备份文件" }));
  expect(await screen.findByText("备份校验通过")).toBeVisible();
  expect(screen.getByText("客户 7 · 订单 9 · 资料 11")).toBeVisible();
  expect(backup.confirmRestore).not.toHaveBeenCalled();
});

it("restores only after explicit confirmation and keeps a safety-backup result", async () => {
  const user = userEvent.setup();
  const onRestored = vi.fn();
  vi.mocked(backup.prepareRestore).mockResolvedValue(prepared);
  vi.mocked(backup.confirmRestore).mockResolvedValue({
    safetyBackupFileName: "恢复前-test.tqbackup",
  });
  render(
    <BackupWorkspace
      disabled={false}
      onBusyChange={vi.fn()}
      onRestored={onRestored}
      onRestoreFailed={vi.fn()}
    />,
  );
  await user.click(screen.getByRole("button", { name: "从备份恢复" }));
  expect(backup.confirmRestore).not.toHaveBeenCalled();
  await user.click(
    within(await screen.findByRole("dialog")).getByRole("button", {
      name: "替换为此备份",
    }),
  );
  expect(await screen.findByText("备份恢复成功")).toBeVisible();
  expect(
    screen.getByText(/safety-backups\/恢复前-test.tqbackup/),
  ).toBeVisible();
  expect(backup.confirmRestore).toHaveBeenCalledExactlyOnceWith(
    "restore-test-token",
  );
  expect(onRestored).toHaveBeenCalledOnce();
});

it.each([
  [
    "恢复确认已过期，请重新选择备份。",
    "请重新选择备份，核对摘要后再确认恢复。",
  ],
  [
    "恢复失败，已保留原有数据。安全备份为 恢复前-safe.tqbackup。",
    /可重新选择可信/,
  ],
] as const)(
  "keeps the native restore error and recovery guidance: %s",
  async (message, guidance) => {
    const user = userEvent.setup();
    const onRestored = vi.fn();
    vi.mocked(backup.prepareRestore).mockResolvedValue(prepared);
    vi.mocked(backup.confirmRestore).mockRejectedValue(new Error(message));
    render(
      <BackupWorkspace
        disabled={false}
        onBusyChange={vi.fn()}
        onRestored={onRestored}
        onRestoreFailed={vi.fn()}
      />,
    );
    await user.click(screen.getByRole("button", { name: "从备份恢复" }));
    await user.click(
      within(await screen.findByRole("dialog")).getByRole("button", {
        name: "替换为此备份",
      }),
    );
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(message);
    expect(within(alert).getByText(guidance)).toBeVisible();
    expect(onRestored).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "从备份恢复" })).toBeEnabled();
  },
);

it.each([
  [
    "备份由更新版本的 TradeQuill 创建，请升级应用后再恢复",
    "请先升级 TradeQuill，再重新选择此备份。",
  ],
  ["无效备份：文件已损坏", /可重新选择可信/],
] as const)(
  "refuses invalid backups before confirmation: %s",
  async (message, guidance) => {
    const user = userEvent.setup();
    vi.mocked(backup.prepareRestore).mockRejectedValue(new Error(message));
    render(
      <BackupWorkspace
        disabled={false}
        onBusyChange={vi.fn()}
        onRestored={vi.fn()}
        onRestoreFailed={vi.fn()}
      />,
    );
    await user.click(screen.getByRole("button", { name: "从备份恢复" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(message);
    expect(within(alert).getByText(guidance)).toBeVisible();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(backup.confirmRestore).not.toHaveBeenCalled();
  },
);

it("cancels the native restore picker without producing a token or changing data", async () => {
  const user = userEvent.setup();
  const onRestored = vi.fn();
  vi.mocked(backup.prepareRestore).mockResolvedValue(null);
  render(
    <BackupWorkspace
      disabled={false}
      onBusyChange={vi.fn()}
      onRestored={onRestored}
      onRestoreFailed={vi.fn()}
    />,
  );
  await user.click(screen.getByRole("button", { name: "从备份恢复" }));
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(backup.confirmRestore).not.toHaveBeenCalled();
  expect(onRestored).not.toHaveBeenCalled();
});

it("keeps the confirmation open while replacement is running and sends its token once", async () => {
  const user = userEvent.setup();
  let finish!: (value: { safetyBackupFileName: string }) => void;
  vi.mocked(backup.prepareRestore).mockResolvedValue(prepared);
  vi.mocked(backup.confirmRestore).mockReturnValue(
    new Promise((resolve) => {
      finish = resolve;
    }),
  );
  render(
    <BackupWorkspace
      disabled={false}
      onBusyChange={vi.fn()}
      onRestored={vi.fn()}
      onRestoreFailed={vi.fn()}
    />,
  );
  await user.click(screen.getByRole("button", { name: "从备份恢复" }));
  await user.dblClick(
    within(await screen.findByRole("dialog")).getByRole("button", {
      name: "替换为此备份",
    }),
  );
  await user.keyboard("{Escape}");
  expect(screen.getByRole("dialog")).toBeVisible();
  expect(backup.cancelRestore).not.toHaveBeenCalled();
  expect(backup.confirmRestore).toHaveBeenCalledOnce();
  await act(async () =>
    finish({ safetyBackupFileName: "恢复前-safe.tqbackup" }),
  );
  await waitFor(() =>
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
  );
});

it("previews source and current counts, focuses Cancel, and Escape cancels its token", async () => {
  const user = userEvent.setup();
  const onRestored = vi.fn();
  const onBusyChange = vi.fn();
  vi.mocked(backup.prepareRestore).mockResolvedValue(prepared);
  render(
    <BackupWorkspace
      disabled={false}
      onBusyChange={onBusyChange}
      onRestored={onRestored}
      onRestoreFailed={vi.fn()}
    />,
  );
  await user.click(screen.getByRole("button", { name: "从备份恢复" }));
  const dialog = await screen.findByRole("dialog", { name: "确认恢复备份" });
  expect(
    within(dialog).getByText("当前全部客户、交易与资料将被备份内容替换"),
  ).toBeVisible();
  expect(within(dialog).getByText("Windows")).toBeVisible();
  expect(within(dialog).getByText("将升级到 schema 4")).toBeVisible();
  expect(within(dialog).getByRole("row", { name: "客户 2 7" })).toBeVisible();
  expect(within(dialog).getByRole("row", { name: "订单 4 9" })).toBeVisible();
  expect(within(dialog).getByRole("row", { name: "资料 6 11" })).toBeVisible();
  expect(within(dialog).getByRole("button", { name: "取消" })).toHaveFocus();
  await user.keyboard("{Escape}");
  expect(backup.cancelRestore).toHaveBeenCalledWith("restore-test-token");
  expect(backup.confirmRestore).not.toHaveBeenCalled();
  expect(onRestored).not.toHaveBeenCalled();
  expect(onBusyChange).toHaveBeenLastCalledWith(false);
});

it("closes the preview by discarding the prepared token and returns keyboard focus", async () => {
  const user = userEvent.setup();
  vi.mocked(backup.prepareRestore).mockResolvedValue(prepared);
  render(
    <BackupWorkspace
      disabled={false}
      onBusyChange={vi.fn()}
      onRestored={vi.fn()}
      onRestoreFailed={vi.fn()}
    />,
  );
  await user.click(screen.getByRole("button", { name: "从备份恢复" }));
  await user.click(
    within(await screen.findByRole("dialog")).getByRole("button", {
      name: "关闭确认",
    }),
  );
  expect(backup.cancelRestore).toHaveBeenCalledExactlyOnceWith(
    "restore-test-token",
  );
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "从备份恢复" })).toHaveFocus(),
  );
});
