// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { useState } from "react";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as leads from "@/lib/leads";
import { cancelAiTest, getAiStatus, type AiStatus } from "@/lib/ai";
import { LeadEvaluation } from "./LeadEvaluation";
import {
  UnsavedChangesProvider,
  useGuardedNavigation,
} from "@/components/ui/unsaved-changes";

vi.mock("@/lib/leads", async (original) => ({
  ...(await original<typeof import("@/lib/leads")>()),
  getLeadDefaultProfile: vi.fn(),
  getLeadRules: vi.fn(),
  evaluateLead: vi.fn(),
  saveLeadReview: vi.fn(),
  previewLeadConversion: vi.fn(),
  convertLead: vi.fn(),
  addLeadSource: vi.fn(),
  deleteLeadSource: vi.fn(),
  generateLeadBrief: vi.fn(),
  saveLeadBrief: vi.fn(),
  clearLeadBrief: vi.fn(),
}));
vi.mock("@/lib/ai", async (original) => ({
  ...(await original<typeof import("@/lib/ai")>()),
  getAiStatus: vi.fn(),
  cancelAiTest: vi.fn(),
}));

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
const brief = {
  body: "建议核实：\n- 确认是否在德国进口真空保温瓶。",
  generation: {
    provider: "deepseek" as const,
    model: "synthetic-model",
    reportedModel: null,
    endpoint: "https://api.deepseek.com",
    generatedAt: "2026-12-02T00:00:00Z",
    inputTokens: 80,
    outputTokens: 30,
  },
  bodyDigest: "d".repeat(64),
};

const candidate: leads.LeadCandidate = {
  id: 9,
  domain: "alpha-trading.de",
  name: "Alpha Trading",
  status: "saved",
  manualSources: [
    {
      title: "Alpha about page",
      url: "https://alpha-trading.de/about",
      description: "Vacuum flask importer",
      retrievedAt: "2026-11-30",
      query: "",
      manual: true,
    },
  ],
  searchProfile: null,
  customerMatches: [],
  createdAt: "2026-11-30T03:01:00Z",
  updatedAt: "2026-11-30T03:01:00Z",
};

const profile: leads.LeadCriteria = {
  product: "vacuum flask",
  country: "DE",
  buyerType: "importer",
  exclusions: [],
};

const evaluated: leads.LeadReview = {
  candidateId: 9,
  evaluationError: null,
  evaluation: {
    profile,
    evaluatedAt: "2026-11-30T04:00:00Z",
    stale: false,
    assessment: {
      ruleVersion: "lead-rules-v1",
      matchScore: 50,
      evidenceScore: 50,
      grade: "b",
      conflicts: [],
      nextSteps: ["核实企业所在国家和主要销售市场。"],
      findings: [
        {
          dimension: "product",
          label: "产品/用途匹配",
          weight: 40,
          status: "matched",
          explanation: "人工来源提到 vacuum、flask。",
          citations: [
            {
              evidenceIndex: 0,
              title: "Alpha flasks",
              url: "https://alpha-trading.de/",
              retrievedAt: "2026-11-30T03:00:00Z",
              excerpt: "Vacuum flask range",
            },
          ],
        },
        {
          dimension: "market",
          label: "目标市场",
          weight: 25,
          status: "unknown",
          explanation: "现有摘要无法确认是否在 Germany 经营。",
          citations: [],
        },
      ],
    },
  },
  review: null,
  brief: null,
  link: null,
};

beforeEach(() => {
  vi.mocked(leads.getLeadDefaultProfile).mockResolvedValue(profile);
  vi.mocked(leads.evaluateLead).mockResolvedValue(evaluated);
  vi.mocked(leads.getLeadRules).mockResolvedValue({
    version: "lead-rules-v1",
    weights: [
      ["product", "产品/用途匹配", 40],
      ["market", "目标市场", 25],
    ],
    thresholds: ["匹配度 ≥ 75：A"],
    missing: "查不到证据记为未知，不扣分。",
  });
  vi.mocked(leads.saveLeadReview).mockResolvedValue({
    ...evaluated,
    review: {
      priority: "high",
      reason: "展会认识",
      note: "",
      updatedAt: "2026-11-30T05:00:00Z",
    },
  });
  vi.mocked(leads.previewLeadConversion).mockResolvedValue({
    candidate,
    draft: {
      id: null,
      name: "联系人未知",
      company: "Alpha Trading",
      email: "",
      phone: "",
      country: "Germany",
      source: "线索智搜",
      notes: "网站：alpha-trading.de",
    },
    duplicates: [
      {
        customerId: 4,
        customerName: "Alpha Trading GmbH（Hans）",
        reasons: ["客户邮箱域名 alpha-trading.de 与网站一致"],
      },
    ],
    link: null,
  });
  vi.mocked(leads.convertLead).mockResolvedValue({
    ...evaluated,
    link: {
      customerId: 12,
      customerName: "Alpha Trading（联系人未知）",
      mode: "created",
      linkedAt: "2026-11-30T06:00:00Z",
    },
  });
});
beforeEach(() => {
  vi.mocked(getAiStatus).mockResolvedValue(modelStatus);
  vi.mocked(cancelAiTest).mockResolvedValue(true);
  vi.mocked(leads.generateLeadBrief).mockResolvedValue(brief);
});
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

