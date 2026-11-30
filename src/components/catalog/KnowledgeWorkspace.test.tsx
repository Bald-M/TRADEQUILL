// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  deleteKnowledge,
  getKnowledgeDocument,
  saveKnowledge,
  searchKnowledge,
  setKnowledgeArchived,
  type KnowledgeDetail,
  type KnowledgeSnippet,
  type ProductRecord,
} from "@/lib/catalog";
import { KnowledgeWorkspace } from "./KnowledgeWorkspace";

vi.mock("@/lib/catalog", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/catalog")>();
  return {
    ...actual,
    searchKnowledge: vi.fn(),
    getKnowledgeDocument: vi.fn(),
    setKnowledgeArchived: vi.fn(),
    deleteKnowledge: vi.fn(),
    saveKnowledge: vi.fn(),
  };
});

const products: ProductRecord[] = [1, 2].map((id) => ({
  id,
  sku: `SKU-${id}`,
  name: `型号 ${id}`,
  unit: "件",
  parameters: [],
  moq: null,
  leadTimeDays: null,
  leadTimeNote: "",
  archived: id === 2,
  createdAt: "2026-10-01",
  updatedAt: "2026-10-01",
}));
const detail: KnowledgeDetail = {
  document: {
    id: 3,
    title: "型号一手册",
    productId: 1,
    tags: ["容量"],
    source: "厂家手册",
    kind: "file",
    status: "confirmed",
    visibility: "public",
    conflictNote: "",
    archived: false,
    deleted: false,
    version: 2,
    format: "pdf",
    fileName: "manual.pdf",
    createdAt: "2026-10-01",
    updatedAt: "2026-10-02",
  },
  pages: [
    { page: 1, text: "介绍" },
    { page: 2, text: "容量为 250 ml。" },
  ],
  history: [
    {
      version: 2,
      format: "pdf",
      fileName: "manual.pdf",
      createdAt: "2026-10-02",
      current: true,
    },
    {
      version: 1,
      format: "pdf",
      fileName: "old.pdf",
      createdAt: "2026-10-01",
      current: false,
    },
  ],
};
const documents = [detail.document];
const snippet: KnowledgeSnippet = {
  documentId: 3,
  title: "型号一手册",
  productId: 1,
  productArchived: false,
  version: 2,
  page: 2,
  text: "容量为 250 ml。",
  source: "厂家手册",
  status: "confirmed",
  visibility: "public",
  format: "pdf",
  conflictNote: "",
};
const mockedSearch = vi.mocked(searchKnowledge);
const mockedDetail = vi.mocked(getKnowledgeDocument);
const mockedDelete = vi.mocked(deleteKnowledge);
const mockedSave = vi.mocked(saveKnowledge);
const mockedArchive = vi.mocked(setKnowledgeArchived);

afterEach(cleanup);
beforeEach(() => {
  mockedSearch.mockReset();
  mockedDetail.mockReset();
  mockedDelete.mockReset();
  mockedSave.mockReset();
  mockedArchive.mockReset();
});

function workspace(refresh = vi.fn().mockResolvedValue(undefined)) {
  return (
    <KnowledgeWorkspace
      documents={documents}
      products={products}
      refresh={refresh}
      onEditing={vi.fn()}
    />
  );
}

