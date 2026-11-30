// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { cleanupRestorePrevious } from "@/lib/backup";
import { SafetyBackupsCard } from "./SafetyBackupsCard";

vi.mock("@/lib/backup", () => ({ cleanupRestorePrevious: vi.fn() }));
afterEach(cleanup);
beforeEach(() => vi.resetAllMocks());

const status = {
  databasePath: "/actual/tradequill.sqlite3",
  attachmentsPath: "/actual/attachments",
  safetyBackupsPath: "/actual/safety-backups",
  schemaVersion: 4,
  interruptedRestore: true,
  hasRestorePrevious: true,
};

it("shows the actual safety directory and asks before deleting an orphan previous copy", async () => {
  const user = userEvent.setup();
  const onCleaned = vi.fn();
  render(
    <SafetyBackupsCard
      status={status}
      disabled={false}
      onBusyChange={vi.fn()}
      onCleaned={onCleaned}
    />,
  );
  expect(screen.getByText("/actual/safety-backups")).toBeVisible();
  expect(screen.getByText(/\.restore-previous/)).toBeVisible();
  await user.click(screen.getByRole("button", { name: "清理遗留副本…" }));
  const dialog = await screen.findByRole("dialog", {
    name: "清理遗留恢复副本",
  });
  expect(within(dialog).getByRole("button", { name: "取消" })).toHaveFocus();
  await user.keyboard("{Escape}");
  expect(cleanupRestorePrevious).not.toHaveBeenCalled();
  await user.click(screen.getByRole("button", { name: "清理遗留副本…" }));
  await user.click(
    within(await screen.findByRole("dialog")).getByRole("button", {
      name: "确认清理",
    }),
  );
  expect(cleanupRestorePrevious).toHaveBeenCalledWith();
  expect(onCleaned).toHaveBeenCalledOnce();
  expect(await screen.findByText("遗留恢复副本已清理。")).toBeVisible();
});

it("retries only the status read when cleanup succeeded but reading status failed", async () => {
  const user = userEvent.setup();
  const onCleaned = vi
    .fn()
    .mockRejectedValueOnce(new Error("read failed"))
    .mockResolvedValue(undefined);
  vi.mocked(cleanupRestorePrevious).mockResolvedValue();
  render(
    <SafetyBackupsCard
      status={status}
      disabled={false}
      onBusyChange={vi.fn()}
      onCleaned={onCleaned}
    />,
  );
  await user.click(screen.getByRole("button", { name: "清理遗留副本…" }));
  await user.click(
    within(await screen.findByRole("dialog")).getByRole("button", {
      name: "确认清理",
    }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "清理已完成，但状态读取失败",
  );
  await user.click(screen.getByRole("button", { name: "重新读取状态" }));
  expect(cleanupRestorePrevious).toHaveBeenCalledOnce();
  expect(onCleaned).toHaveBeenCalledTimes(2);
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
});

it("focuses the cleanup result after keyboard confirmation removes its trigger", async () => {
  const user = userEvent.setup();
  vi.mocked(cleanupRestorePrevious).mockResolvedValue();
  render(
    <SafetyBackupsCard
      status={status}
      disabled={false}
      onBusyChange={vi.fn()}
      onCleaned={vi.fn().mockResolvedValue(undefined)}
    />,
  );
  await user.tab();
  expect(screen.getByRole("button", { name: "清理遗留副本…" })).toHaveFocus();
  await user.keyboard("{Enter}");
  expect(
    within(await screen.findByRole("dialog")).getByRole("button", {
      name: "取消",
    }),
  ).toHaveFocus();
  await user.keyboard("{Tab}{Enter}");
  expect(await screen.findByText("遗留恢复副本已清理。")).toHaveFocus();
  expect(
    screen.queryByRole("button", { name: "清理遗留副本…" }),
  ).not.toBeInTheDocument();
});