function Harness({ initial = null }: { initial?: leads.LeadReview | null }) {
  const [review, setReview] = useState<leads.LeadReview | null>(initial);
  return (
    <LeadEvaluation
      candidate={candidate}
      review={review}
      countries={[["DE", "Germany"]]}
      onCandidate={vi.fn()}
      onChanged={setReview}
    />
  );
}

describe("LeadEvaluation", { timeout: 15_000 }, () => {
  it("evaluates with the saved search profile and shows sourced, separate scores", async () => {
    render(<Harness />);
    expect(await screen.findByLabelText("产品或服务")).toHaveValue(
      "vacuum flask",
    );
    await userEvent.click(screen.getByRole("button", { name: "按规则评估" }));
    expect(leads.evaluateLead).toHaveBeenCalledWith(9, profile);
    expect(await screen.findByText("B 级")).toBeVisible();
    expect(screen.getByText("商业匹配度 50/100")).toBeVisible();
    expect(screen.getByText("证据充分度 50/100")).toBeVisible();
    expect(screen.getByText(/未知\/待核实——现有摘要无法确认/)).toBeVisible();
    expect(screen.getByText(/来源：Alpha flasks/)).toHaveTextContent(
      "摘录：Vacuum flask range",
    );
    expect(screen.getByText("核实企业所在国家和主要销售市场。")).toBeVisible();

    await userEvent.click(screen.getByRole("button", { name: "查看评估规则" }));
    expect(await screen.findByText(/规则版本：lead-rules-v1/)).toBeVisible();
    expect(screen.getByText(/不是成交概率，也不是信用评分/)).toBeVisible();
  });

  it("keeps the model brief in its own section, apart from the note, and saves it only on request", async () => {
    const savedBrief: leads.LeadReview = {
      ...evaluated,
      brief: {
        body: brief.body,
        generation: brief.generation,
        evaluatedAt: "2026-11-30T04:00:00Z",
        edited: false,
        outdated: false,
        updatedAt: "2026-12-02T00:01:00Z",
      },
    };
    vi.mocked(leads.saveLeadBrief).mockResolvedValue(savedBrief);
    const onChanged = vi.fn();
    render(
      <LeadEvaluation
        candidate={candidate}
        onCandidate={vi.fn()}
        review={{
          ...evaluated,
          review: {
            priority: "normal",
            reason: "",
            note: "展会上见过",
            updatedAt: "2026-11-30T05:00:00Z",
          },
        }}
        countries={[["DE", "Germany"]]}
        onChanged={onChanged}
      />,
    );
    expect(getAiStatus).not.toHaveBeenCalled();
    await userEvent.click(
      await screen.findByRole("button", { name: "查看模型与发送范围" }),
    );
    expect(await screen.findByText(/1 条人工补充来源中最新的/)).toBeVisible();
    expect(leads.generateLeadBrief).not.toHaveBeenCalled();
    await userEvent.click(
      screen.getByRole("button", { name: "发送人工来源并生成核实要点" }),
    );
    expect(leads.generateLeadBrief).toHaveBeenCalledWith({
      candidateId: 9,
      expectedEvaluatedAt: "2026-11-30T04:00:00Z",
      expectedSettings: modelStatus.settings,
    });
    await userEvent.click(
      await screen.findByRole("button", { name: "采用为核实要点" }),
    );
    expect(screen.getByLabelText("模型核实要点内容")).toHaveValue(brief.body);
    expect(screen.getByText(/本次采用，尚未保存/)).toBeVisible();
    // The human note and the rule result are untouched.
    expect(screen.getByLabelText("人工备注")).toHaveValue("展会上见过");
    expect(screen.getByText("B 级")).toBeVisible();
    expect(leads.saveLeadBrief).not.toHaveBeenCalled();

    await userEvent.click(screen.getByRole("button", { name: "保存核实要点" }));
    expect(leads.saveLeadBrief).toHaveBeenCalledWith(9, {
      body: brief.body,
      generation: brief.generation,
      evaluatedAt: "2026-11-30T04:00:00Z",
      adoptedDigest: brief.bodyDigest,
    });
    expect(onChanged).toHaveBeenCalledWith(savedBrief);
    expect(leads.saveLeadReview).not.toHaveBeenCalled();
  });

  it("shows a saved brief's state, saves edits without a new digest, and can clear it", async () => {
    const withBrief: leads.LeadReview = {
      ...evaluated,
      brief: {
        body: brief.body,
        generation: brief.generation,
        evaluatedAt: "2026-11-29T04:00:00Z",
        edited: true,
        outdated: true,
        updatedAt: "2026-12-02T00:01:00Z",
      },
    };
    vi.mocked(leads.saveLeadBrief).mockResolvedValue(withBrief);
    vi.mocked(leads.clearLeadBrief).mockResolvedValue({ ...evaluated });
    render(
      <LeadEvaluation
        candidate={candidate}
        review={withBrief}
        countries={[["DE", "Germany"]]}
        onCandidate={vi.fn()}
        onChanged={vi.fn()}
      />,
    );
    expect(await screen.findByText(/采用后已经人工修改/)).toBeVisible();
    expect(screen.getByText(/基于旧的评估/)).toBeVisible();
    const text = screen.getByLabelText("模型核实要点内容");
    await userEvent.type(text, "补充");
    await userEvent.click(screen.getByRole("button", { name: "保存核实要点" }));
    expect(leads.saveLeadBrief).toHaveBeenCalledWith(9, {
      body: `${brief.body}补充`,
      generation: brief.generation,
      evaluatedAt: "2026-11-29T04:00:00Z",
      adoptedDigest: null,
    });
    await userEvent.click(screen.getByRole("button", { name: "清除核实要点" }));
    expect(leads.clearLeadBrief).toHaveBeenCalledWith(9);
  });

  it("offers no brief before evaluating or when the evaluation is stale", () => {
    const { rerender } = render(
      <LeadEvaluation
        candidate={candidate}
        review={null}
        countries={[["DE", "Germany"]]}
        onCandidate={vi.fn()}
        onChanged={vi.fn()}
      />,
    );
    expect(
      screen.queryByRole("button", { name: "查看模型与发送范围" }),
    ).toBeNull();
    rerender(
      <LeadEvaluation
        candidate={candidate}
        review={{
          ...evaluated,
          evaluation: { ...evaluated.evaluation!, stale: true },
        }}
        countries={[["DE", "Germany"]]}
        onCandidate={vi.fn()}
        onChanged={vi.fn()}
      />,
    );
    expect(screen.getByText(/请重新评估后再生成模型核实要点/)).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "查看模型与发送范围" }),
    ).toBeNull();
  });

  it("saves the human decision apart from the rule result", async () => {
    render(<Harness />);
    await screen.findByLabelText("产品或服务");
    await userEvent.type(screen.getByLabelText("调整理由"), "展会认识");
    await userEvent.click(screen.getByRole("button", { name: "保存人工复核" }));
    expect(leads.saveLeadReview).toHaveBeenCalledWith(9, {
      priority: "normal",
      reason: "展会认识",
      note: "",
    });
    expect(await screen.findByText("人工复核已保存。")).toBeVisible();
  });

  it("previews honest customer fields, offers linking, then creates once", async () => {
    render(<Harness />);
    await userEvent.click(
      await screen.findByRole("button", { name: "预览转为客户" }),
    );
    expect(await screen.findByLabelText("客户姓名")).toHaveValue("联系人未知");
    expect(screen.getByLabelText("公司名称")).toHaveValue("Alpha Trading");
    expect(screen.getByLabelText("电子邮箱")).toHaveValue("");
    expect(screen.getByRole("note")).toHaveTextContent("可能已是客户");
    expect(screen.getByRole("button", { name: "关联此客户" })).toBeVisible();

    await userEvent.click(screen.getByRole("button", { name: "确认创建客户" }));
    expect(leads.convertLead).toHaveBeenCalledWith(9, {
      mode: "create",
      customer: expect.objectContaining({ name: "联系人未知" }),
    });
    expect(
      await screen.findByText(/已创建客户：Alpha Trading（联系人未知）/),
    ).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "确认创建客户" }),
    ).not.toBeInTheDocument();
  });

  it("keeps the draft when conversion fails", async () => {
    vi.mocked(leads.convertLead).mockRejectedValueOnce("客户姓名不能为空。");
    render(<Harness />);
    await userEvent.click(
      await screen.findByRole("button", { name: "预览转为客户" }),
    );
    const company = await screen.findByLabelText("公司名称");
    await userEvent.clear(company);
    await userEvent.type(company, "Alpha GmbH");
    await userEvent.click(screen.getByRole("button", { name: "确认创建客户" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "客户姓名不能为空",
    );
    expect(screen.getByLabelText("公司名称")).toHaveValue("Alpha GmbH");
  });
  it("flags an edited profile and shows no match score without evidence", async () => {
    vi.mocked(leads.evaluateLead).mockResolvedValue({
      ...evaluated,
      evaluation: {
        ...evaluated.evaluation!,
        assessment: {
          ...evaluated.evaluation!.assessment,
          grade: "needs-verification",
          matchScore: 0,
          evidenceScore: 0,
        },
      },
    });
    render(<Harness />);
    await userEvent.click(
      await screen.findByRole("button", { name: "按规则评估" }),
    );
    expect(
      await screen.findByText(/商业匹配度 —（证据不足，无法判断）/),
    ).toBeVisible();
    await userEvent.type(screen.getByLabelText("产品或服务"), " lids");
    expect(screen.getByText(/画像已修改/)).toBeVisible();
  });

  it("shows every field that will be written, including source and phone", async () => {
    render(<Harness />);
    await userEvent.click(
      await screen.findByRole("button", { name: "预览转为客户" }),
    );
    expect(await screen.findByLabelText("客户来源")).toHaveValue("线索智搜");
    expect(screen.getByLabelText("联系电话")).toHaveValue("");
  });

  it("adds and removes the user's own sources, keeping the input on failure", async () => {
    const source: leads.LeadEvidence = {
      title: "展会名录",
      url: "",
      description: "Importer of vacuum flasks",
      retrievedAt: "2026-11-29",
      query: "",
      manual: true,
    };
    const stale = {
      ...evaluated,
      evaluation: { ...evaluated.evaluation!, stale: true },
    };
    function SourceHarness() {
      const [lead, setLead] = useState(candidate);
      const [review, setReview] = useState<leads.LeadReview | null>(evaluated);
      return (
        <LeadEvaluation
          candidate={lead}
          review={review}
          countries={[["DE", "Germany"]]}
          onCandidate={setLead}
          onChanged={setReview}
        />
      );
    }
    render(<SourceHarness />);
    await userEvent.click(
      screen.getByText("补充一条来源", { selector: "summary" }),
    );
    const save = screen.getByRole("button", { name: "保存补充来源" });
    expect(save).toBeDisabled();
    await userEvent.type(screen.getByLabelText("来源名称"), "展会名录");
    await userEvent.type(
      screen.getByLabelText("原文摘录"),
      "Importer of vacuum flasks",
    );
    await userEvent.type(screen.getByLabelText("看到的日期"), "2026-11-29");
    vi.mocked(leads.addLeadSource).mockRejectedValueOnce(
      "来源日期不能晚于今天。",
    );
    await userEvent.click(save);
    expect(await screen.findByText(/来源日期不能晚于今天/)).toBeVisible();
    expect(screen.getByLabelText("来源名称")).toHaveValue("展会名录");

    vi.mocked(leads.addLeadSource).mockResolvedValueOnce({
      candidate: { ...candidate, manualSources: [source] },
      review: stale,
    });
    await userEvent.click(save);
    expect(leads.addLeadSource).toHaveBeenLastCalledWith(9, {
      title: "展会名录",
      url: "",
      excerpt: "Importer of vacuum flasks",
      observedOn: "2026-11-29",
    });
    expect(
      await screen.findByText("摘录：Importer of vacuum flasks"),
    ).toBeVisible();
    expect(screen.getByText(/评估已过期/)).toBeVisible();
    expect(screen.getByLabelText("来源名称")).toHaveValue("");

    expect(
      screen.getByText("补充一条来源", { selector: "summary" }),
    ).toHaveFocus();

    // A source added while the confirmation is open does not take it over.
    const remove = () =>
      screen.getByRole("button", { name: "删除补充来源：展会名录" });
    await userEvent.click(remove());
    expect(screen.getByRole("button", { name: "保留" })).toHaveFocus();
    await userEvent.click(screen.getByRole("button", { name: "保留" }));
    expect(remove()).toHaveFocus();
    await userEvent.click(remove());
    vi.mocked(leads.addLeadSource).mockResolvedValueOnce({
      candidate: {
        ...candidate,
        manualSources: [{ ...source, title: "名片" }, source],
      },
      review: stale,
    });
    await userEvent.type(screen.getByLabelText("来源名称"), "名片");
    await userEvent.type(screen.getByLabelText("原文摘录"), "x");
    await userEvent.type(screen.getByLabelText("看到的日期"), "2026-11-29");
    await userEvent.click(save);
    expect(
      await screen.findByRole("button", { name: "删除补充来源：名片" }),
    ).toBeVisible();

    vi.mocked(leads.deleteLeadSource).mockResolvedValueOnce({
      candidate,
      review: stale,
    });
    expect(leads.deleteLeadSource).not.toHaveBeenCalled();
    await userEvent.click(
      screen.getByRole("button", { name: "确认删除这条来源" }),
    );
    expect(leads.deleteLeadSource).toHaveBeenCalledWith(9, source);
    expect(await screen.findByText(/补充来源已删除/)).toBeVisible();
    expect(screen.queryByText("摘录：Importer of vacuum flasks")).toBeNull();
  });
});

