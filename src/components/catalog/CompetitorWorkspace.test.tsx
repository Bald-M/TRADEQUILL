// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import * as api from "@/lib/competitors";
import { cancelAiTest, getAiStatus, type AiStatus } from "@/lib/ai";
import { cancelSearchTest, getSearchStatus } from "@/lib/search";
import type { ProductRecord } from "@/lib/catalog";
import { chooseSelectOption } from "@/test/select";
import { CompetitorWorkspace } from "./CompetitorWorkspace";

vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({ writeText: vi.fn() }));
vi.mock("@/lib/competitors", async (original) => ({
  ...(await original<typeof import("@/lib/competitors")>()),
  listCompetitorReports: vi.fn(),
  saveCompetitorReport: vi.fn(),
  deleteCompetitorReport: vi.fn(),
  getCompetitorProductFacts: vi.fn(),
  generateCompetitorSummary: vi.fn(),
  previewCompetitorQuery: vi.fn(),
  searchCompetitor: vi.fn(),
  listCompetitorSearches: vi.fn(),
  listCompetitorPages: vi.fn(),
  readCompetitorPage: vi.fn(),
  cancelPageRead: vi.fn(),
}));
vi.mock("@/lib/search", async (original) => ({
  ...(await original<typeof import("@/lib/search")>()),
  cancelSearchTest: vi.fn(),
  getSearchStatus: vi.fn(),
}));
vi.mock("@/lib/ai", async (original) => ({
  ...(await original<typeof import("@/lib/ai")>()),
  getAiStatus: vi.fn(),
  cancelAiTest: vi.fn(),
}));

const searchReady = {
  settings: { enabled: true },
  settingsError: null,
  credentialStored: true,
  credentialError: null,
  testRunning: false,
  endpoint: "https://api.search.brave.com/res/v1/web/search",
  testQuery: "Brave Search API documentation",
};
const modelStatus: AiStatus = {
  settings: { enabled: true, provider: "deepseek", model: "synthetic-model" },
  credentials: [
    { provider: "deepseek", stored: true, error: null },
    { provider: "openai", stored: false, error: null },
    { provider: "anthropic", stored: false, error: null },
  ],
  settingsError: null,
  testRunning: false,
};
const summaryPreview = {
  body: "模型辅助差异总结（待人工核对，不构成商业结论或价格排名）\n\n相同点：\n- 都是 500 mL。 [依据：竞品 A A-500 · 容量（营销自述）]",
  generation: {
    provider: "deepseek" as const,
    model: "synthetic-model",
    reportedModel: null,
    endpoint: "https://api.deepseek.com",
    generatedAt: "2026-12-01T00:00:00Z",
    inputTokens: 100,
    outputTokens: 40,
  },
  basis: "a".repeat(64),
  bodyDigest: "b".repeat(64),
};

const products: ProductRecord[] = [
  {
    id: 1,
    sku: "TQ-500",
    name: "合成保温杯",
    unit: "件",
    parameters: [{ name: "容量", value: "500 mL" }],
    moq: "100",
    leadTimeDays: 7,
    leadTimeNote: "",
    archived: false,
    createdAt: "2026-11-01",
    updatedAt: "2026-11-01",
  },
];

const report: api.Report = {
  title: "保温杯对比",
  subjects: [
    { ...api.emptySubject("own"), name: "本方 | 杯", model: "TQ-500" },
    { ...api.emptySubject("direct"), name: "竞品 A", model: "A-500" },
  ],
  dimensions: [
    { label: "容量", kind: "text" },
    { label: "FOB 单价", kind: "price" },
  ],
  cells: [
    {
      subject: 1,
      dimension: 0,
      status: "known",
      value: "500 mL",
      price: null,
      evidence: {
        kind: "marketing",
        source: "竞品官网",
        excerpt: "容量 500 mL",
        observedOn: "2020-01-01",
      },
    },
  ],
  summary: "人工摘要",
  openQuestions: "",
};

