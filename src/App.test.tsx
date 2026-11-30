// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import {
  cleanup,
  act,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { getBusinessSnapshot, saveCustomer } from "@/lib/business";
import { getWorkspaceStatus, importDatabase } from "@/lib/workspace";
import App from "./App";

vi.mock("@/hooks/use-daily-reminder", () => ({
  useDailyReminder: () => "",
}));
vi.mock("@/hooks/use-theme", () => ({
  useTheme: () => ({ dark: false, toggleTheme: vi.fn() }),
}));
vi.mock("@/lib/workspace", () => ({
  getWorkspaceStatus: vi.fn(),
  importDatabase: vi.fn(),
}));
vi.mock("@/lib/business", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/business")>();
  return {
    ...actual,
    getBusinessSnapshot: vi.fn(),
    saveCustomer: vi.fn(),
  };
});

const mockedGetWorkspaceStatus = vi.mocked(getWorkspaceStatus);
const mockedGetBusinessSnapshot = vi.mocked(getBusinessSnapshot);
const mockedSaveCustomer = vi.mocked(saveCustomer);
const mockedImportDatabase = vi.mocked(importDatabase);

afterEach(cleanup);

describe("App business refresh", () => {
  beforeEach(() => {
    mockedGetWorkspaceStatus.mockReset();
    mockedGetBusinessSnapshot.mockReset();
    mockedSaveCustomer.mockReset();
    mockedGetWorkspaceStatus.mockResolvedValue({
      databasePath: "/tmp/tradequill.sqlite3",
      attachmentsPath: "/tmp/attachments",
      schemaVersion: 2,
      interruptedRestore: false,
    });
    mockedGetBusinessSnapshot
      .mockResolvedValueOnce({
        customers: [],
        inquiries: [],
        quotes: [],
        samples: [],
        tasks: [],
      })
      .mockRejectedValueOnce(new Error("refresh failed"));
    mockedSaveCustomer.mockResolvedValue();
  });

  it("keeps a committed form visible when its refresh fails", async () => {
    const user = userEvent.setup();
    render(<App />);

    await waitFor(() =>
      expect(mockedGetBusinessSnapshot).toHaveBeenCalledOnce(),
    );
    await user.click(screen.getByRole("button", { name: "客户管理" }));
    await user.click(screen.getByRole("button", { name: "新建" }));
    await user.type(screen.getByLabelText("客户姓名 *"), "Alice");
    await user.click(screen.getByRole("button", { name: "创建客户" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "数据已保存，但界面刷新失败：refresh failed",
    );
    expect(screen.getByRole("button", { name: "已保存" })).toBeDisabled();
    expect(screen.queryByText(/无法读取业务数据/)).not.toBeInTheDocument();
  });
});

describe("Settings database import", () => {
  beforeEach(() => {
    mockedGetWorkspaceStatus.mockReset();
    mockedGetBusinessSnapshot.mockReset();
    mockedImportDatabase.mockReset();
    mockedGetWorkspaceStatus.mockResolvedValue({
      databasePath: "/tmp/tradequill.sqlite3",
      attachmentsPath: "/tmp/attachments",
      schemaVersion: 4,
      interruptedRestore: false,
    });
    mockedGetBusinessSnapshot.mockResolvedValue({
      customers: [],
      inquiries: [],
      quotes: [],
      samples: [],
      tasks: [],
    });
  });

  async function openSettings() {
    const user = userEvent.setup();
    render(<App />);
    await user.click(screen.getByRole("button", { name: "设置" }));
    await screen.findByText("/tmp/tradequill.sqlite3");
    return user;
  }

  it("reconnects the workspace and shows the backup after loading", async () => {
    mockedImportDatabase.mockResolvedValue("恢复前-20261130-101010.tqbackup");
    const user = await openSettings();

    await user.click(screen.getByRole("button", { name: "选择文件…" }));

    expect(
      await screen.findByText(
        /安全备份：safety-backups\/恢复前-20261130-101010\.tqbackup/,
      ),
    ).toBeInTheDocument();
    await waitFor(() =>
      expect(mockedGetWorkspaceStatus).toHaveBeenCalledTimes(2),
    );
  });

  it("keeps the workspace and explains the failure", async () => {
    mockedImportDatabase.mockRejectedValue(
      "所选文件不是 TradeQuill 数据库。本机数据未改动。",
    );
    const user = await openSettings();

    await user.click(screen.getByRole("button", { name: "选择文件…" }));

    const section = screen.getByRole("region", { name: "加载数据库文件" });
    expect(await within(section).findByRole("alert")).toHaveTextContent(
      "所选文件不是 TradeQuill 数据库。本机数据未改动。",
    );
    expect(mockedGetWorkspaceStatus).toHaveBeenCalledOnce();
  });

  it("does nothing when the picker is cancelled", async () => {
    mockedImportDatabase.mockResolvedValue(null);
    const user = await openSettings();

    await user.click(screen.getByRole("button", { name: "选择文件…" }));

    await waitFor(() =>
      expect(screen.getByRole("button", { name: "选择文件…" })).toBeEnabled(),
    );
    const section = screen.getByRole("region", { name: "加载数据库文件" });
    expect(within(section).queryByRole("alert")).not.toBeInTheDocument();
    expect(mockedGetWorkspaceStatus).toHaveBeenCalledOnce();
  });

  it("blocks business navigation throughout loading and reconnection", async () => {
    let finishImport!: (backup: string) => void;
    mockedImportDatabase.mockReturnValue(
      new Promise((resolve) => {
        finishImport = resolve;
      }),
    );
    const user = await openSettings();
    let finishReconnect!: (
      status: Awaited<ReturnType<typeof getWorkspaceStatus>>,
    ) => void;
    mockedGetWorkspaceStatus.mockReturnValue(
      new Promise((resolve) => {
        finishReconnect = resolve;
      }),
    );
    await user.click(screen.getByRole("button", { name: "选择文件…" }));
    expect(screen.getByRole("button", { name: "客户管理" })).toBeDisabled();
    expect(screen.getByText(/正在加载数据库并刷新工作空间/)).toBeVisible();
    await act(async () => finishImport("恢复前-test.tqbackup"));
    expect(screen.getByRole("button", { name: "客户管理" })).toBeDisabled();
    await act(async () =>
      finishReconnect({
        databasePath: "/tmp/tradequill.sqlite3",
        attachmentsPath: "/tmp/attachments",
        schemaVersion: 4,
        interruptedRestore: false,
      }),
    );
    expect(screen.getByRole("button", { name: "客户管理" })).toBeEnabled();
  });

  it("tells the user when startup rolled back an interrupted load", async () => {
    mockedGetWorkspaceStatus.mockResolvedValue({
      databasePath: "/tmp/tradequill.sqlite3",
      attachmentsPath: "/tmp/attachments",
      schemaVersion: 4,
      interruptedRestore: true,
    });
    render(<App />);

    expect(
      await screen.findByText("上次加载数据库未完成，已保留加载前的数据。"),
    ).toBeInTheDocument();
  });
});
