// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import * as api from "@/lib/competitors";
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
}));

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