const saved: api.ReportView = {
  id: 7,
  revision: 1,
  report,
  cellFlags: ["stale"],
  priceChecks: [
    {
      dimension: 1,
      comparable: false,
      reasons: ["币种不同，平台不做汇率换算。"],
    },
  ],
  summaryState: null,
  createdAt: "2026-11-30T01:00:00Z",
  updatedAt: "2026-11-30T01:00:00Z",
};

beforeEach(() => {
  vi.mocked(api.listCompetitorReports).mockResolvedValue([]);
  vi.mocked(api.saveCompetitorReport).mockResolvedValue(saved);
  vi.mocked(api.deleteCompetitorReport).mockResolvedValue();
  vi.mocked(api.getCompetitorProductFacts).mockResolvedValue([
    { label: "容量", value: "500 mL" },
  ]);
  vi.mocked(writeText).mockResolvedValue(undefined);
  vi.mocked(getAiStatus).mockResolvedValue(modelStatus);
  vi.mocked(cancelAiTest).mockResolvedValue(true);
  vi.mocked(api.generateCompetitorSummary).mockReset();
  vi.mocked(api.previewCompetitorQuery).mockResolvedValue('"竞品 A" "A-500"');
  vi.mocked(api.listCompetitorSearches).mockResolvedValue([]);
  vi.mocked(api.searchCompetitor).mockReset();
  vi.mocked(api.listCompetitorPages).mockResolvedValue([]);
  vi.mocked(api.readCompetitorPage).mockReset();
  vi.mocked(api.cancelPageRead).mockResolvedValue(true);
  vi.mocked(cancelSearchTest).mockResolvedValue(true);
  vi.mocked(getSearchStatus).mockResolvedValue(searchReady);
});
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

