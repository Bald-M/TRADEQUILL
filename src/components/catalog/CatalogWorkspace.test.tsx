// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  getCatalogSnapshot,
  getKnowledgeDocument,
  type ProductRecord,
  type KnowledgeSummary,
} from "@/lib/catalog";
import { UnsavedChangesProvider } from "@/components/ui/unsaved-changes";
import { CatalogWorkspace } from "./CatalogWorkspace";

vi.mock("@/lib/catalog", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/catalog")>();
  return {
    ...actual,
    getCatalogSnapshot: vi.fn(),
    getKnowledgeDocument: vi.fn(),
  };
});
afterEach(cleanup);
beforeEach(() => vi.mocked(getCatalogSnapshot).mockReset());

it("shows real loading and read failure with a working retry", async () => {
  const user = userEvent.setup();
  let rejectRead!: (failure: Error) => void;
  vi.mocked(getCatalogSnapshot)
    .mockImplementationOnce(
      () =>
        new Promise((_, reject) => {
          rejectRead = reject;
        }),
    )
    .mockResolvedValueOnce({ products: [], documents: [] });
  render(<CatalogWorkspace />);
  expect(screen.getByRole("status")).toHaveTextContent(
    "正在读取本地产品与资料",
  );
  rejectRead(new Error("数据库暂不可用"));
  expect(await screen.findByRole("alert")).toHaveTextContent("数据库暂不可用");
  await user.click(screen.getByRole("button", { name: "刷新资料" }));
  expect(await screen.findByText(/尚无产品档案/)).toBeInTheDocument();
  expect(getCatalogSnapshot).toHaveBeenCalledTimes(2);
  await user.click(screen.getByRole("button", { name: "知识资料" }));
  expect(screen.getByText(/资料库为空/)).toBeInTheDocument();
});

it.each(["products", "knowledge"] as const)(
  "protects %s drafts when selecting a saved record",
  async (kind) => {
    const product: ProductRecord = {
      id: 1,
      sku: "TQ-1",
      name: "Saved product",
      unit: "pcs",
      parameters: [],
      moq: null,
      leadTimeDays: null,
      leadTimeNote: "",
      archived: false,
      createdAt: "",
      updatedAt: "",
    };
    const document: KnowledgeSummary = {
      id: 1,
      title: "Saved manual",
      productId: null,
      tags: [],
      source: "Manual",
      kind: "text",
      status: "confirmed",
      visibility: "public",
      conflictNote: "",
      archived: false,
      deleted: false,
      version: 1,
      format: "text",
      fileName: null,
      createdAt: "",
      updatedAt: "",
    };
    vi.mocked(getCatalogSnapshot).mockResolvedValue({
      products: [product],
      documents: [document],
    });
    vi.mocked(getKnowledgeDocument).mockResolvedValue({
      document,
      pages: [{ page: 1, text: "Saved body" }],
      history: [],
    });
    const user = userEvent.setup();
    render(
      <UnsavedChangesProvider>
        <CatalogWorkspace />
      </UnsavedChangesProvider>,
    );
    if (kind === "knowledge")
      await user.click(screen.getByRole("button", { name: "知识资料" }));
    await user.click(
      await screen.findByRole("button", {
        name: kind === "products" ? "新建产品" : "新建资料",
      }),
    );
    const label = kind === "products" ? "产品名称 *" : "资料标题 *";
    await user.type(screen.getByLabelText(label), "unsaved draft");
    const saved = () =>
      screen.getByRole("button", {
        name: kind === "products" ? /TQ-1.*Saved product/ : /Saved manual.*v1/,
      });
    await user.click(saved());
    await user.click(screen.getByRole("button", { name: "继续编辑" }));
    expect(screen.getByLabelText(label)).toHaveValue("unsaved draft");
    await user.click(saved());
    await user.click(screen.getByRole("button", { name: "放弃并离开" }));
    expect(screen.queryByLabelText(label)).not.toBeInTheDocument();
    expect(
      await screen.findByText(
        kind === "products" ? "Saved product" : "Saved body",
        kind === "products" ? { selector: "h3" } : undefined,
      ),
    ).toBeVisible();
  },
);
