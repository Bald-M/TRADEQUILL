// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import {
  act,
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { getBusinessSnapshot } from "@/lib/business";
import {
  getCatalogSnapshot,
  getKnowledgeDocument,
  saveKnowledge,
  saveProduct,
  type KnowledgeDetail,
} from "@/lib/catalog";
import { getWorkspaceStatus } from "@/lib/workspace";
import { prepareRestore, confirmRestore } from "@/lib/backup";
import App from "./App";
import {
  getCommerceSnapshot,
  saveProduct as saveCommerceProduct,
} from "@/lib/commerce";

const { toggleTheme } = vi.hoisted(() => ({ toggleTheme: vi.fn() }));
vi.mock("@/hooks/use-daily-reminder", () => ({ useDailyReminder: () => "" }));
vi.mock("@/hooks/use-theme", () => ({
  useTheme: () => ({ dark: false, toggleTheme }),
}));
vi.mock("@/lib/workspace", () => ({ getWorkspaceStatus: vi.fn() }));
vi.mock("@/lib/backup", () => ({
  prepareRestore: vi.fn(),
  confirmRestore: vi.fn(),
  cancelRestore: vi.fn().mockResolvedValue(undefined),
  createBackup: vi.fn(),
  verifyBackup: vi.fn(),
  cleanupRestorePrevious: vi.fn(),
}));
vi.mock("@/lib/business", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/business")>();
  return { ...actual, getBusinessSnapshot: vi.fn() };
});
vi.mock("@/lib/catalog", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/catalog")>();
  return {
    ...actual,
    getCatalogSnapshot: vi.fn(),
    getKnowledgeDocument: vi.fn(),
    saveKnowledge: vi.fn(),
    saveProduct: vi.fn(),
  };
});

it("reloads same-ID knowledge detail after restoration and ignores a late previous body", async () => {
  const user = userEvent.setup();
  const document: KnowledgeDetail["document"] = {
    id: 1,
    title: "Same-ID manual",
    productId: null,
    tags: [],
    source: "Local",
    kind: "text",
    status: "confirmed",
    visibility: "public",
    conflictNote: "",
    archived: false,
    deleted: false,
    version: 1,
    format: "text",
    fileName: null,
    createdAt: "2026-11-30",
    updatedAt: "2026-11-30",
  };
  const detail: KnowledgeDetail = {
    document,
    pages: [{ page: 1, text: "Previous same-ID body" }],
    history: [],
  };
  let finishOld!: (value: KnowledgeDetail) => void;
  vi.mocked(getCatalogSnapshot).mockResolvedValue({
    products: [],
    documents: [document],
  });
  vi.mocked(getKnowledgeDocument).mockReturnValueOnce(
    new Promise((resolve) => {
      finishOld = resolve;
    }),
  );
  vi.mocked(getKnowledgeDocument).mockResolvedValue({
    ...detail,
    pages: [{ page: 1, text: "Restored same-ID body" }],
  });
  vi.mocked(prepareRestore).mockResolvedValue({
    token: "same-id-restore",
    backup: {
      schemaVersion: 4,
      createdAt: "2026-11-30T10:00:00Z",
      sourcePlatform: "macos",
      counts: { customers: 0, orders: 0, knowledgeDocuments: 1 },
    },
    current: { customers: 0, orders: 0, knowledgeDocuments: 1 },
    targetSchemaVersion: 4,
  });
  vi.mocked(confirmRestore).mockResolvedValue({
    safetyBackupFileName: "恢复前-test.tqbackup",
  });
  render(<App />);
  await waitFor(() => expect(getBusinessSnapshot).toHaveBeenCalled());
  await user.click(screen.getByRole("button", { name: "产品与知识库" }));
  await user.click(await screen.findByRole("button", { name: "知识资料" }));
  await user.click(
    await screen.findByRole("button", { name: /Same-ID manual.*v1/ }),
  );
  await waitFor(() => expect(getKnowledgeDocument).toHaveBeenCalledOnce());
  await user.click(screen.getByRole("button", { name: "数据管理" }));
  await user.click(screen.getByRole("button", { name: "从备份恢复" }));
  await user.click(
    within(await screen.findByRole("dialog")).getByRole("button", {
      name: "替换为此备份",
    }),
  );
  await screen.findByText("备份恢复成功");
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "产品与知识库" })).toBeEnabled(),
  );
  await user.click(screen.getByRole("button", { name: "产品与知识库" }));
  await user.click(await screen.findByRole("button", { name: "知识资料" }));
  await user.click(
    await screen.findByRole("button", { name: /Same-ID manual.*v1/ }),
  );
  expect(await screen.findByText("Restored same-ID body")).toBeVisible();
  await act(async () => finishOld(detail));
  expect(screen.getByText("Restored same-ID body")).toBeVisible();
  expect(screen.queryByText("Previous same-ID body")).not.toBeInTheDocument();
  expect(getCatalogSnapshot).toHaveBeenCalledTimes(2);
});