// These drive several Radix selects; allow for slow runs when the whole suite shares the CPU.
describe("CompetitorWorkspace", { timeout: 15_000 }, () => {
  it("creates a report with an unknown cell and blocks navigation while editing", async () => {
    const onEditing = vi.fn();
    render(<CompetitorWorkspace products={products} onEditing={onEditing} />);
    expect(await screen.findByText(/还没有竞品报告/)).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "新建竞品报告" }));
    expect(onEditing).toHaveBeenLastCalledWith(true);

    await userEvent.type(screen.getByLabelText("报告标题"), "保温杯对比");
    const names = screen.getAllByLabelText("名称");
    await userEvent.type(names[0], "本方杯");
    await userEvent.type(names[1], "竞品 A");
    // Default dimensions include one price item.
    expect(screen.getByText("价格项")).toBeVisible();

    const cells = screen.getAllByRole("button", { name: /^未填写$/ });
    await userEvent.click(cells[1]);
    await chooseSelectOption("状态", "未知");
    expect(screen.getAllByRole("button", { name: "未知" })).toHaveLength(1);

    await userEvent.click(screen.getByRole("button", { name: "保存报告" }));
    const input = vi.mocked(api.saveCompetitorReport).mock.calls[0][0];
    expect(input.id).toBeNull();
    expect(input.requestKey.length).toBeGreaterThanOrEqual(16);
    expect(input.report.title).toBe("保温杯对比");
    expect(input.report.cells).toEqual([
      expect.objectContaining({
        subject: 1,
        dimension: 0,
        status: "unknown",
        value: "",
        evidence: null,
      }),
    ]);
    expect(await screen.findByText("竞品报告已保存到本机。")).toBeVisible();
    expect(onEditing).toHaveBeenLastCalledWith(false);
  });

  it("records quantity tiers of a price and shows them in the table", async () => {
    render(<CompetitorWorkspace products={products} onEditing={vi.fn()} />);
    await userEvent.click(
      await screen.findByRole("button", { name: "新建竞品报告" }),
    );
    // Two subjects per row; the sixth default dimension is the price.
    await userEvent.click(
      screen.getAllByRole("button", { name: /^未填写$/ })[10],
    );
    await chooseSelectOption("状态", "已知");
    fireEvent.change(screen.getByLabelText("金额"), { target: { value: "3" } });
    fireEvent.change(screen.getByLabelText("计价单位"), {
      target: { value: "pcs" },
    });
    fireEvent.change(screen.getByLabelText("起订数量（留空表示未知）"), {
      target: { value: "500" },
    });
    for (const [tier, quantity, amount] of [
      [2, "1000", "2.8"],
      [3, "5000", "2.5"],
    ]) {
      await userEvent.click(screen.getByRole("button", { name: "添加一档" }));
      fireEvent.change(screen.getByLabelText(`第 ${tier} 档起订数量`), {
        target: { value: quantity },
      });
      fireEvent.change(screen.getByLabelText(`第 ${tier} 档金额`), {
        target: { value: amount },
      });
    }
    expect(
      screen.getByRole("button", {
        name: /≥ 1000：USD 2\.8；≥ 5000：USD 2\.5/,
      }),
    ).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "删除第 2 档" }));
    expect(screen.getByRole("button", { name: "添加一档" })).toHaveFocus();
    // A tier without numbers is not shown as zero, and removing it leaves no trace.
    await userEvent.click(screen.getByRole("button", { name: "添加一档" }));
    expect(screen.queryByRole("button", { name: /≥ 0/ })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "删除第 3 档" }));
    await userEvent.click(screen.getByRole("button", { name: "保存报告" }));
    const input = vi.mocked(api.saveCompetitorReport).mock.calls[0][0];
    expect(input.report.cells[0].price).toMatchObject({
      minQuantity: 500,
      tiers: [{ minQuantity: 5000, amount: "2.5" }],
    });
  });

  it("keeps the draft and its request key when saving fails", async () => {
    vi.mocked(api.saveCompetitorReport)
      .mockRejectedValueOnce(
        "「竞品 A · 容量」已知内容必须填写来源、摘录和日期。",
      )
      .mockResolvedValueOnce(saved);
    render(<CompetitorWorkspace products={products} onEditing={vi.fn()} />);
    await userEvent.click(
      await screen.findByRole("button", { name: "新建竞品报告" }),
    );
    await userEvent.type(screen.getByLabelText("报告标题"), "草稿");
    await userEvent.click(screen.getByRole("button", { name: "保存报告" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "保存失败，报告内容已保留",
    );
    expect(screen.getByLabelText("报告标题")).toHaveValue("草稿");
    await userEvent.click(screen.getByRole("button", { name: "保存报告" }));
    const [first, second] = vi
      .mocked(api.saveCompetitorReport)
      .mock.calls.map(([input]) => input.requestKey);
    expect(second).toBe(first);
  });

  it("locks the editor while a save is in flight", async () => {
    let finish: (view: api.ReportView) => void = () => undefined;
    vi.mocked(api.saveCompetitorReport).mockReturnValueOnce(
      new Promise((resolve) => {
        finish = resolve;
      }),
    );
    render(<CompetitorWorkspace products={products} onEditing={vi.fn()} />);
    await userEvent.click(
      await screen.findByRole("button", { name: "新建竞品报告" }),
    );
    await userEvent.click(screen.getByRole("button", { name: "保存报告" }));
    expect(screen.getByLabelText("报告标题")).toBeDisabled();
    expect(screen.getByRole("button", { name: "正在保存…" })).toBeDisabled();
    finish(saved);
    expect(await screen.findByText("竞品报告已保存到本机。")).toBeVisible();
  });

  it("fills our cell from the product archive with archive evidence", async () => {
    render(<CompetitorWorkspace products={products} onEditing={vi.fn()} />);
    await userEvent.click(
      await screen.findByRole("button", { name: "新建竞品报告" }),
    );
    await chooseSelectOption("产品档案（可选）", "TQ-500 · 合成保温杯");
    expect(api.getCompetitorProductFacts).toHaveBeenCalledWith(1);
    expect(screen.getAllByLabelText("名称")[0]).toHaveValue("合成保温杯");

    await userEvent.click(
      screen.getAllByRole("button", { name: /^未填写$/ })[0],
    );
    await chooseSelectOption("状态", "已知");
    await userEvent.click(
      await screen.findByRole("button", { name: "容量：500 mL" }),
    );
    expect(screen.getByLabelText("内容")).toHaveValue("500 mL");
    expect(screen.getByLabelText("来源摘录")).toHaveValue("500 mL");
    expect(
      screen.getByRole("combobox", { name: "证据类型" }),
    ).toHaveTextContent("本方产品档案");
    // Typing over an archive fact turns it into the user's own material.
    await userEvent.type(screen.getByLabelText("内容"), " 加厚");
    expect(
      screen.getByRole("combobox", { name: "证据类型" }),
    ).toHaveTextContent("用户材料");
  });

  it("shows platform checks, copies sourced Markdown and confirms deletion", async () => {
    vi.mocked(api.listCompetitorReports).mockResolvedValue([saved]);
    render(<CompetitorWorkspace products={products} onEditing={vi.fn()} />);
    expect(await screen.findByText("保温杯对比")).toBeVisible();
    expect(screen.getByText(/不可直接比较。币种不同/)).toBeVisible();
    expect(screen.getByText(/需复核：竞品 A A-500/)).toHaveTextContent(
      "可能过期",
    );

    await userEvent.click(
      screen.getByRole("button", { name: "复制 Markdown" }),
    );
    const markdown = vi.mocked(writeText).mock.calls[0][0];
    expect(markdown).toContain("本方 \\| 杯");
    expect(markdown).toContain("500 mL [1]");
    expect(markdown).toContain("- [1] 营销自述｜竞品官网｜2020-01-01");
    expect(markdown).toContain("## 对象");
    expect(markdown).toContain("未经 AI 生成");
    expect(markdown).not.toMatch(/最便宜|更低|排名第/);

    await userEvent.click(screen.getByRole("button", { name: "删除" }));
    const dialog = screen.getByRole("alertdialog", {
      name: "确认删除竞品报告",
    });
    await userEvent.click(
      within(dialog).getByRole("button", { name: "确认删除报告" }),
    );
    expect(api.deleteCompetitorReport).toHaveBeenCalledWith(7);
    expect(await screen.findByText(/还没有竞品报告/)).toBeVisible();
  });

  it("summarises the saved revision only after review, and adopting records the model", async () => {
    vi.mocked(api.listCompetitorReports).mockResolvedValue([saved]);
    vi.mocked(api.generateCompetitorSummary).mockResolvedValue(summaryPreview);
    render(<CompetitorWorkspace products={products} onEditing={vi.fn()} />);
    await userEvent.click(
      await screen.findByRole("button", { name: "打开编辑" }),
    );

    // Unsaved edits block generation: the model only sees the saved report.
    const title = screen.getByLabelText("报告标题");
    await userEvent.type(title, "（改）");
    expect(screen.getByText(/有未保存的修改/)).toBeVisible();
    expect(
      screen.getByRole("button", { name: "查看模型与发送范围" }),
    ).toBeDisabled();
    await userEvent.clear(title);
    await userEvent.type(title, "保温杯对比");

    expect(getAiStatus).not.toHaveBeenCalled();
    await userEvent.click(
      screen.getByRole("button", { name: "查看模型与发送范围" }),
    );
    expect(
      await screen.findByText(/第 1 版）中的 1 个已知单元格/),
    ).toBeVisible();
    expect(api.generateCompetitorSummary).not.toHaveBeenCalled();
    await userEvent.click(
      screen.getByRole("button", { name: "发送已保存报告并生成总结预览" }),
    );
    expect(api.generateCompetitorSummary).toHaveBeenCalledWith({
      id: 7,
      expectedRevision: 1,
      expectedSettings: modelStatus.settings,
    });
    expect(
      await screen.findByRole("heading", {
        name: "生成预览（尚未写入差异摘要）",
      }),
    ).toBeVisible();
    const summary = screen.getByLabelText("差异摘要（人工撰写）");
    expect(summary).toHaveValue("人工摘要");

    await userEvent.click(
      screen.getByRole("button", { name: "采用预览并替换当前差异摘要" }),
    );
    expect(
      screen.getByLabelText("差异摘要（模型辅助起草，需人工核对）"),
    ).toHaveValue(summaryPreview.body);
    await userEvent.click(screen.getByRole("button", { name: "保存报告" }));
    expect(api.saveCompetitorReport).toHaveBeenCalledWith(
      expect.objectContaining({
        report: expect.objectContaining({
          summary: summaryPreview.body,
          summaryGeneration: summaryPreview.generation,
          summaryBasis: summaryPreview.basis,
          summaryDigest: summaryPreview.bodyDigest,
        }),
      }),
    );
  });

  it("shows a saved model summary's state and lets the user clear the mark", async () => {
    const withModel: api.ReportView = {
      ...saved,
      report: {
        ...report,
        summary: summaryPreview.body,
        summaryGeneration: summaryPreview.generation,
        summaryBasis: summaryPreview.basis,
        summaryDigest: summaryPreview.bodyDigest,
      },
      summaryState: { edited: false, outdated: true },
    };
    vi.mocked(api.listCompetitorReports).mockResolvedValue([withModel]);
    render(<CompetitorWorkspace products={products} onEditing={vi.fn()} />);
    await userEvent.click(
      await screen.findByRole("button", { name: "打开编辑" }),
    );
    expect(screen.getByText(/采用后未经人工修改/)).toBeVisible();
    expect(screen.getByText(/生成总结后单元格已有改动/)).toBeVisible();
    // Editing only the summary does not block regenerating from the saved cells.
    await userEvent.type(
      screen.getByLabelText("差异摘要（模型辅助起草，需人工核对）"),
      "补充",
    );
    expect(
      screen.getByRole("button", { name: "查看模型与发送范围" }),
    ).toBeEnabled();
    await userEvent.click(screen.getByRole("button", { name: /清除模型标记/ }));
    expect(screen.getByLabelText("差异摘要（人工撰写）")).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "保存报告" }));
    expect(api.saveCompetitorReport).toHaveBeenCalledWith(
      expect.objectContaining({
        report: expect.objectContaining({
          summaryGeneration: null,
          summaryBasis: null,
          summaryDigest: null,
        }),
      }),
    );
  });

  it("marks model-assisted summaries in copied Markdown", () => {
    const withModel = {
      ...saved,
      report: { ...report, summaryGeneration: summaryPreview.generation },
    };
    const untouched = api.reportMarkdown({
      ...withModel,
      summaryState: { edited: false, outdated: false },
    });
    expect(untouched).toContain("差异摘要由模型辅助起草，采用后未经人工修改");
    const markdown = api.reportMarkdown({
      ...withModel,
      summaryState: { edited: true, outdated: true },
    });
    expect(markdown).toContain(
      "差异摘要由模型辅助起草，已经人工修改，生成后单元格已有改动，需重新核对",
    );
    expect(markdown).toContain(
      "## 差异摘要（模型辅助、人工核对：synthetic-model · 生成于 2026-12-01T00:00:00Z）",
    );
    expect(markdown).not.toContain("未经 AI 生成");
  });

  describe("page reading", () => {
    const page: api.CompetitorPage = {
      id: 8,
      name: "竞品 A",
      model: "A-500",
      company: "",
      url: "https://competitor-a.example/flask",
      title: "A flask",
      text: "A flask\nCapacity 500 mL\n<script>alert(1)</script>",
      truncated: false,
      directory: false,
      retrievedAt: "2026-11-30T04:00:00Z",
    };
    const open = async () => {
      vi.mocked(api.listCompetitorReports).mockResolvedValue([saved]);
      render(<CompetitorWorkspace products={products} onEditing={vi.fn()} />);
      await userEvent.click(
        await screen.findByRole("button", { name: "打开编辑" }),
      );
      await userEvent.click(screen.getByRole("button", { name: /500 mL/ }));
      await userEvent.click(screen.getByText("从网页正文引用"));
      return screen.findByLabelText("网页网址");
    };

    it("stays off until enabled in settings", async () => {
      const url = await open();
      expect(await screen.findByText(/网页读取未启用/)).toBeVisible();
      await userEvent.clear(url);
      await userEvent.type(url, page.url);
      expect(screen.getByRole("button", { name: "读取网页" })).toBeDisabled();
      expect(api.readCompetitorPage).not.toHaveBeenCalled();
    });

    it("reads one reviewed address and quotes the selected text", async () => {
      vi.mocked(getSearchStatus).mockResolvedValue({
        ...searchReady,
        settings: { enabled: false, readPages: true },
      });
      vi.mocked(api.readCompetitorPage).mockResolvedValue(page);
      const url = await open();
      await userEvent.clear(url);
      await userEvent.type(url, page.url);
      expect(api.readCompetitorPage).not.toHaveBeenCalled();
      const button = screen.getByRole("button", { name: "读取网页" });
      await userEvent.click(button);
      expect(api.readCompetitorPage).toHaveBeenCalledWith({
        requestId: expect.any(String),
        subject: { name: "竞品 A", model: "A-500", company: "" },
        url: page.url,
      });
      const text =
        await screen.findByLabelText<HTMLTextAreaElement>("网页正文");
      expect(text).toHaveValue(page.text);
      expect(document.querySelector("script")).toBeNull();
      const cite = screen.getByRole("button", { name: "替换现有来源并引用" });
      expect(cite).toBeDisabled();
      const from = page.text.indexOf("Capacity");
      text.focus();
      // Starting mid-word, the selection is widened to the whole word.
      text.setSelectionRange(from + 2, from + "Capacity 500 mL".length);
      fireEvent.select(text);
      // A number is not cut at its separator, and a bare caret selects nothing.
      expect(screen.getByText(/已选 15\/1000/)).toBeVisible();
      text.setSelectionRange(from + 3, from + 3);
      fireEvent.select(text);
      expect(screen.getByText("尚未选中文字。")).toBeVisible();
      expect(cite).toBeDisabled();
      text.setSelectionRange(from + 2, from + "Capacity 500 mL".length);
      fireEvent.select(text);
      await userEvent.click(cite);
      expect(screen.getByLabelText("来源摘录")).toHaveValue("Capacity 500 mL");
      await userEvent.click(screen.getByRole("button", { name: "保存报告" }));
      const input = vi.mocked(api.saveCompetitorReport).mock.calls[0][0];
      expect(
        input.report.cells.find((c) => c.evidence?.kind === "web-page")
          ?.evidence,
      ).toEqual({
        kind: "web-page",
        source: page.url,
        excerpt: "Capacity 500 mL",
        observedOn: api.searchDate(page.retrievedAt),
        pageId: 8,
      });
    });

    it("keeps the address on failure and cancels a running read", async () => {
      vi.mocked(getSearchStatus).mockResolvedValue({
        ...searchReady,
        settings: { enabled: false, readPages: true },
      });
      vi.mocked(api.readCompetitorPage).mockRejectedValueOnce(
        "该网站解析到本机、内网或保留地址，已拒绝访问。",
      );
      const url = await open();
      await userEvent.clear(url);
      await userEvent.type(url, "https://intranet.example/");
      await userEvent.click(screen.getByRole("button", { name: "读取网页" }));
      expect(await screen.findByText(/已拒绝访问/)).toBeVisible();
      expect(url).toHaveValue("https://intranet.example/");

      vi.mocked(api.readCompetitorPage).mockReturnValue(
        new Promise(() => undefined),
      );
      await userEvent.click(screen.getByRole("button", { name: "读取网页" }));
      const running = screen.getByRole("button", { name: "正在读取…" });
      expect(running).toHaveAttribute("aria-disabled", "true");
      await userEvent.click(screen.getByRole("button", { name: "取消读取" }));
      expect(api.cancelPageRead).toHaveBeenCalledTimes(1);
      // Closing the panel stops a read that is still running.
      await userEvent.click(screen.getByText("从网页正文引用"));
      await vi.waitFor(() =>
        expect(api.cancelPageRead).toHaveBeenCalledTimes(2),
      );
    });
  });

  it("searches with a reviewed query, confirms the website and quotes a snippet as evidence", async () => {
    const snapshot: api.CompetitorSearch = {
      id: 5,
      name: "竞品 A",
      model: "A-500",
      company: "",
      query: '"竞品 A" "A-500" flask',
      retrievedAt: "2026-11-30T04:00:00Z",
      results: [
        {
          title: "Competitor A flask",
          url: "https://competitor-a.example/flask",
          description: "Capacity 500 mL, MOQ 1,000 pcs.",
          directory: false,
        },
        {
          title: "A on Alibaba",
          url: "https://www.alibaba.com/a",
          description: "Listing",
          directory: true,
        },
      ],
      omittedResults: 1,
    };
    vi.mocked(api.listCompetitorReports).mockResolvedValue([saved]);
    vi.mocked(api.searchCompetitor).mockResolvedValue(snapshot);
    render(<CompetitorWorkspace products={products} onEditing={vi.fn()} />);
    await userEvent.click(
      await screen.findByRole("button", { name: "打开编辑" }),
    );
    await userEvent.click(screen.getByRole("button", { name: /500 mL/ }));
    await userEvent.click(screen.getByText("从公开搜索引用"));
    const query = await screen.findByDisplayValue('"竞品 A" "A-500"');
    // Nothing is sent until the user sends the reviewed query.
    expect(api.searchCompetitor).not.toHaveBeenCalled();
    await userEvent.type(query, " flask");
    await userEvent.click(screen.getByRole("button", { name: "发送搜索" }));
    expect(api.searchCompetitor).toHaveBeenCalledWith({
      subject: { name: "竞品 A", model: "A-500", company: "" },
      query: '"竞品 A" "A-500" flask',
    });
    expect(await screen.findByText("Competitor A flask")).toBeVisible();
    expect(screen.getByText(/已省略 1 条（超出数量/)).toBeVisible();

    await userEvent.click(
      screen.getAllByRole("button", { name: "设为该对象网址" })[0],
    );
    // The site is recorded, not the long page link.
    expect(screen.getByLabelText("公开网址（仅记录）")).toHaveValue(
      "https://competitor-a.example",
    );
    expect(screen.getByText(/平台或目录网站，不代表单个企业/)).toBeVisible();
    expect(
      screen.getAllByRole("button", { name: "设为该对象网址" })[1],
    ).toBeDisabled();
    // The cell already has a typed source, so citing says it replaces it.
    await userEvent.click(
      screen.getAllByRole("button", { name: "替换现有来源并引用" })[0],
    );
    expect(
      screen.getByRole("combobox", { name: "证据类型" }),
    ).toHaveTextContent("搜索摘要（未读取网站）");
    expect(screen.getByLabelText("来源摘录")).toHaveValue(
      "Capacity 500 mL, MOQ 1,000 pcs.",
    );
    await userEvent.click(screen.getByRole("button", { name: "保存报告" }));
    const sent = vi.mocked(api.saveCompetitorReport).mock.calls[0][0].report;
    expect(sent.cells[0].evidence).toEqual({
      kind: "search-snippet",
      source: "https://competitor-a.example/flask",
      excerpt: "Capacity 500 mL, MOQ 1,000 pcs.",
      observedOn: api.searchDate("2026-11-30T04:00:00Z"),
      searchId: 5,
    });
    expect(sent.subjects[1].website).toBe("https://competitor-a.example");
  });

  it("says why a search cannot be sent and never gets stuck when the competitor is edited", async () => {
    vi.mocked(api.listCompetitorReports).mockResolvedValue([saved]);
    vi.mocked(getSearchStatus).mockResolvedValueOnce({
      ...searchReady,
      credentialStored: false,
    });
    const first = render(
      <CompetitorWorkspace products={products} onEditing={vi.fn()} />,
    );
    await userEvent.click(
      await screen.findByRole("button", { name: "打开编辑" }),
    );
    await userEvent.click(screen.getByText("公开搜索：确认企业和网址"));
    expect(
      await screen.findByText(/尚未保存 Brave Search API Key/),
    ).toBeVisible();
    await screen.findByDisplayValue('"竞品 A" "A-500"');
    expect(screen.getByRole("button", { name: "发送搜索" })).toBeDisabled();
    first.unmount();

    vi.mocked(api.searchCompetitor).mockReturnValue(new Promise(() => {}));
    render(<CompetitorWorkspace products={products} onEditing={vi.fn()} />);
    await userEvent.click(
      await screen.findByRole("button", { name: "打开编辑" }),
    );
    await userEvent.click(screen.getByText("公开搜索：确认企业和网址"));
    await screen.findByDisplayValue('"竞品 A" "A-500"');
    await userEvent.click(screen.getByRole("button", { name: "发送搜索" }));
    expect(screen.getByRole("button", { name: "正在搜索…" })).toBeDisabled();
    await userEvent.type(screen.getAllByLabelText("企业")[1], "X 公司");
    expect(cancelSearchTest).toHaveBeenCalled();
    expect(
      await screen.findByRole("button", { name: "发送搜索" }),
    ).toBeVisible();
    expect(screen.queryByRole("button", { name: "取消搜索" })).toBeNull();
  });

  it("keeps the query when a search fails and can be cancelled", async () => {
    vi.mocked(api.listCompetitorReports).mockResolvedValue([saved]);
    let reject: (reason: unknown) => void = () => undefined;
    vi.mocked(api.searchCompetitor).mockReturnValue(
      new Promise((_, fail) => {
        reject = fail;
      }),
    );
    render(<CompetitorWorkspace products={products} onEditing={vi.fn()} />);
    await userEvent.click(
      await screen.findByRole("button", { name: "打开编辑" }),
    );
    await userEvent.click(screen.getByRole("button", { name: /500 mL/ }));
    await userEvent.click(screen.getByText("从公开搜索引用"));
    await screen.findByDisplayValue('"竞品 A" "A-500"');
    await userEvent.click(screen.getByRole("button", { name: "发送搜索" }));
    await userEvent.click(screen.getByRole("button", { name: "取消搜索" }));
    expect(cancelSearchTest).toHaveBeenCalled();
    reject("已取消搜索。已发送的查询无法撤回，应用不再处理其响应。");
    expect(await screen.findByText(/已取消搜索/)).toBeVisible();
    expect(screen.getByLabelText("搜索语句")).toHaveValue('"竞品 A" "A-500"');
    expect(screen.getByRole("button", { name: "发送搜索" })).toBeEnabled();
  });

  it("removing a competitor renumbers the remaining cells", () => {
    const next = api.removeAxis(
      {
        ...report,
        subjects: [...report.subjects, api.emptySubject("reference")],
        cells: [
          { ...report.cells[0], subject: 1 },
          { ...report.cells[0], subject: 2 },
        ],
      },
      "subject",
      1,
    );
    expect(next.subjects).toHaveLength(2);
    expect(next.cells).toEqual([expect.objectContaining({ subject: 1 })]);
  });
});