describe("local knowledge workspace", () => {
  it("searches over 100 master products with explicit all-products scope without enumerating IDs", async () => {
    const user = userEvent.setup();
    const largeCatalog = [
      ...products,
      ...Array.from({ length: 101 }, (_, index) => ({
        ...products[0],
        id: index + 3,
        sku: `SKU-${index + 3}`,
        name: `型号 ${index + 3}`,
      })),
    ];
    mockedSearch.mockImplementation(async (input) => {
      if (input.productIds.length > 100)
        throw new Error("产品范围超过 100 项上限");
      return input.allProducts || input.productIds.includes(1) ? [snippet] : [];
    });
    render(
      <KnowledgeWorkspace
        documents={documents}
        products={largeCatalog}
        refresh={vi.fn().mockResolvedValue(undefined)}
        onEditing={vi.fn()}
      />,
    );
    await user.type(screen.getByLabelText("关键词"), "容量");
    await user.click(screen.getByRole("button", { name: "搜索本地资料" }));
    expect(
      await screen.findByRole("button", { name: /型号一手册 · v2 · 第 2 页/ }),
    ).toBeInTheDocument();
    expect(mockedSearch).toHaveBeenCalledWith(
      expect.objectContaining({
        allProducts: true,
        productIds: [],
        includeGeneral: true,
      }),
    );

    await user.click(screen.getByRole("checkbox", { name: "全部产品（103）" }));
    await user.click(
      screen.getByRole("checkbox", { name: "SKU-103 · 型号 103" }),
    );
    await user.click(screen.getByRole("checkbox", { name: "包含通用资料" }));
    await user.click(screen.getByRole("button", { name: "搜索本地资料" }));
    expect(mockedSearch).toHaveBeenLastCalledWith(
      expect.objectContaining({
        allProducts: false,
        productIds: [103],
        includeGeneral: false,
      }),
    );
    expect(await screen.findByText(/选定范围没有匹配片段/)).toBeInTheDocument();
  });

  it.each(["all", "selected"] as const)(
    "retrieves native saved material with %s scope when the document cache is stale and empty",
    async (scope) => {
      const user = userEvent.setup();
      mockedSearch.mockImplementation(async (input) =>
        input.allProducts || input.productIds.includes(1) ? [snippet] : [],
      );
      render(
        <KnowledgeWorkspace
          documents={[]}
          products={products}
          refresh={vi.fn().mockRejectedValue(new Error("refresh failed"))}
          onEditing={vi.fn()}
        />,
      );
      if (scope === "selected") {
        await user.click(
          screen.getByRole("checkbox", { name: "全部产品（2）" }),
        );
        await user.click(
          screen.getByRole("checkbox", { name: "SKU-1 · 型号 1" }),
        );
      }
      await user.click(screen.getByRole("checkbox", { name: "包含通用资料" }));
      await user.type(screen.getByLabelText("关键词"), "容量");
      await user.click(screen.getByRole("button", { name: "搜索本地资料" }));
      expect(
        await screen.findByRole("button", {
          name: /型号一手册 · v2 · 第 2 页/,
        }),
      ).toBeInTheDocument();
      expect(mockedSearch).toHaveBeenCalledWith(
        expect.objectContaining({
          allProducts: scope === "all",
          productIds: scope === "all" ? [] : [1],
          includeGeneral: false,
        }),
      );
    },
  );

  it("sends only explicitly selected product and general-material scopes", async () => {
    const user = userEvent.setup();
    mockedSearch.mockResolvedValue([]);
    render(workspace());
    await user.click(screen.getByRole("checkbox", { name: "全部产品（2）" }));
    await user.click(screen.getByRole("checkbox", { name: "SKU-1 · 型号 1" }));
    await user.click(screen.getByRole("checkbox", { name: "包含通用资料" }));
    await user.click(
      screen.getByRole("checkbox", { name: "只检索已确认资料" }),
    );
    await user.click(
      screen.getByRole("checkbox", { name: "只检索对外可用资料" }),
    );
    await user.type(screen.getByLabelText("关键词"), "容量");
    await user.type(screen.getByLabelText("标签筛选"), "规格、规格");
    await user.click(screen.getByRole("button", { name: "搜索本地资料" }));
    expect(mockedSearch).toHaveBeenCalledWith({
      query: "容量",
      allProducts: false,
      productIds: [1],
      documentIds: [],
      includeGeneral: false,
      tags: ["规格"],
      confirmedOnly: true,
      publicOnly: true,
    });
    expect(await screen.findByText(/选定范围没有匹配片段/)).toBeInTheDocument();
  });

  it("keeps generic-only scope explicit and never expands it to all products", async () => {
    const user = userEvent.setup();
    mockedSearch.mockResolvedValue([]);
    render(workspace());
    await user.click(screen.getByRole("checkbox", { name: "全部产品（2）" }));
    await user.type(screen.getByLabelText("关键词"), "保养");
    await user.click(screen.getByRole("button", { name: "搜索本地资料" }));
    expect(mockedSearch).toHaveBeenCalledWith(
      expect.objectContaining({
        allProducts: false,
        productIds: [],
        includeGeneral: true,
      }),
    );
  });

  it("drops a late response when the user changes the search scope", async () => {
    const user = userEvent.setup();
    let resolveSearch!: (results: KnowledgeSnippet[]) => void;
    mockedSearch.mockImplementation(
      () =>
        new Promise((resolve) => {
          resolveSearch = resolve;
        }),
    );
    render(workspace());
    await user.type(screen.getByLabelText("关键词"), "容量");
    await user.click(screen.getByRole("button", { name: "搜索本地资料" }));
    await user.click(screen.getByRole("checkbox", { name: "包含通用资料" }));
    resolveSearch([snippet]);
    await waitFor(() =>
      expect(
        screen.queryByRole("region", { name: "检索结果" }),
      ).not.toBeInTheDocument(),
    );
    expect(screen.queryByText("容量为 250 ml。")).not.toBeInTheDocument();
  });

  describe("selected document scope", () => {
    const general = {
      ...detail.document,
      id: 4,
      title: "通用保养说明",
      productId: null,
    };
    const scoped = (docs = [detail.document, general]) => (
      <KnowledgeWorkspace
        documents={docs}
        products={products}
        refresh={vi.fn().mockResolvedValue(undefined)}
        onEditing={vi.fn()}
      />
    );

    it("searches one or several selected documents and shows the effective scope", async () => {
      const user = userEvent.setup();
      mockedSearch.mockResolvedValue([]);
      render(scoped());
      expect(
        screen.getByText(/实际检索范围：全部产品（2）的资料 \+ 通用资料/),
      ).toBeInTheDocument();
      await user.click(
        screen.getByRole("checkbox", { name: "型号一手册 · SKU-1" }),
      );
      expect(
        screen.getByRole("checkbox", { name: "包含通用资料" }),
      ).toBeDisabled();
      await user.click(
        screen.getByRole("checkbox", { name: "只检索已确认资料" }),
      );
      expect(
        screen.getByText(
          "实际检索范围：仅所选 1 份资料（型号一手册）；需同时满足：已确认。",
        ),
      ).toBeInTheDocument();
      await user.type(screen.getByLabelText("关键词"), "容量");
      await user.click(screen.getByRole("button", { name: "搜索本地资料" }));
      expect(mockedSearch).toHaveBeenLastCalledWith(
        expect.objectContaining({
          documentIds: [3],
          confirmedOnly: true,
          allProducts: false,
          productIds: [],
          includeGeneral: false,
        }),
      );
      expect(
        await screen.findByText(/选定范围没有匹配片段/),
      ).toBeInTheDocument();

      await user.click(
        screen.getByRole("checkbox", { name: "通用保养说明 · 通用资料" }),
      );
      expect(
        screen.queryByRole("region", { name: "检索结果" }),
      ).not.toBeInTheDocument();
      await user.click(screen.getByRole("button", { name: "搜索本地资料" }));
      expect(mockedSearch).toHaveBeenLastCalledWith(
        expect.objectContaining({ documentIds: [3, 4] }),
      );

      await user.click(screen.getByRole("button", { name: "清除资料范围" }));
      expect(
        screen.getByRole("checkbox", { name: "包含通用资料" }),
      ).toBeEnabled();
      expect(
        screen.queryByRole("button", { name: "清除资料范围" }),
      ).not.toBeInTheDocument();
      await user.click(screen.getByRole("button", { name: "搜索本地资料" }));
      expect(mockedSearch).toHaveBeenLastCalledWith(
        expect.objectContaining({ documentIds: [], includeGeneral: true }),
      );
    });

    it("drops a late response when the selected documents change", async () => {
      const user = userEvent.setup();
      let resolveSearch!: (results: KnowledgeSnippet[]) => void;
      mockedSearch.mockImplementation(
        () =>
          new Promise((resolve) => {
            resolveSearch = resolve;
          }),
      );
      render(scoped());
      await user.type(screen.getByLabelText("关键词"), "容量");
      await user.click(screen.getByRole("button", { name: "搜索本地资料" }));
      await user.click(
        screen.getByRole("checkbox", { name: "型号一手册 · SKU-1" }),
      );
      await act(async () => resolveSearch([snippet]));
      expect(
        screen.queryByRole("region", { name: "检索结果" }),
      ).not.toBeInTheDocument();
      expect(screen.queryByText("容量为 250 ml。")).not.toBeInTheDocument();
    });

    it.each(["archive", "delete", "revision"] as const)(
      "drops pending results after a selected document changes: %s",
      async (change) => {
        const user = userEvent.setup();
        let resolveSearch!: (results: KnowledgeSnippet[]) => void;
        mockedSearch.mockImplementation(
          () => new Promise((resolve) => (resolveSearch = resolve)),
        );
        const { rerender } = render(scoped());
        await user.click(
          screen.getByRole("checkbox", { name: "型号一手册 · SKU-1" }),
        );
        await user.type(screen.getByLabelText("关键词"), "容量");
        await user.click(screen.getByRole("button", { name: "搜索本地资料" }));
        expect(screen.getByText("正在检索选定范围…")).toBeInTheDocument();
        rerender(
          scoped([
            {
              ...detail.document,
              archived: change === "archive",
              deleted: change === "delete",
              version: change === "revision" ? 3 : 2,
            },
            general,
          ]),
        );
        await act(async () => resolveSearch([snippet]));
        expect(screen.queryByText("正在检索选定范围…")).not.toBeInTheDocument();
        expect(
          screen.queryByRole("region", { name: "检索结果" }),
        ).not.toBeInTheDocument();
        expect(screen.queryByText("容量为 250 ml。")).not.toBeInTheDocument();
      },
    );

    it("removes archived or deleted documents from the selection", async () => {
      const user = userEvent.setup();
      mockedSearch.mockResolvedValue([]);
      const { rerender } = render(scoped());
      await user.click(
        screen.getByRole("checkbox", { name: "型号一手册 · SKU-1" }),
      );
      await user.click(
        screen.getByRole("checkbox", { name: "通用保养说明 · 通用资料" }),
      );
      rerender(scoped([{ ...detail.document, archived: true }, general]));
      expect(
        screen.queryByRole("checkbox", { name: "型号一手册 · SKU-1" }),
      ).not.toBeInTheDocument();
      expect(
        screen.getByText(/仅所选 1 份资料（通用保养说明）/),
      ).toBeInTheDocument();
      rerender(scoped([detail.document]));
      expect(
        screen.getByRole("checkbox", { name: "型号一手册 · SKU-1" }),
      ).not.toBeChecked();
      expect(
        screen.getByText(/实际检索范围：全部产品（2）的资料 \+ 通用资料/),
      ).toBeInTheDocument();
      await user.type(screen.getByLabelText("关键词"), "容量");
      await user.click(screen.getByRole("button", { name: "搜索本地资料" }));
      expect(mockedSearch).toHaveBeenLastCalledWith(
        expect.objectContaining({ documentIds: [] }),
      );
    });

    it("keeps the selection on failure and allows retrying then opening the current source", async () => {
      const user = userEvent.setup();
      mockedSearch
        .mockRejectedValueOnce(
          new Error("所选资料已删除或归档，请重新选择检索范围。"),
        )
        .mockResolvedValueOnce([snippet]);
      mockedDetail.mockResolvedValue(detail);
      render(scoped());
      await user.click(
        screen.getByRole("checkbox", { name: "型号一手册 · SKU-1" }),
      );
      await user.type(screen.getByLabelText("关键词"), "容量");
      await user.click(screen.getByRole("button", { name: "搜索本地资料" }));
      expect(
        await screen.findByText("所选资料已删除或归档，请重新选择检索范围。"),
      ).toBeInTheDocument();
      expect(
        screen.getByRole("checkbox", { name: "型号一手册 · SKU-1" }),
      ).toBeChecked();
      await user.click(screen.getByRole("button", { name: "搜索本地资料" }));
      const result = await screen.findByRole("button", {
        name: /型号一手册 · v2 · 第 2 页/,
      });
      result.focus();
      await user.keyboard("{Enter}");
      expect(mockedDetail).toHaveBeenLastCalledWith(3);
      expect(
        await screen.findByRole("heading", { name: "第 2 页 · v2" }),
      ).toHaveFocus();
    });
  });

  it("opens the cited PDF page and marks an old version visibly", async () => {
    const user = userEvent.setup();
    mockedSearch.mockResolvedValue([{ ...snippet, version: 1 }]);
    mockedDetail.mockResolvedValue(detail);
    render(workspace());
    await user.type(screen.getByLabelText("关键词"), "容量");
    await user.click(screen.getByRole("button", { name: "搜索本地资料" }));
    await user.click(
      await screen.findByRole("button", { name: /型号一手册 · v1 · 第 2 页/ }),
    );
    expect(mockedDetail).toHaveBeenCalledWith(3);
    expect(
      await screen.findByText(/刚才的引用为旧版本 v1/),
    ).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "第 2 页 · v2" })).toHaveFocus();
    expect(screen.getByText(/v1 · 旧版本，引用需核对/)).toBeInTheDocument();
  });

  it("requires explicit deletion, removes search snippets, and shows the tombstone", async () => {
    const user = userEvent.setup();
    mockedSearch.mockResolvedValue([snippet]);
    mockedDetail.mockResolvedValueOnce(detail).mockResolvedValueOnce({
      document: { ...detail.document, title: "已删除资料", deleted: true },
      pages: [],
      history: [],
    });
    mockedDelete.mockResolvedValue();
    const refresh = vi.fn().mockResolvedValue(undefined);
    render(workspace(refresh));
    await user.type(screen.getByLabelText("关键词"), "容量");
    await user.click(screen.getByRole("button", { name: "搜索本地资料" }));
    await user.click(
      await screen.findByRole("button", { name: /型号一手册 · v2 · 第 2 页/ }),
    );
    await user.click(await screen.findByRole("button", { name: "删除资料" }));
    expect(mockedDelete).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "确认永久删除" }));
    expect(mockedDelete).toHaveBeenCalledOnce();
    expect(mockedDelete).toHaveBeenCalledWith(3);
    expect(refresh).toHaveBeenCalledOnce();
    expect(await screen.findByText(/来源已删除。原文/)).toBeInTheDocument();
    expect(
      screen.queryByRole("region", { name: "检索结果" }),
    ).not.toBeInTheDocument();
  });
});

