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
import { getCommerceSnapshot, type CommerceSnapshot } from "@/lib/commerce";
import { prepareRestore, confirmRestore } from "@/lib/backup";
import { useDailyReminder } from "@/hooks/use-daily-reminder";
import App from "./App";

vi.mock("@/hooks/use-daily-reminder", () => ({
  useDailyReminder: vi.fn(() => ""),
}));
vi.mock("@/lib/backup", () => ({
  createBackup: vi.fn(),
  verifyBackup: vi.fn(),
  prepareRestore: vi.fn(),
  confirmRestore: vi.fn(),
  cancelRestore: vi.fn().mockResolvedValue(undefined),
  cleanupRestorePrevious: vi.fn(),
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
vi.mock("@/lib/commerce", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/commerce")>();
  return { ...actual, getCommerceSnapshot: vi.fn() };
});

const emptyCommerce: CommerceSnapshot = {
  products: [],
  suppliers: [],
  offers: [],
  quotes: [],
  orders: [],
  seller: "",
};
function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<T>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

beforeEach(() => {
  // Skip the first-launch tour; ProductTour.test.tsx covers it.
  localStorage.setItem("tradequill-tour", "done");
  vi.mocked(getCommerceSnapshot).mockReset().mockResolvedValue(emptyCommerce);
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
      safetyBackupsPath: "/tmp/safety-backups",
      hasRestorePrevious: false,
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
      safetyBackupsPath: "/tmp/safety-backups",
      hasRestorePrevious: false,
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

  it("reconnects the workspace and explains a failed import without retrying it", async () => {
    mockedImportDatabase.mockRejectedValue(
      "所选文件不是 TradeQuill 数据库。本机数据未改动。",
    );
    const user = await openSettings();

    await user.click(screen.getByRole("button", { name: "选择文件…" }));

    const section = screen.getByRole("region", { name: "加载数据库文件" });
    expect(await within(section).findByRole("alert")).toHaveTextContent(
      "所选文件不是 TradeQuill 数据库。本机数据未改动。",
    );
    await waitFor(() =>
      expect(mockedGetWorkspaceStatus).toHaveBeenCalledTimes(2),
    );
    expect(mockedImportDatabase).toHaveBeenCalledOnce();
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
        safetyBackupsPath: "/tmp/safety-backups",
        hasRestorePrevious: false,
        schemaVersion: 4,
        interruptedRestore: false,
      }),
    );
    expect(screen.getByRole("button", { name: "客户管理" })).toBeEnabled();
  });

  it("ignores a business snapshot delivered after the database was replaced", async () => {
    const old = deferred<Awaited<ReturnType<typeof getBusinessSnapshot>>>();
    mockedGetBusinessSnapshot.mockReturnValueOnce(old.promise);
    const imported = {
      customers: [
        {
          id: 1,
          name: "Imported contact",
          company: "",
          email: "",
          phone: "",
          country: "",
          source: "",
          notes: "",
          createdAt: "",
          updatedAt: "",
        },
      ],
      inquiries: [],
      quotes: [],
      samples: [],
      tasks: [],
    };
    mockedGetBusinessSnapshot.mockResolvedValue(imported);
    mockedImportDatabase.mockResolvedValue("恢复前-test.tqbackup");
    const user = await openSettings();
    await user.click(screen.getByRole("button", { name: "选择文件…" }));
    await waitFor(() =>
      expect(mockedGetBusinessSnapshot).toHaveBeenCalledTimes(2),
    );
    await user.click(screen.getByRole("button", { name: "客户管理" }));
    expect(
      await screen.findByRole("heading", { name: "Imported contact" }),
    ).toBeVisible();
    await act(async () =>
      old.resolve({
        customers: [],
        inquiries: [],
        quotes: [],
        samples: [],
        tasks: [],
      }),
    );
    expect(
      screen.getByRole("heading", { name: "Imported contact" }),
    ).toBeVisible();
  });

  it.each(["success", "failure"])(
    "ignores late commerce %s after loading a new database",
    async (outcome) => {
      const old = deferred<CommerceSnapshot>();
      vi.mocked(getCommerceSnapshot).mockReturnValueOnce(old.promise);
      const imported: CommerceSnapshot = {
        ...emptyCommerce,
        products: [
          {
            id: 1,
            code: "NEW",
            name: "Imported widget",
            unit: "pcs",
            parameters: [],
            moq: null,
            leadDaysMin: null,
            leadDaysMax: null,
            notes: "",
            archived: false,
          },
        ],
      };
      vi.mocked(getCommerceSnapshot).mockResolvedValue(imported);
      mockedImportDatabase.mockResolvedValue("恢复前-test.tqbackup");
      const user = await openSettings();
      await user.click(screen.getByRole("button", { name: "选择文件…" }));
      await waitFor(() =>
        expect(mockedGetWorkspaceStatus).toHaveBeenCalledTimes(2),
      );
      await user.click(screen.getByRole("button", { name: "业务管理" }));
      await user.click(
        screen.getByRole("button", { name: "产品、报价与订单" }),
      );
      expect(await screen.findByText(/Imported widget/)).toBeVisible();
      await act(async () => {
        if (outcome === "success") old.resolve(emptyCommerce);
        else old.reject(new Error("stale commerce error"));
      });
      expect(screen.getByText(/Imported widget/)).toBeVisible();
      expect(
        screen.queryByText(/stale commerce error/),
      ).not.toBeInTheDocument();
    },
  );

  it("keeps the new commerce loading state when an old request finishes", async () => {
    const old = deferred<CommerceSnapshot>();
    const current = deferred<CommerceSnapshot>();
    vi.mocked(getCommerceSnapshot).mockReturnValueOnce(old.promise);
    mockedImportDatabase.mockResolvedValue("恢复前-test.tqbackup");
    const user = await openSettings();
    vi.mocked(getCommerceSnapshot).mockReturnValue(current.promise);
    await user.click(screen.getByRole("button", { name: "选择文件…" }));
    await waitFor(() =>
      expect(mockedGetWorkspaceStatus).toHaveBeenCalledTimes(2),
    );
    await user.click(screen.getByRole("button", { name: "业务管理" }));
    await user.click(screen.getByRole("button", { name: "产品、报价与订单" }));
    expect(await screen.findByText("正在读取产品、报价与订单…")).toBeVisible();
    await act(async () => old.reject(new Error("stale request")));
    expect(screen.getByText("正在读取产品、报价与订单…")).toBeVisible();
    expect(screen.queryByText(/stale request/)).not.toBeInTheDocument();
    await act(async () => current.resolve(emptyCommerce));
    expect(
      screen.queryByText("正在读取产品、报价与订单…"),
    ).not.toBeInTheDocument();
  });

  it("tells the user when startup rolled back an interrupted load", async () => {
    mockedGetWorkspaceStatus.mockResolvedValue({
      databasePath: "/tmp/tradequill.sqlite3",
      attachmentsPath: "/tmp/attachments",
      safetyBackupsPath: "/tmp/safety-backups",
      hasRestorePrevious: false,
      schemaVersion: 4,
      interruptedRestore: true,
    });
    render(<App />);

    expect(
      await screen.findByText("上次恢复或加载数据库未完成，已保留恢复前数据。"),
    ).toBeInTheDocument();
  });
});