function NavigationHarness({
  initial = null,
}: {
  initial?: leads.LeadReview | null;
}) {
  const guard = useGuardedNavigation();
  const [left, setLeft] = useState(false);
  return left ? (
    <p>已离开线索</p>
  ) : (
    <>
      <button onClick={() => guard(() => setLeft(true))}>离开线索</button>
      <Harness initial={initial} />
    </>
  );
}

function protectedEvaluation(initial: leads.LeadReview | null = null) {
  render(
    <UnsavedChangesProvider>
      <NavigationHarness initial={initial} />
    </UnsavedChangesProvider>,
  );
}

it("protects human review on navigation, retaining it after failure and saving once before leaving", async () => {
  const user = userEvent.setup();
  vi.mocked(leads.saveLeadReview)
    .mockRejectedValueOnce("写入失败")
    .mockResolvedValueOnce({
      ...evaluated,
      review: {
        priority: "normal",
        reason: "",
        note: "展会复核",
        updatedAt: "2026-12-05T00:00:00Z",
      },
    });
  protectedEvaluation();
  await user.type(screen.getByLabelText("人工备注"), "展会复核");
  await user.click(screen.getByRole("button", { name: "离开线索" }));
  expect(screen.getByRole("dialog")).toBeVisible();
  expect(screen.getByRole("button", { name: "继续编辑" })).toHaveFocus();
  await user.click(screen.getByRole("button", { name: "继续编辑" }));
  expect(screen.getByLabelText("人工备注")).toHaveValue("展会复核");
  await user.click(screen.getByRole("button", { name: "离开线索" }));
  await user.click(screen.getByRole("button", { name: "保存后离开" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("写入失败");
  expect(screen.getByLabelText("人工备注")).toHaveValue("展会复核");
  expect(screen.queryByText("已离开线索")).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "离开线索" }));
  await user.click(screen.getByRole("button", { name: "保存后离开" }));
  expect(await screen.findByText("已离开线索")).toBeVisible();
  expect(leads.saveLeadReview).toHaveBeenCalledTimes(2);
  expect(leads.saveLeadReview).toHaveBeenLastCalledWith(9, {
    priority: "normal",
    reason: "",
    note: "展会复核",
  });
});

