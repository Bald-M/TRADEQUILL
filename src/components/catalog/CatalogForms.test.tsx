// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  previewKnowledgeImport,
  releaseKnowledgePreview,
  saveKnowledge,
  saveProduct,
  type KnowledgeDetail,
  type ProductRecord,
} from "@/lib/catalog";
import { KnowledgeForm, ProductForm } from "./CatalogForms";
import { chooseSelectOption } from "@/test/select";

vi.mock("@/lib/catalog", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/catalog")>();
  return {
    ...actual,
    saveProduct: vi.fn(),
    saveKnowledge: vi.fn(),
    previewKnowledgeImport: vi.fn(),
    releaseKnowledgePreview: vi.fn(),
  };
});

const productSave = vi.mocked(saveProduct);
const knowledgeSave = vi.mocked(saveKnowledge);
const previewImport = vi.mocked(previewKnowledgeImport);
const releasePreview = vi.mocked(releaseKnowledgePreview);
// Previews in fixtures stay valid for the whole test unless a test expires them.
const soon = new Date(Date.now() + 15 * 60_000).toISOString();

const detail: KnowledgeDetail = {
  document: {
    id: 4,
    title: "保养指南",
    productId: null,
    tags: ["保养"],
    source: "手册 v2",
    kind: "text",
    status: "confirmed",
    visibility: "public",
    conflictNote: "旧手册水温不同",
    archived: false,
    deleted: false,
    version: 2,
    format: "text",
    fileName: "",
    createdAt: "2026-10-01",
    updatedAt: "2026-10-02",
  },
  pages: [{ page: 1, text: "请用温水清洁。" }],
  history: [
    {
      version: 2,
      format: "text",
      fileName: "",
      createdAt: "2026-10-02",
      current: true,
    },
  ],
};

afterEach(cleanup);
afterEach(() => vi.useRealTimers());
beforeEach(() => {
  productSave.mockReset();
  knowledgeSave.mockReset();
  previewImport.mockReset();
  releasePreview.mockReset();
  releasePreview.mockResolvedValue();
});

async function fillProduct(user: ReturnType<typeof userEvent.setup>) {
  await user.type(screen.getByLabelText("产品编号 *"), "SKU-A");
  await user.type(screen.getByLabelText("产品名称 *"), "测试产品");
  await user.type(screen.getByLabelText("计量单位 *"), "千克");
}