describe("knowledge detail after saves and refreshes", () => {
  function textDetail(
    version: number,
    body: string,
    changes: Partial<KnowledgeDetail["document"]> = {},
  ): KnowledgeDetail {
    return {
      document: {
        ...detail.document,
        kind: "text",
        format: "text",
        fileName: null,
        version,
        updatedAt: `2026-10-0${version}`,
        ...changes,
      },
      pages: [{ page: 1, text: body }],
      history: [
        {
          version,
          format: "text",
          fileName: null,
          createdAt: `2026-10-0${version}`,
          current: true,
        },
      ],
    };
  }
  const v1 = textDetail(1, "旧正文 v1");
  const v2 = textDetail(2, "新正文 v2");

  function view(
    docs: KnowledgeDetail["document"][],
    refresh = vi.fn().mockResolvedValue(undefined),
  ) {
    return (
      <KnowledgeWorkspace
        documents={docs}
        products={products}
        refresh={refresh}
        onEditing={vi.fn()}
      />
    );
  }

  it("re-reads the detail after a saved revision whose refresh failed, without saving twice", async () => {
    const user = userEvent.setup();
    mockedDetail.mockResolvedValueOnce(v1).mockResolvedValue(v2);
    mockedSave.mockResolvedValue();
    const refresh = vi
      .fn()
      .mockRejectedValueOnce(new Error("列表读取失败"))
      .mockResolvedValue(undefined);
    const { rerender } = render(view([v1.document], refresh));
    await user.click(screen.getByRole("button", { name: /型号一手册/ }));
    expect(await screen.findByText("旧正文 v1")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "更正或更新版本" }));
    await user.click(screen.getByRole("button", { name: "保存新版本" }));
    expect(
      await screen.findByText(/数据已保存，但界面刷新失败/),
    ).toBeInTheDocument();
    expect(mockedSave).toHaveBeenCalledOnce();
    expect(mockedSave.mock.calls[0][0].expectedVersion).toBe(1);

    await user.click(screen.getByRole("button", { name: "关闭" }));
    expect(await screen.findByText("新正文 v2")).toBeInTheDocument();
    expect(screen.queryByText("旧正文 v1")).not.toBeInTheDocument();

    // The user then refreshes the catalog successfully.
    rerender(view([v2.document], refresh));
    expect(await screen.findByText("v2 · 2026-10-02")).toBeInTheDocument();
    expect(screen.getByText("新正文 v2")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "更正或更新版本" }));
    await user.click(screen.getByRole("button", { name: "保存新版本" }));
    await waitFor(() => expect(mockedSave).toHaveBeenCalledTimes(2));
    expect(mockedSave.mock.calls[1][0].expectedVersion).toBe(2);
  });

  it("keeps the open detail when a refresh leaves the selected document unchanged", async () => {
    const user = userEvent.setup();
    mockedDetail.mockResolvedValue(v1);
    const { rerender } = render(view([v1.document]));
    await user.click(screen.getByRole("button", { name: /型号一手册/ }));
    expect(await screen.findByText("旧正文 v1")).toBeInTheDocument();
    rerender(view([{ ...v1.document }]));
    expect(screen.getByText("旧正文 v1")).toBeInTheDocument();
    expect(mockedDetail).toHaveBeenCalledOnce();
  });

  it("hides the old body when re-reading after a refresh fails", async () => {
    const user = userEvent.setup();
    mockedDetail
      .mockResolvedValueOnce(v1)
      .mockRejectedValueOnce(new Error("详情读取失败"))
      .mockResolvedValue(v2);
    const { rerender } = render(view([v1.document]));
    await user.click(screen.getByRole("button", { name: /型号一手册/ }));
    expect(await screen.findByText("旧正文 v1")).toBeInTheDocument();

    rerender(view([v2.document]));
    expect(await screen.findByText(/详情读取失败/)).toBeInTheDocument();
    expect(screen.queryByText("旧正文 v1")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "重试读取资料" }));
    expect(await screen.findByText("新正文 v2")).toBeInTheDocument();
  });

  it("keeps the saved-but-not-refreshed notice while re-reading an archived document", async () => {
    const user = userEvent.setup();
    const archived = textDetail(1, "旧正文 v1", { archived: true });
    mockedDetail.mockResolvedValueOnce(v1).mockResolvedValue(archived);
    mockedArchive.mockResolvedValue();
    let rejectRefresh: (error: Error) => void = () => {};
    const refresh = vi.fn().mockReturnValue(
      new Promise<void>((_, reject) => {
        rejectRefresh = reject;
      }),
    );
    render(view([v1.document], refresh));
    await user.click(screen.getByRole("button", { name: /型号一手册/ }));
    expect(await screen.findByText("旧正文 v1")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "归档资料" }));
    expect(
      await screen.findByText(/资料已归档，当前检索和默认问答不能使用/),
    ).toBeInTheDocument();
    await act(async () => rejectRefresh(new Error("列表读取失败")));
    expect(
      screen.getByText(/资料归档状态已保存，但界面刷新失败/),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "重试刷新" })).toBeEnabled();
    expect(mockedArchive).toHaveBeenCalledOnce();
  });

  it("re-reads archive changes and ignores a late read from before the refresh", async () => {
    const user = userEvent.setup();
    let resolveStale: (value: KnowledgeDetail) => void = () => {};
    const archived = textDetail(2, "新正文 v2", { archived: true });
    mockedDetail
      .mockReturnValueOnce(
        new Promise((resolve) => {
          resolveStale = resolve;
        }),
      )
      .mockResolvedValue(archived);
    const { rerender } = render(view([v1.document]));
    await user.click(screen.getByRole("button", { name: /型号一手册/ }));
    rerender(view([archived.document]));
    expect(
      await screen.findByText(/资料已归档，当前检索和默认问答不能使用/),
    ).toBeInTheDocument();
    await act(async () => resolveStale(v1));
    expect(screen.getByText("新正文 v2")).toBeInTheDocument();
    expect(screen.queryByText("旧正文 v1")).not.toBeInTheDocument();
  });
});