it("blocks navigation and editing while a review write is pending, then leaves without a stale dirty prompt", async () => {
  const user = userEvent.setup();
  let finish!: (value: leads.LeadReview) => void;
  vi.mocked(leads.saveLeadReview).mockReturnValueOnce(
    new Promise((resolve) => {
      finish = resolve;
    }),
  );
  protectedEvaluation();
  await user.type(screen.getByLabelText("人工备注"), "已确认");
  await user.click(screen.getByRole("button", { name: "保存人工复核" }));
  expect(screen.getByLabelText("人工备注")).toBeDisabled();
  await user.click(screen.getByRole("button", { name: "离开线索" }));
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(screen.queryByText("已离开线索")).not.toBeInTheDocument();
  expect(leads.saveLeadReview).toHaveBeenCalledOnce();
  await act(async () =>
    finish({
      ...evaluated,
      review: {
        priority: "normal",
        reason: "",
        note: "已确认",
        updatedAt: "2026-12-05T00:00:00Z",
      },
    }),
  );
  await user.click(screen.getByRole("button", { name: "离开线索" }));
  expect(screen.getByText("已离开线索")).toBeVisible();
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
});

it("protects customer field edits without creating a customer through generic save-and-leave", async () => {
  const user = userEvent.setup();
  protectedEvaluation();
  await user.click(screen.getByRole("button", { name: "预览转为客户" }));
  await user.type(await screen.findByLabelText("公司名称"), " GmbH");
  await user.click(screen.getByRole("button", { name: "离开线索" }));
  await user.click(screen.getByRole("button", { name: "保存后离开" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("确认创建客户");
  expect(screen.getByLabelText("公司名称")).toHaveValue("Alpha Trading GmbH");
  expect(leads.convertLead).not.toHaveBeenCalled();
  await user.click(screen.getByRole("button", { name: "离开线索" }));
  await user.click(screen.getByRole("button", { name: "放弃并离开" }));
  expect(screen.getByText("已离开线索")).toBeVisible();
  expect(leads.convertLead).not.toHaveBeenCalled();
});

it("protects an adopted model brief and saves it on request before leaving", async () => {
  const user = userEvent.setup();
  vi.mocked(leads.saveLeadBrief).mockResolvedValueOnce({
    ...evaluated,
    brief: {
      ...brief,
      evaluatedAt: evaluated.evaluation!.evaluatedAt,
      edited: false,
      outdated: false,
      updatedAt: "2026-12-05T00:00:00Z",
    },
  });
  protectedEvaluation(evaluated);
  await user.click(screen.getByRole("button", { name: "查看模型与发送范围" }));
  await user.click(
    await screen.findByRole("button", { name: "发送人工来源并生成核实要点" }),
  );
  await user.click(
    await screen.findByRole("button", { name: "采用为核实要点" }),
  );
  await user.click(screen.getByRole("button", { name: "离开线索" }));
  await user.click(screen.getByRole("button", { name: "继续编辑" }));
  expect(screen.getByLabelText("模型核实要点内容")).toHaveValue(brief.body);
  expect(leads.saveLeadBrief).not.toHaveBeenCalled();
  await user.click(screen.getByRole("button", { name: "离开线索" }));
  await user.click(screen.getByRole("button", { name: "保存后离开" }));
  expect(await screen.findByText("已离开线索")).toBeVisible();
  expect(leads.saveLeadBrief).toHaveBeenCalledOnce();
});

it("locks manual source fields while saving before leaving and leaves only after the source is saved", async () => {
  const user = userEvent.setup();
  let finish!: (value: leads.LeadSourceChange) => void;
  vi.mocked(leads.addLeadSource).mockReturnValueOnce(
    new Promise((resolve) => {
      finish = resolve;
    }),
  );
  protectedEvaluation();
  await user.click(screen.getByText("补充一条来源", { selector: "summary" }));
  await user.type(screen.getByLabelText("来源名称"), "展会名录");
  await user.type(
    screen.getByLabelText("原文摘录"),
    "Importer of vacuum flasks",
  );
  await user.type(screen.getByLabelText("看到的日期"), "2026-12-05");
  await user.click(screen.getByRole("button", { name: "离开线索" }));
  await user.click(screen.getByRole("button", { name: "保存后离开" }));
  await waitFor(() => expect(leads.addLeadSource).toHaveBeenCalledOnce());
  expect(screen.getByLabelText("来源名称")).toBeDisabled();
  expect(screen.getByLabelText("原文摘录")).toBeDisabled();
  expect(screen.getByLabelText("看到的日期")).toBeDisabled();
  await user.type(screen.getByLabelText("原文摘录"), " lost text");
  expect(screen.getByLabelText("原文摘录")).toHaveValue(
    "Importer of vacuum flasks",
  );
  expect(screen.queryByText("已离开线索")).not.toBeInTheDocument();
  await act(async () => finish({ candidate, review: evaluated }));
  expect(await screen.findByText("已离开线索")).toBeVisible();
});