describe("Backup restore replacement", () => {
  const customer = {
    id: 1,
    name: "Before restore",
    company: "",
    email: "",
    phone: "",
    country: "",
    source: "",
    notes: "",
    createdAt: "",
    updatedAt: "",
  };
  const restoredBusiness = {
    customers: [{ ...customer, name: "Restored contact" }],
    inquiries: [],
    quotes: [],
    samples: [],
    tasks: [],
  };
  beforeEach(() => {
    mockedGetWorkspaceStatus.mockReset().mockResolvedValue({
      databasePath: "/tmp/tradequill.sqlite3",
      attachmentsPath: "/tmp/attachments",
      safetyBackupsPath: "/tmp/safety-backups",
      schemaVersion: 4,
      interruptedRestore: false,
      hasRestorePrevious: false,
    });
    mockedGetBusinessSnapshot.mockReset().mockResolvedValue({
      customers: [],
      inquiries: [],
      quotes: [],
      samples: [],
      tasks: [],
    });
    vi.mocked(prepareRestore)
      .mockReset()
      .mockResolvedValue({
        token: "restore-token",
        backup: {
          schemaVersion: 4,
          createdAt: "2026-11-30T10:00:00Z",
          sourcePlatform: "macos",
          counts: { customers: 1, orders: 0, knowledgeDocuments: 0 },
        },
        current: { customers: 0, orders: 0, knowledgeDocuments: 0 },
        targetSchemaVersion: 4,
      });
    vi.mocked(confirmRestore)
      .mockReset()
      .mockResolvedValue({ safetyBackupFileName: "恢复前-test.tqbackup" });
  });

  it("returns keyboard focus after restore reconnection while preserving the result and suspending navigation and reminders", async () => {
    const user = userEvent.setup();
    render(<App />);
    await waitFor(() =>
      expect(mockedGetBusinessSnapshot).toHaveBeenCalledOnce(),
    );
    await user.click(screen.getByRole("button", { name: "数据管理" }));
    const reconnect =
      deferred<Awaited<ReturnType<typeof getWorkspaceStatus>>>();
    mockedGetWorkspaceStatus.mockReturnValueOnce(reconnect.promise);
    await user.click(screen.getByRole("button", { name: "从备份恢复" }));
    expect(screen.getByRole("button", { name: "取消" })).toHaveFocus();
    expect(vi.mocked(useDailyReminder).mock.lastCall?.[0]).toBe(false);
    await user.keyboard("{Tab}{Enter}");
    expect(await screen.findByText("备份恢复成功")).toBeVisible();
    expect(screen.getByRole("button", { name: "客户管理" })).toBeDisabled();
    expect(screen.getByText(/恢复前-test.tqbackup/)).toBeVisible();
    await act(async () =>
      reconnect.resolve({
        databasePath: "/tmp/tradequill.sqlite3",
        attachmentsPath: "/tmp/attachments",
        safetyBackupsPath: "/tmp/safety-backups",
        schemaVersion: 4,
        interruptedRestore: false,
        hasRestorePrevious: false,
      }),
    );
    expect(screen.getByRole("button", { name: "客户管理" })).toBeEnabled();
    expect(screen.getByText("备份恢复成功")).toBeVisible();
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "从备份恢复" })).toHaveFocus(),
    );
    expect(vi.mocked(useDailyReminder).mock.lastCall).toEqual([true, 1]);
    expect(mockedGetBusinessSnapshot).toHaveBeenCalledTimes(2);
  });

  async function restore(user: ReturnType<typeof userEvent.setup>) {
    await user.click(screen.getByRole("button", { name: "数据管理" }));
    await user.click(screen.getByRole("button", { name: "从备份恢复" }));
    await user.click(
      within(await screen.findByRole("dialog")).getByRole("button", {
        name: "替换为此备份",
      }),
    );
    await screen.findByText("备份恢复成功");
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "客户管理" })).toBeEnabled(),
    );
  }

  it.each([true, false])(
    "reconnects authoritative storage after rejected restore (recovery required: %s)",
    async (recoveryRequired) => {
      const user = userEvent.setup();
      mockedGetBusinessSnapshot.mockResolvedValue({
        ...restoredBusiness,
        customers: [customer],
      });
      vi.mocked(confirmRestore).mockRejectedValueOnce(
        new Error("恢复任务报错，安全备份为 恢复前-safe.tqbackup。"),
      );
      render(<App />);
      await user.click(screen.getByRole("button", { name: "客户管理" }));
      await screen.findByRole("heading", { name: "Before restore" });
      if (recoveryRequired)
        mockedGetWorkspaceStatus.mockRejectedValueOnce(
          new Error("workspace unavailable until restart"),
        );
      await user.click(screen.getByRole("button", { name: "数据管理" }));
      await user.click(screen.getByRole("button", { name: "从备份恢复" }));
      await user.click(
        within(await screen.findByRole("dialog")).getByRole("button", {
          name: "替换为此备份",
        }),
      );
      expect(await screen.findByRole("alert")).toHaveTextContent(
        "恢复前-safe.tqbackup",
      );
      await waitFor(() =>
        expect(mockedGetWorkspaceStatus).toHaveBeenCalledTimes(2),
      );
      await waitFor(() =>
        expect(screen.getByRole("button", { name: "客户管理" })).toBeEnabled(),
      );
      if (recoveryRequired)
        expect(
          screen.getByRole("button", { name: "从备份恢复" }),
        ).toBeDisabled();
      await user.click(screen.getByRole("button", { name: "客户管理" }));
      if (recoveryRequired) {
        expect(
          screen.getByText("workspace unavailable until restart"),
        ).toBeVisible();
        expect(
          screen.queryByRole("heading", { name: "Before restore" }),
        ).not.toBeInTheDocument();
        expect(
          screen.queryByRole("button", { name: "新建" }),
        ).not.toBeInTheDocument();
      } else {
        expect(
          await screen.findByRole("heading", { name: "Before restore" }),
        ).toBeVisible();
        expect(mockedGetBusinessSnapshot).toHaveBeenCalledTimes(2);
      }
      expect(confirmRestore).toHaveBeenCalledOnce();
    },
  );

  it("retries a failed workspace read after successful restoration without replacing data twice", async () => {
    const user = userEvent.setup();
    render(<App />);
    await waitFor(() =>
      expect(mockedGetBusinessSnapshot).toHaveBeenCalledOnce(),
    );
    mockedGetWorkspaceStatus.mockRejectedValueOnce(
      new Error("read unavailable"),
    );
    await restore(user);
    expect(screen.getByText(/恢复已完成，但工作空间读取失败/)).toBeVisible();
    expect(screen.getByRole("button", { name: "从备份恢复" })).toBeDisabled();
    mockedGetBusinessSnapshot.mockResolvedValue(restoredBusiness);
    await user.click(screen.getByRole("button", { name: "重试" }));
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "客户管理" })).toBeEnabled(),
    );
    expect(screen.getByText("备份恢复成功")).toBeVisible();
    expect(confirmRestore).toHaveBeenCalledOnce();
    await user.click(screen.getByRole("button", { name: "客户管理" }));
    expect(
      await screen.findByRole("heading", { name: "Restored contact" }),
    ).toBeVisible();
  });

  it.each(["success", "failure"])(
    "fences late business and commerce %s after restoration",
    async (outcome) => {
      const user = userEvent.setup();
      const oldBusiness =
        deferred<Awaited<ReturnType<typeof getBusinessSnapshot>>>();
      const oldCommerce = deferred<CommerceSnapshot>();
      mockedGetBusinessSnapshot.mockReturnValueOnce(oldBusiness.promise);
      vi.mocked(getCommerceSnapshot).mockReturnValue(oldCommerce.promise);
      render(<App />);
      await waitFor(() =>
        expect(mockedGetBusinessSnapshot).toHaveBeenCalledOnce(),
      );
      mockedGetBusinessSnapshot.mockResolvedValue(restoredBusiness);
      vi.mocked(getCommerceSnapshot).mockResolvedValue({
        ...emptyCommerce,
        products: [
          {
            id: 1,
            code: "NEW",
            name: "Restored widget",
            unit: "pcs",
            parameters: [],
            moq: null,
            leadDaysMin: null,
            leadDaysMax: null,
            notes: "",
            archived: false,
          },
        ],
      });
      await restore(user);
      await user.click(screen.getByRole("button", { name: "客户管理" }));
      expect(
        await screen.findByRole("heading", { name: "Restored contact" }),
      ).toBeVisible();
      await act(async () => {
        if (outcome === "success") {
          oldBusiness.resolve({
            customers: [],
            inquiries: [],
            quotes: [],
            samples: [],
            tasks: [],
          });
          oldCommerce.resolve(emptyCommerce);
        } else {
          oldBusiness.reject(new Error("old business failure"));
          oldCommerce.reject(new Error("old commerce failure"));
        }
      });
      expect(
        screen.getByRole("heading", { name: "Restored contact" }),
      ).toBeVisible();
      await user.click(screen.getByRole("button", { name: "业务管理" }));
      await user.click(
        screen.getByRole("button", { name: "产品、报价与订单" }),
      );
      expect(await screen.findByText(/Restored widget/)).toBeVisible();
      expect(
        screen.queryByText(/old commerce failure|old business failure/),
      ).not.toBeInTheDocument();
    },
  );

  it("discards an old customer quote route even when restored data reuses the same IDs", async () => {
    const user = userEvent.setup();
    mockedGetBusinessSnapshot.mockResolvedValue({
      ...restoredBusiness,
      customers: [customer],
    });
    render(<App />);
    await user.click(screen.getByRole("button", { name: "客户管理" }));
    await screen.findByRole("heading", { name: "Before restore" });
    await user.click(screen.getByRole("button", { name: "为此客户选品报价" }));
    expect(await screen.findByText("选品生成报价")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "取消并放弃输入" }));
    mockedGetBusinessSnapshot.mockResolvedValue(restoredBusiness);
    await restore(user);
    await user.click(screen.getByRole("button", { name: "业务管理" }));
    await user.click(screen.getByRole("button", { name: "产品、报价与订单" }));
    expect(screen.getByRole("button", { name: "产品档案" })).toHaveAttribute(
      "aria-current",
      "page",
    );
    expect(screen.queryByText("选品生成报价")).not.toBeInTheDocument();
  });
});
