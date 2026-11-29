// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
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
    mockedImportDatabase.mockResolvedValue("/tmp/backups/tradequill-1.sqlite3");
    const user = await openSettings();

    await user.click(screen.getByRole("button", { name: "选择文件…" }));

    expect(
      await screen.findByText(
        /原数据已备份为 \/tmp\/backups\/tradequill-1\.sqlite3/,
      ),
    ).toBeInTheDocument();
    await waitFor(() =>
      expect(mockedGetWorkspaceStatus).toHaveBeenCalledTimes(2),
    );
  });

  it("keeps the workspace and explains the failure", async () => {
    mockedImportDatabase.mockRejectedValue(
      "加载数据库失败：所选文件不是 TradeQuill 数据库。",
    );
    const user = await openSettings();

    await user.click(screen.getByRole("button", { name: "选择文件…" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "所选文件不是 TradeQuill 数据库。 本机数据未改动。",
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
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(mockedGetWorkspaceStatus).toHaveBeenCalledOnce();
  });
});