vi.mock("@/lib/commerce", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/commerce")>();
  return { ...actual, getCommerceSnapshot: vi.fn(), saveProduct: vi.fn() };
});
afterEach(cleanup);
beforeEach(() => {
  // Skip the first-launch tour; ProductTour.test.tsx covers it.
  localStorage.setItem("tradequill-tour", "done");
  vi.clearAllMocks();
  vi.mocked(getCommerceSnapshot).mockResolvedValue({
    products: [],
    suppliers: [],
    offers: [],
    quotes: [],
    orders: [],
    seller: "",
  });
  vi.mocked(getWorkspaceStatus).mockResolvedValue({
    databasePath: "/tmp/tradequill.sqlite3",
    attachmentsPath: "/tmp/attachments",
    safetyBackupsPath: "/tmp/safety-backups",
    hasRestorePrevious: false,
    schemaVersion: 3,
    interruptedRestore: false,
  });
  vi.mocked(getBusinessSnapshot).mockResolvedValue({
    customers: [],
    inquiries: [],
    quotes: [],
    samples: [],
    tasks: [],
  });
  vi.mocked(getCatalogSnapshot)
    .mockReset()
    .mockResolvedValue({ products: [], documents: [] });
  vi.mocked(saveProduct).mockReset();
  vi.mocked(saveKnowledge).mockReset();
});

async function openCatalog(user: ReturnType<typeof userEvent.setup>) {
  render(<App />);
  await waitFor(() => expect(getBusinessSnapshot).toHaveBeenCalledOnce());
  await user.click(screen.getByRole("button", { name: "产品与知识库" }));
  await screen.findByRole("button", { name: "新建产品" });
}

function leaveDialog() {
  return screen.getByRole("dialog", { name: "有未保存的内容" });
}

async function fillProduct(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole("button", { name: "新建产品" }));
  await user.type(screen.getByLabelText("产品编号 *"), "SKU-UNSAVED");
  await user.type(screen.getByLabelText("产品名称 *"), "尚未保存的型号");
  await user.type(screen.getByLabelText("计量单位 *"), "件");
}