describe("ProductForm", () => {
  it("preserves input and rejects zero MOQ or ambiguous lead time", async () => {
    const user = userEvent.setup();
    render(<ProductForm onSaved={vi.fn()} onCancel={vi.fn()} />);
    await fillProduct(user);
    await user.type(screen.getByLabelText("MOQ"), "0");
    await user.type(screen.getByLabelText("交期（天）"), "7");
    await user.click(screen.getByRole("button", { name: "创建产品" }));
    expect(productSave).not.toHaveBeenCalled();
    expect(screen.getByLabelText("MOQ")).toHaveValue("0");
    expect(screen.getByLabelText("交期含义")).toHaveAttribute(
      "aria-invalid",
      "true",
    );
    expect(screen.getByRole("alert")).toHaveFocus();
  });

  it("saves named parameters and preserves unknown quantities as null", async () => {
    const user = userEvent.setup();
    productSave.mockResolvedValue();
    const onSaved = vi.fn().mockResolvedValue(undefined);
    render(<ProductForm onSaved={onSaved} onCancel={vi.fn()} />);
    await fillProduct(user);
    await user.click(screen.getByRole("button", { name: "添加参数" }));
    await user.type(screen.getByLabelText("参数 1 名称"), "材质");
    await user.type(screen.getByLabelText("参数 1 值"), "不锈钢");
    await user.click(screen.getByRole("button", { name: "创建产品" }));
    expect(productSave).toHaveBeenCalledWith(
      expect.objectContaining({
        moq: null,
        leadTimeDays: null,
        parameters: [{ name: "材质", value: "不锈钢" }],
      }),
    );
    expect(onSaved).toHaveBeenCalledOnce();
  });

  it("marks only missing parameter fields and describes how to correct them", async () => {
    const user = userEvent.setup();
    productSave.mockResolvedValue();
    render(
      <ProductForm
        onSaved={vi.fn().mockResolvedValue(undefined)}
        onCancel={vi.fn()}
      />,
    );
    await fillProduct(user);
    await user.click(screen.getByRole("button", { name: "添加参数" }));
    await user.type(screen.getByLabelText("参数 1 名称"), " ");
    await user.type(screen.getByLabelText("参数 1 值"), "不锈钢");
    await user.click(screen.getByRole("button", { name: "添加参数" }));
    await user.type(screen.getByLabelText("参数 2 名称"), "颜色");
    await user.click(screen.getByRole("button", { name: "创建产品" }));

    expect(productSave).not.toHaveBeenCalled();
    const missingName = screen.getByLabelText("参数 1 名称");
    const missingValue = screen.getByLabelText("参数 2 值");
    for (const input of [missingName, missingValue]) {
      expect(input).toBeInvalid();
      expect(input).toHaveAccessibleDescription(
        "每项参数都需填写名称和值，空行可移除。",
      );
    }
    expect(screen.getByLabelText("参数 1 值")).toBeValid();
    expect(screen.getByLabelText("参数 1 值")).toHaveValue("不锈钢");
    expect(screen.getByLabelText("参数 2 名称")).toBeValid();

    await user.clear(missingName);
    await user.type(missingName, "材质");
    await user.type(missingValue, "银色");
    await user.click(screen.getByRole("button", { name: "创建产品" }));
    expect(productSave).toHaveBeenCalledWith(
      expect.objectContaining({
        parameters: [
          { name: "材质", value: "不锈钢" },
          { name: "颜色", value: "银色" },
        ],
      }),
    );
  });

  it("keeps a failed SKU save editable for correction and retry", async () => {
    const user = userEvent.setup();
    productSave
      .mockRejectedValueOnce(new Error("产品编号已存在"))
      .mockResolvedValueOnce();
    render(
      <ProductForm
        onSaved={vi.fn().mockResolvedValue(undefined)}
        onCancel={vi.fn()}
      />,
    );
    await fillProduct(user);
    await user.click(screen.getByRole("button", { name: "创建产品" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "产品编号已存在",
    );
    const sku = screen.getByLabelText("产品编号 *");
    expect(sku).toHaveValue("SKU-A");
    await user.clear(sku);
    await user.type(sku, "SKU-B");
    await user.click(screen.getByRole("button", { name: "创建产品" }));
    expect(productSave).toHaveBeenCalledTimes(2);
    expect(productSave).toHaveBeenLastCalledWith(
      expect.objectContaining({ sku: "SKU-B" }),
    );
  });

  it("does not repeat a committed save after refresh failure", async () => {
    const user = userEvent.setup();
    productSave.mockResolvedValue();
    render(
      <ProductForm
        onSaved={vi.fn().mockRejectedValue(new Error("刷新失败"))}
        onCancel={vi.fn()}
      />,
    );
    await fillProduct(user);
    await user.click(screen.getByRole("button", { name: "创建产品" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("数据已保存");
    expect(screen.getByRole("button", { name: "已保存" })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "已保存" }));
    expect(productSave).toHaveBeenCalledOnce();
  });
});

describe("KnowledgeForm", () => {
  const products: ProductRecord[] = [
    {
      id: 17,
      sku: "SKU-A",
      name: "测试产品",
      unit: "件",
      parameters: [],
      moq: null,
      leadTimeDays: null,
      leadTimeNote: "",
      archived: false,
      createdAt: "2026-10-01",
      updatedAt: "2026-10-02",
    },
    {
      id: 41,
      sku: "SKU-OLD",
      name: "历史产品",
      unit: "件",
      parameters: [],
      moq: null,
      leadTimeDays: null,
      leadTimeNote: "",
      archived: true,
      createdAt: "2026-10-01",
      updatedAt: "2026-10-02",
    },
  ];

  async function fillKnowledge(user: ReturnType<typeof userEvent.setup>) {
    await user.type(screen.getByLabelText("资料标题 *"), "手册");
    await user.type(screen.getByLabelText("资料来源 *"), "合成样本");
    await user.type(screen.getByLabelText("资料正文 *"), "请使用温水。");
  }

  it("preserves dropdown values after failure and maps product IDs and general scope", async () => {
    const user = userEvent.setup();
    knowledgeSave
      .mockRejectedValueOnce(new Error("保存失败，请重试"))
      .mockResolvedValueOnce();
    render(
      <KnowledgeForm
        products={products}
        onSaved={vi.fn().mockResolvedValue(undefined)}
        onCancel={vi.fn()}
      />,
    );
    expect(
      screen.getByRole("combobox", { name: "关联产品" }),
    ).toHaveTextContent("通用资料");
    await fillKnowledge(user);
    await chooseSelectOption("关联产品", "SKU-A · 测试产品");
    await chooseSelectOption("资料类型", "FAQ（问答）");
    await chooseSelectOption("确认状态", "已确认");
    await chooseSelectOption("使用范围", "对外可用");
    await user.click(screen.getByRole("button", { name: "保存资料" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("保存失败");
    expect(knowledgeSave).toHaveBeenCalledWith(
      expect.objectContaining({
        productId: 17,
        kind: "faq",
        status: "confirmed",
        visibility: "public",
      }),
    );
    for (const [label, value] of [
      ["关联产品", "SKU-A · 测试产品"],
      ["资料类型", "FAQ（问答）"],
      ["确认状态", "已确认"],
      ["使用范围", "对外可用"],
    ]) {
      expect(screen.getByRole("combobox", { name: label })).toHaveTextContent(
        value,
      );
    }
    await chooseSelectOption("关联产品", "通用资料");
    await user.click(screen.getByRole("button", { name: "保存资料" }));
    expect(knowledgeSave).toHaveBeenLastCalledWith(
      expect.objectContaining({
        productId: null,
        kind: "faq",
        status: "confirmed",
        visibility: "public",
      }),
    );
  });

  it("restores archived product labels and keeps the existing document kind disabled", () => {
    render(
      <KnowledgeForm
        detail={{ ...detail, document: { ...detail.document, productId: 41 } }}
        products={products}
        onSaved={vi.fn()}
        onCancel={vi.fn()}
      />,
    );
    expect(
      screen.getByRole("combobox", { name: "关联产品" }),
    ).toHaveTextContent("SKU-OLD · 历史产品（已归档）");
    expect(screen.getByRole("combobox", { name: "资料类型" })).toHaveAttribute(
      "disabled",
    );
    expect(
      screen.getByRole("combobox", { name: "资料类型" }),
    ).toHaveTextContent("文本条目");
    expect(
      screen.getByRole("combobox", { name: "确认状态" }),
    ).toHaveTextContent("已确认");
    expect(
      screen.getByRole("combobox", { name: "使用范围" }),
    ).toHaveTextContent("对外可用");
  });

  it("explicitly disables every dropdown during save and after a committed refresh failure", async () => {
    const user = userEvent.setup();
    let resolveSave!: () => void;
    knowledgeSave.mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          resolveSave = resolve;
        }),
    );
    render(
      <KnowledgeForm
        products={products}
        onSaved={vi.fn().mockRejectedValue(new Error("刷新失败"))}
        onCancel={vi.fn()}
      />,
    );
    await fillKnowledge(user);
    await user.click(screen.getByRole("button", { name: "保存资料" }));
    for (const trigger of screen.getAllByRole("combobox"))
      expect(trigger).toHaveAttribute("disabled");
    await user.click(screen.getByRole("combobox", { name: "关联产品" }));
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    await act(async () => resolveSave());
    expect(await screen.findByRole("alert")).toHaveTextContent("数据已保存");
    for (const trigger of screen.getAllByRole("combobox"))
      expect(trigger).toHaveAttribute("disabled");
    expect(knowledgeSave).toHaveBeenCalledOnce();
  });

  it("clears the confirmed preview when changing document kind", async () => {
    const user = userEvent.setup();
    previewImport.mockResolvedValue({
      token: "preview-kind",
      fileName: "manual.txt",
      format: "txt",
      pages: [{ page: 1, text: "旧文件内容" }],
      digest: "digest",
      expiresAt: soon,
    });
    knowledgeSave.mockResolvedValue();
    render(
      <KnowledgeForm
        products={[]}
        onSaved={vi.fn().mockResolvedValue(undefined)}
        onCancel={vi.fn()}
      />,
    );
    await chooseSelectOption("资料类型", "文件导入");
    const file = new File(["old"], "manual.txt", { type: "text/plain" });
    Object.defineProperty(file, "arrayBuffer", {
      value: async () => new ArrayBuffer(3),
    });
    await user.upload(screen.getByLabelText("选择文件 *"), file);
    expect(await screen.findByText("旧文件内容")).toBeInTheDocument();
    await user.click(
      screen.getByRole("checkbox", {
        name: "我已核对提取内容，确认将其保存到本地资料库",
      }),
    );
    await chooseSelectOption("资料类型", "FAQ（问答）");
    expect(screen.queryByText("旧文件内容")).not.toBeInTheDocument();
    await chooseSelectOption("资料类型", "文件导入");
    expect(
      screen.queryByRole("checkbox", {
        name: "我已核对提取内容，确认将其保存到本地资料库",
      }),
    ).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "保存资料" }));
    expect(knowledgeSave).not.toHaveBeenCalled();
    expect(screen.getByLabelText("选择文件 *")).toHaveAttribute(
      "aria-invalid",
      "true",
    );
    await chooseSelectOption("资料类型", "FAQ（问答）");
    await user.type(screen.getByLabelText("问题与回答 *"), "新问答内容");
    await user.click(screen.getByRole("button", { name: "保存资料" }));
    expect(knowledgeSave).toHaveBeenCalledWith(
      expect.objectContaining({
        kind: "faq",
        previewToken: null,
        text: "新问答内容",
      }),
    );
  });

  it("ignores late extraction after switching away and back to file import", async () => {
    const user = userEvent.setup();
    let resolvePreview!: (
      preview: Awaited<ReturnType<typeof previewKnowledgeImport>>,
    ) => void;
    previewImport.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolvePreview = resolve;
        }),
    );
    render(
      <KnowledgeForm products={[]} onSaved={vi.fn()} onCancel={vi.fn()} />,
    );
    await chooseSelectOption("资料类型", "文件导入");
    const file = new File(["old"], "late.txt", { type: "text/plain" });
    Object.defineProperty(file, "arrayBuffer", {
      value: async () => new ArrayBuffer(3),
    });
    await user.upload(screen.getByLabelText("选择文件 *"), file);
    await waitFor(() => expect(previewImport).toHaveBeenCalledOnce());
    await chooseSelectOption("资料类型", "文本条目");
    await chooseSelectOption("资料类型", "文件导入");
    await act(async () =>
      resolvePreview({
        token: "stale",
        fileName: "late.txt",
        format: "txt",
        pages: [{ page: 1, text: "迟到内容" }],
        digest: "old",
        expiresAt: soon,
      }),
    );
    expect(screen.queryByText("迟到内容")).not.toBeInTheDocument();
    expect(screen.getByLabelText("资料标题 *")).toHaveValue("");
    expect(screen.getByRole("button", { name: "保存资料" })).toBeEnabled();
  });

  it("ignores a late extraction preview after the user selects another file", async () => {
    const user = userEvent.setup();
    let resolveOld!: (
      preview: Awaited<ReturnType<typeof previewKnowledgeImport>>,
    ) => void;
    previewImport
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            resolveOld = resolve;
          }),
      )
      .mockResolvedValueOnce({
        token: "new-token",
        fileName: "new.txt",
        format: "txt",
        pages: [{ page: 1, text: "新资料" }],
        digest: "new",
        expiresAt: soon,
      });
    render(
      <KnowledgeForm products={[]} onSaved={vi.fn()} onCancel={vi.fn()} />,
    );
    await chooseSelectOption("资料类型", "文件导入");
    const oldFile = new File(["old"], "old.txt", { type: "text/plain" });
    const newFile = new File(["new"], "new.txt", { type: "text/plain" });
    for (const file of [oldFile, newFile])
      Object.defineProperty(file, "arrayBuffer", {
        value: async () => new ArrayBuffer(3),
      });
    await user.upload(screen.getByLabelText("选择文件 *"), oldFile);
    expect(screen.getByRole("button", { name: "取消" })).toBeEnabled();
    await user.upload(screen.getByLabelText("选择文件 *"), newFile);
    expect(await screen.findByText("新资料")).toBeInTheDocument();
    await act(async () => {
      resolveOld({
        token: "old-token",
        fileName: "old.txt",
        format: "txt",
        pages: [{ page: 1, text: "旧资料" }],
        digest: "old",
        expiresAt: soon,
      });
    });
    expect(screen.queryByText("旧资料")).not.toBeInTheDocument();
    expect(screen.getByLabelText("资料标题 *")).toHaveValue("new.txt");
  });

  it("requires extraction preview confirmation before saving a file", async () => {
    const user = userEvent.setup();
    previewImport.mockResolvedValue({
      token: "preview-1",
      fileName: "manual.md",
      format: "md",
      pages: [{ page: 1, text: "容量 250 ml" }],
      digest: "hash",
      expiresAt: soon,
    });
    knowledgeSave.mockResolvedValue();
    render(
      <KnowledgeForm
        products={[]}
        onSaved={vi.fn().mockResolvedValue(undefined)}
        onCancel={vi.fn()}
      />,
    );
    await chooseSelectOption("资料类型", "文件导入");
    const file = new File(["容量 250 ml"], "manual.md", {
      type: "text/markdown",
    });
    Object.defineProperty(file, "arrayBuffer", {
      value: async () => new TextEncoder().encode("容量 250 ml").buffer,
    });
    await user.upload(screen.getByLabelText("选择文件 *"), file);
    expect(await screen.findByText("容量 250 ml")).toBeInTheDocument();
    expect(knowledgeSave).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "保存资料" }));
    expect(knowledgeSave).not.toHaveBeenCalled();
    expect(screen.getByLabelText("选择文件 *")).toHaveAttribute(
      "aria-invalid",
      "true",
    );
    await user.click(
      screen.getByRole("checkbox", {
        name: "我已核对提取内容，确认将其保存到本地资料库",
      }),
    );
    await user.click(screen.getByRole("button", { name: "保存资料" }));
    expect(knowledgeSave).toHaveBeenCalledWith(
      expect.objectContaining({
        title: "manual.md",
        source: "manual.md",
        previewToken: "preview-1",
        text: "",
        status: "draft",
        visibility: "internal",
      }),
    );
  });

  it("preserves manual edits when expected-version checking fails", async () => {
    const user = userEvent.setup();
    knowledgeSave.mockRejectedValue(new Error("资料版本冲突，请重新读取"));
    render(
      <KnowledgeForm
        detail={detail}
        products={[]}
        onSaved={vi.fn()}
        onCancel={vi.fn()}
      />,
    );
    const text = screen.getByLabelText("资料正文 *");
    await user.type(text, " 避免沸水。");
    await user.click(screen.getByRole("button", { name: "保存新版本" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("资料版本冲突");
    expect(text).toHaveValue("请用温水清洁。 避免沸水。");
    expect(knowledgeSave).toHaveBeenCalledWith(
      expect.objectContaining({
        id: 4,
        expectedVersion: 2,
        conflictNote: "旧手册水温不同",
      }),
    );
    expect(screen.getByRole("button", { name: "保存新版本" })).toBeEnabled();
  });

  it("reports duplicate-file extraction without replacing existing content", async () => {
    const user = userEvent.setup();
    previewImport.mockRejectedValue(new Error("相同文件已在资料库中"));
    const fileDetail: KnowledgeDetail = {
      ...detail,
      document: {
        ...detail.document,
        kind: "file",
        format: "pdf",
        fileName: "existing.pdf",
      },
    };
    render(
      <KnowledgeForm
        detail={fileDetail}
        products={[]}
        onSaved={vi.fn()}
        onCancel={vi.fn()}
      />,
    );
    const file = new File(["duplicate"], "manual.pdf", {
      type: "application/pdf",
    });
    Object.defineProperty(file, "arrayBuffer", {
      value: async () => new ArrayBuffer(9),
    });
    await user.upload(screen.getByLabelText("替换文件（可选）"), file);
    expect(await screen.findByRole("alert")).toHaveTextContent("相同文件");
    expect(screen.getByText(/保留现有文件：existing.pdf/)).toBeInTheDocument();
    expect(screen.getByLabelText("资料标题 *")).toHaveValue("保养指南");
    expect(knowledgeSave).not.toHaveBeenCalled();
  });
});

it("preserves a shared product lead-time range and meaning while editing from the knowledge catalog", async () => {
  const user = userEvent.setup();
  const product: ProductRecord = {
    id: 42,
    sku: "MAIN-SKU",
    name: "Shared",
    unit: "pcs",
    parameters: [],
    moq: "10.5",
    leadTimeDays: 14,
    leadTimeMaxDays: 21,
    leadTimeNote: "收到订金后",
    archived: false,
    createdAt: "",
    updatedAt: "",
  };
  productSave.mockResolvedValue(undefined);
  render(
    <ProductForm
      product={product}
      onSaved={vi.fn().mockResolvedValue(undefined)}
      onCancel={vi.fn()}
    />,
  );
  expect(screen.getByLabelText("最长交期（天）")).toHaveValue("21");
  await user.click(screen.getByRole("button", { name: "保存产品" }));
  await waitFor(() =>
    expect(productSave).toHaveBeenCalledWith(
      expect.objectContaining({
        id: 42,
        leadTimeDays: 14,
        leadTimeMaxDays: 21,
        leadTimeNote: "收到订金后",
      }),
    ),
  );
});

describe("knowledge import preview lifecycle", () => {
  const products: ProductRecord[] = [
    {
      id: 17,
      sku: "SKU-A",
      name: "测试产品",
      unit: "件",
      parameters: [],
      moq: null,
      leadTimeDays: null,
      leadTimeNote: "",
      archived: false,
      createdAt: "2026-10-01",
      updatedAt: "2026-10-02",
    },
  ];
  function syntheticFile(name: string) {
    const file = new File([name], name, { type: "text/plain" });
    Object.defineProperty(file, "arrayBuffer", {
      value: async () => new TextEncoder().encode(name).buffer,
    });
    return file;
  }

  function previewFor(name: string, token: string, expiresAt = soon) {
    return {
      token,
      fileName: name,
      format: "txt" as const,
      pages: [{ page: 1, text: `内容 ${name}` }],
      digest: token,
      expiresAt,
    };
  }

  const confirmBox = () =>
    screen.getByRole("checkbox", {
      name: "我已核对提取内容，确认将其保存到本地资料库",
    });

  it("releases each abandoned preview so the 11th import still saves", async () => {
    const user = userEvent.setup();
    for (let index = 1; index <= 11; index += 1) {
      const name = `synthetic-${index}.txt`;
      previewImport.mockResolvedValueOnce(previewFor(name, `token-${index}`));
      const onCancel = vi.fn();
      const { unmount } = render(
        <KnowledgeForm products={[]} onSaved={vi.fn()} onCancel={onCancel} />,
      );
      await chooseSelectOption("资料类型", "文件导入");
      await user.upload(
        screen.getByLabelText("选择文件 *"),
        syntheticFile(name),
      );
      expect(await screen.findByText(`内容 ${name}`)).toBeInTheDocument();
      await user.click(screen.getByRole("button", { name: "取消" }));
      expect(onCancel).toHaveBeenCalledOnce();
      // The workspace closes the form on cancel.
      unmount();
      expect(releasePreview).toHaveBeenLastCalledWith(`token-${index}`);
    }
    expect(releasePreview).toHaveBeenCalledTimes(11);

    previewImport.mockResolvedValueOnce(previewFor("final.txt", "token-final"));
    knowledgeSave.mockResolvedValue();
    render(
      <KnowledgeForm
        products={[]}
        onSaved={vi.fn().mockResolvedValue(undefined)}
        onCancel={vi.fn()}
      />,
    );
    await chooseSelectOption("资料类型", "文件导入");
    await user.upload(
      screen.getByLabelText("选择文件 *"),
      syntheticFile("final.txt"),
    );
    await user.click(await screen.findByRole("checkbox", { name: /我已核对/ }));
    await user.click(screen.getByRole("button", { name: "保存资料" }));
    expect(knowledgeSave).toHaveBeenCalledWith(
      expect.objectContaining({ previewToken: "token-final" }),
    );
    cleanup();
    // A saved preview was consumed by the backend and is not released again.
    expect(releasePreview).not.toHaveBeenCalledWith("token-final");
  }, 60_000);

  it("releases previews replaced by another file, a kind switch or a late response", async () => {
    const user = userEvent.setup();
    let resolveLate!: (preview: ReturnType<typeof previewFor>) => void;
    previewImport
      .mockResolvedValueOnce(previewFor("a.txt", "token-a"))
      .mockResolvedValueOnce(previewFor("b.txt", "token-b"))
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            resolveLate = resolve;
          }),
      );
    render(
      <KnowledgeForm products={[]} onSaved={vi.fn()} onCancel={vi.fn()} />,
    );
    await chooseSelectOption("资料类型", "文件导入");
    await user.upload(
      screen.getByLabelText("选择文件 *"),
      syntheticFile("a.txt"),
    );
    expect(await screen.findByText("内容 a.txt")).toBeInTheDocument();
    await user.upload(
      screen.getByLabelText("选择文件 *"),
      syntheticFile("b.txt"),
    );
    expect(await screen.findByText("内容 b.txt")).toBeInTheDocument();
    expect(releasePreview).toHaveBeenCalledWith("token-a");
    await chooseSelectOption("资料类型", "文本条目");
    expect(releasePreview).toHaveBeenCalledWith("token-b");
    await chooseSelectOption("资料类型", "文件导入");
    await user.upload(
      screen.getByLabelText("选择文件 *"),
      syntheticFile("c.txt"),
    );
    await waitFor(() => expect(previewImport).toHaveBeenCalledTimes(3));
    await chooseSelectOption("资料类型", "FAQ（问答）");
    await act(async () => resolveLate(previewFor("c.txt", "token-late")));
    expect(screen.queryByText("内容 c.txt")).not.toBeInTheDocument();
    expect(releasePreview).toHaveBeenCalledWith("token-late");
  });

  it("retries the same file after a failed extraction and keeps metadata", async () => {
    const user = userEvent.setup();
    previewImport
      .mockRejectedValueOnce(new Error("PDF 解析超时"))
      .mockResolvedValueOnce(previewFor("retry.txt", "token-retry"));
    knowledgeSave.mockResolvedValue();
    render(
      <KnowledgeForm
        products={products}
        onSaved={vi.fn().mockResolvedValue(undefined)}
        onCancel={vi.fn()}
      />,
    );
    await chooseSelectOption("资料类型", "文件导入");
    await user.type(screen.getByLabelText("资料标题 *"), "合成手册");
    await user.type(screen.getByLabelText("资料来源 *"), "合成来源 v1");
    await chooseSelectOption("关联产品", "SKU-A · 测试产品");
    const file = syntheticFile("retry.txt");
    await user.upload(screen.getByLabelText("选择文件 *"), file);
    expect(await screen.findByRole("alert")).toHaveTextContent("PDF 解析超时");
    await user.click(screen.getByRole("button", { name: "重新提取" }));
    expect(await screen.findByText("内容 retry.txt")).toBeInTheDocument();
    expect(previewImport).toHaveBeenLastCalledWith(
      "retry.txt",
      expect.any(Array),
    );
    expect(screen.getByLabelText("资料标题 *")).toHaveValue("合成手册");
    expect(screen.getByLabelText("资料来源 *")).toHaveValue("合成来源 v1");
    expect(confirmBox()).not.toBeChecked();
    await user.click(confirmBox());
    await user.click(screen.getByRole("button", { name: "保存资料" }));
    expect(knowledgeSave).toHaveBeenCalledWith(
      expect.objectContaining({
        title: "合成手册",
        source: "合成来源 v1",
        productId: products[0].id,
        previewToken: "token-retry",
      }),
    );
  });

  it("drops an expired preview, blocks saving it and re-extracts the same file", async () => {
    // Use synchronous events because the async user-event wrapper waits on timers.
    vi.useFakeTimers();
    previewImport
      .mockResolvedValueOnce(
        previewFor(
          "expire.txt",
          "token-expired",
          new Date(Date.now() + 60_000).toISOString(),
        ),
      )
      .mockRejectedValueOnce(new Error("临时读取失败"))
      .mockResolvedValueOnce(previewFor("expire.txt", "token-fresh"));
    knowledgeSave.mockResolvedValue();
    render(
      <KnowledgeForm
        detail={{
          ...detail,
          document: { ...detail.document, kind: "file", fileName: "old.txt" },
        }}
        products={[]}
        onSaved={vi.fn().mockResolvedValue(undefined)}
        onCancel={vi.fn()}
      />,
    );
    await act(async () => {
      fireEvent.change(screen.getByLabelText("替换文件（可选）"), {
        target: { files: [syntheticFile("expire.txt")] },
      });
    });
    await act(async () =>
      fireEvent.click(screen.getByRole("checkbox", { name: /我已核对/ })),
    );
    await act(() => vi.advanceTimersByTimeAsync(60_001));
    expect(screen.getByText(/提取预览已过期/)).toBeInTheDocument();
    expect(screen.queryByText("内容 expire.txt")).not.toBeInTheDocument();
    // An expired replacement must not silently fall back to a metadata-only save.
    await act(async () =>
      fireEvent.click(screen.getByRole("button", { name: "保存新版本" })),
    );
    expect(knowledgeSave).not.toHaveBeenCalled();
    await act(async () =>
      fireEvent.click(screen.getByRole("button", { name: "重新提取" })),
    );
    expect(screen.getByRole("alert")).toHaveTextContent("临时读取失败");
    await act(async () =>
      fireEvent.click(screen.getByRole("button", { name: "保存新版本" })),
    );
    expect(knowledgeSave).not.toHaveBeenCalled();
    await act(async () =>
      fireEvent.click(screen.getByRole("button", { name: "重新提取" })),
    );
    expect(screen.getByText("内容 expire.txt")).toBeInTheDocument();
    expect(confirmBox()).not.toBeChecked();
    expect(screen.getByLabelText("资料标题 *")).toHaveValue("保养指南");
    expect(screen.getByLabelText("资料来源 *")).toHaveValue("手册 v2");
    await act(async () => fireEvent.click(confirmBox()));
    await act(async () =>
      fireEvent.click(screen.getByRole("button", { name: "保存新版本" })),
    );
    expect(knowledgeSave).toHaveBeenCalledWith(
      expect.objectContaining({ id: 4, previewToken: "token-fresh" }),
    );
  });

  it("keeps a replacement retryable after release and save failures", async () => {
    const user = userEvent.setup();
    releasePreview.mockRejectedValueOnce(new Error("临时释放失败"));
    previewImport
      .mockResolvedValueOnce(previewFor("a.txt", "token-a"))
      .mockResolvedValueOnce(previewFor("b.txt", "token-b"));
    knowledgeSave
      .mockRejectedValueOnce(new Error("临时保存失败"))
      .mockResolvedValueOnce();
    render(
      <KnowledgeForm
        detail={{ ...detail, document: { ...detail.document, kind: "file" } }}
        products={[]}
        onSaved={vi.fn().mockResolvedValue(undefined)}
        onCancel={vi.fn()}
      />,
    );
    await user.upload(
      screen.getByLabelText("替换文件（可选）"),
      syntheticFile("a.txt"),
    );
    expect(await screen.findByText("内容 a.txt")).toBeInTheDocument();
    await user.upload(
      screen.getByLabelText("替换文件（可选）"),
      syntheticFile("b.txt"),
    );
    expect(await screen.findByText("内容 b.txt")).toBeInTheDocument();
    expect(releasePreview).toHaveBeenCalledWith("token-a");
    await user.click(confirmBox());
    await user.click(screen.getByRole("button", { name: "保存新版本" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("临时保存失败");
    expect(screen.getByLabelText("资料标题 *")).toHaveValue("保养指南");
    expect(confirmBox()).toBeChecked();
    expect(releasePreview).not.toHaveBeenCalledWith("token-b");
    await user.click(screen.getByRole("button", { name: "保存新版本" }));
    expect(knowledgeSave).toHaveBeenCalledTimes(2);
    expect(knowledgeSave).toHaveBeenLastCalledWith(
      expect.objectContaining({
        id: 4,
        expectedVersion: 2,
        previewToken: "token-b",
      }),
    );
  });

  it("releases a preview that arrives after the form was closed", async () => {
    const user = userEvent.setup();
    let resolveLate!: (preview: ReturnType<typeof previewFor>) => void;
    previewImport.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveLate = resolve;
        }),
    );
    const { unmount } = render(
      <KnowledgeForm products={[]} onSaved={vi.fn()} onCancel={vi.fn()} />,
    );
    await chooseSelectOption("资料类型", "文件导入");
    await user.upload(
      screen.getByLabelText("选择文件 *"),
      syntheticFile("closed.txt"),
    );
    await waitFor(() => expect(previewImport).toHaveBeenCalledOnce());
    unmount();
    await act(async () =>
      resolveLate(previewFor("closed.txt", "token-closed")),
    );
    expect(releasePreview).toHaveBeenCalledWith("token-closed");
  });
});