describe("App unsaved input protection", () => {
  it("leaves an untouched form directly and asks only after input", async () => {
    const user = userEvent.setup();
    await openCatalog(user);
    await user.click(screen.getByRole("button", { name: "新建产品" }));
    await user.click(screen.getByRole("button", { name: "客户管理" }));
    expect(
      screen.getByRole("heading", { level: 1, name: "客户管理" }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("keeps editing with the draft and focus, then discards on request", async () => {
    const user = userEvent.setup();
    await openCatalog(user);
    await user.click(screen.getByRole("button", { name: "新建产品" }));
    await user.type(screen.getByLabelText("产品名称 *"), "尚未保存的型号");
    await user.click(screen.getByRole("button", { name: "产品与知识库" }));
    await user.click(screen.getByRole("button", { name: "产品档案" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    const customers = screen.getByRole("button", { name: "客户管理" });
    expect(customers).toBeEnabled();
    await user.click(customers);
    expect(
      within(leaveDialog()).getByRole("button", { name: "继续编辑" }),
    ).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await waitFor(() => expect(customers).toHaveFocus());
    expect(screen.getByLabelText("产品名称 *")).toHaveValue("尚未保存的型号");
    const theme = screen.getByRole("button", { name: "切换到深色主题" });
    await user.click(theme);
    expect(toggleTheme).toHaveBeenCalledOnce();

    await user.click(customers);
    await user.click(
      within(leaveDialog()).getByRole("button", { name: "继续编辑" }),
    );
    expect(screen.getByLabelText("产品名称 *")).toHaveValue("尚未保存的型号");

    await user.click(customers);
    await user.click(
      within(leaveDialog()).getByRole("button", { name: "放弃并离开" }),
    );
    expect(
      screen.getByRole("heading", { level: 1, name: "客户管理" }),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "产品与知识库" }));
    await user.click(await screen.findByRole("button", { name: "新建产品" }));
    expect(screen.getByLabelText("产品名称 *")).toHaveValue("");
    expect(saveProduct).not.toHaveBeenCalled();
  });

  it("guards switching catalog sections from the knowledge form", async () => {
    const user = userEvent.setup();
    await openCatalog(user);
    await user.click(screen.getByRole("button", { name: "知识资料" }));
    await user.click(screen.getByRole("button", { name: "新建资料" }));
    await user.type(screen.getByLabelText("资料标题 *"), "待核对手册");
    await user.type(screen.getByLabelText("资料正文 *"), "尚未确认的参数");
    await user.click(screen.getByRole("button", { name: "产品档案" }));
    // Save and leave runs the form's own validation: source is still missing.
    await user.click(
      within(leaveDialog()).getByRole("button", { name: "保存后离开" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "请检查标记的字段",
    );
    expect(screen.getByLabelText("资料标题 *")).toHaveValue("待核对手册");
    expect(screen.getByLabelText("资料正文 *")).toHaveValue("尚未确认的参数");
    expect(saveKnowledge).not.toHaveBeenCalled();
  });

  it("saves and then leaves through the form's own save", async () => {
    const user = userEvent.setup();
    vi.mocked(saveProduct).mockResolvedValue(undefined);
    await openCatalog(user);
    await fillProduct(user);
    await user.click(screen.getByRole("button", { name: "客户管理" }));
    await user.click(
      within(leaveDialog()).getByRole("button", { name: "保存后离开" }),
    );
    expect(
      await screen.findByRole("heading", { level: 1, name: "客户管理" }),
    ).toBeInTheDocument();
    expect(saveProduct).toHaveBeenCalledOnce();
    expect(saveProduct).toHaveBeenCalledWith(
      expect.objectContaining({ sku: "SKU-UNSAVED", name: "尚未保存的型号" }),
    );
  });

  it("does not repeat or unmount a save in progress", async () => {
    const user = userEvent.setup();
    let resolveSave!: () => void;
    vi.mocked(saveProduct).mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveSave = resolve;
        }),
    );
    await openCatalog(user);
    await fillProduct(user);
    await user.click(screen.getByRole("button", { name: "客户管理" }));
    await user.click(
      within(leaveDialog()).getByRole("button", { name: "保存后离开" }),
    );
    // Saving starts once the dialog has closed and released focus.
    expect(
      await screen.findByRole("button", { name: "保存中…" }),
    ).toBeDisabled();
    expect(
      screen.getByText("正在处理当前输入，完成后可切换页面。"),
    ).toBeVisible();
    for (const name of ["工作台", "客户管理", "知识资料"])
      expect(screen.getByRole("button", { name })).toBeDisabled();
    expect(screen.getByLabelText("产品编号 *")).toHaveValue("SKU-UNSAVED");
    await act(async () => resolveSave());
    expect(
      await screen.findByRole("heading", { level: 1, name: "客户管理" }),
    ).toBeInTheDocument();
    expect(saveProduct).toHaveBeenCalledOnce();
  });

  it("stays after a failed write with every input kept", async () => {
    const user = userEvent.setup();
    vi.mocked(saveProduct).mockRejectedValueOnce(new Error("保存失败，请重试"));
    await openCatalog(user);
    await fillProduct(user);
    await user.click(screen.getByRole("button", { name: "客户管理" }));
    await user.click(
      within(leaveDialog()).getByRole("button", { name: "保存后离开" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "保存失败，请重试",
    );
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.getByLabelText("产品编号 *")).toHaveValue("SKU-UNSAVED");
    expect(screen.getByLabelText("产品名称 *")).toHaveValue("尚未保存的型号");
    expect(screen.getByLabelText("计量单位 *")).toHaveValue("件");
    expect(screen.getByRole("button", { name: "创建产品" })).toBeEnabled();
    expect(
      screen.getByRole("heading", { level: 1, name: "产品与知识库" }),
    ).toBeInTheDocument();
  });

  it("keeps a written record from being saved twice when refresh fails", async () => {
    const user = userEvent.setup();
    vi.mocked(saveProduct).mockResolvedValue(undefined);
    await openCatalog(user);
    await fillProduct(user);
    vi.mocked(getCatalogSnapshot).mockRejectedValueOnce(new Error("读取超时"));
    await user.click(screen.getByRole("button", { name: "客户管理" }));
    await user.click(
      within(leaveDialog()).getByRole("button", { name: "保存后离开" }),
    );
    expect(
      await screen.findByText(/数据已保存，但界面刷新失败：读取超时/),
    ).toBeVisible();
    expect(
      screen.getByRole("heading", { level: 1, name: "产品与知识库" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "已保存" })).toBeDisabled();
    // The write is done, so leaving no longer asks and never saves again.
    await user.click(screen.getByRole("button", { name: "客户管理" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(
      screen.getByRole("heading", { level: 1, name: "客户管理" }),
    ).toBeInTheDocument();
    expect(saveProduct).toHaveBeenCalledOnce();
  });

  it("guards customer forms from the overview entry points", async () => {
    const user = userEvent.setup();
    render(<App />);
    await waitFor(() => expect(getBusinessSnapshot).toHaveBeenCalledOnce());
    await user.click(screen.getByRole("button", { name: "客户管理" }));
    await user.click(await screen.findByRole("button", { name: "新建" }));
    await user.type(screen.getByLabelText("客户姓名 *"), "未保存客户");
    await user.click(screen.getByRole("button", { name: "工作台" }));
    await user.click(
      within(leaveDialog()).getByRole("button", { name: "继续编辑" }),
    );
    expect(screen.getByLabelText("客户姓名 *")).toHaveValue("未保存客户");
    await user.click(screen.getByRole("button", { name: "工作台" }));
    await user.click(
      within(leaveDialog()).getByRole("button", { name: "放弃并离开" }),
    );
    expect(
      screen.getByRole("heading", {
        level: 1,
        name: "让每一次业务往来，井然有序。",
      }),
    ).toBeInTheDocument();
  });
});

it("asks before commerce module and page changes, and keeps input after a failed save", async () => {
  const user = userEvent.setup();
  vi.mocked(saveCommerceProduct).mockRejectedValue(new Error("Duplicate SKU"));
  render(<App />);
  await waitFor(() => expect(getBusinessSnapshot).toHaveBeenCalledOnce());
  await user.click(screen.getByRole("button", { name: "业务管理" }));
  await user.click(screen.getByRole("button", { name: "产品、报价与订单" }));
  await user.click(await screen.findByRole("button", { name: "新建产品" }));
  await user.type(screen.getByLabelText("产品编号 *"), "KEPT");
  await user.type(screen.getByLabelText("产品名称 *"), "Unsaved");
  await user.type(screen.getByLabelText("计量单位 *"), "pcs");
  expect(screen.getByRole("button", { name: "新建产品" })).toBeEnabled();
  await user.click(screen.getByRole("button", { name: "报价单" }));
  await user.click(
    within(leaveDialog()).getByRole("button", { name: "保存后离开" }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent("Duplicate SKU");
  expect(screen.getByLabelText("产品名称 *")).toHaveValue("Unsaved");
  expect(screen.getByRole("button", { name: "产品档案" })).toHaveAttribute(
    "aria-current",
    "page",
  );
  await user.click(screen.getByRole("button", { name: "跟进日历" }));
  await user.click(
    within(leaveDialog()).getByRole("button", { name: "放弃并离开" }),
  );
  expect(screen.getByRole("button", { name: "跟进日历" })).toHaveAttribute(
    "aria-current",
    "page",
  );
  expect(saveCommerceProduct).toHaveBeenCalledOnce();
});
