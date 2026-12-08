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
import * as leads from "@/lib/leads";
import * as search from "@/lib/search";
import { cancelAiTest, getAiStatus, type AiStatus } from "@/lib/ai";
import { chooseSelectOption } from "@/test/select";
import { LeadWorkspace } from "./LeadWorkspace";
import { UnsavedChangesProvider } from "@/components/ui/unsaved-changes";

vi.mock("@/lib/leads", async (original) => ({
  ...(await original<typeof import("@/lib/leads")>()),
  getLeadCountries: vi.fn(),
  previewLeadQuery: vi.fn(),
  searchLeads: vi.fn(),
  listLeadSearches: vi.fn(),
  getLeadSearch: vi.fn(),
  markLeadCandidate: vi.fn(),
  setLeadCandidateStatus: vi.fn(),
  listLeadCandidates: vi.fn(),
  listLeadReviews: vi.fn(),
  getLeadDefaultProfile: vi.fn(),
  parseLeadRequest: vi.fn(),
  addLeadSource: vi.fn(),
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
const parsed: leads.LeadQueryPreview = {
  body: "产品或服务：vacuum flask\n目标国家：Germany（DE）（依据原话「德国」）\n未能放进条件的内容：员工 50 人以上",
  generation: {
    provider: "deepseek",
    model: "synthetic-model",
    reportedModel: null,
    endpoint: "https://api.deepseek.com",
    generatedAt: "2026-12-02T00:00:00Z",
    inputTokens: 70,
    outputTokens: 30,
  },
  criteria: {
    product: "vacuum flask",
    country: "DE",
    buyerType: "distributor",
    exclusions: ["amazon", "alibaba"],
  },
  unresolved: ["员工 50 人以上"],
};
vi.mock("@/lib/search", async (original) => ({
  ...(await original<typeof import("@/lib/search")>()),
  getSearchStatus: vi.fn(),
  cancelSearchTest: vi.fn(),
}));

const ready = {
  settings: { enabled: true },
  settingsError: null,
  credentialStored: true,
  credentialError: null,
  testRunning: false,
  endpoint: "https://api.search.brave.com/res/v1/web/search",
  testQuery: "x",
};

const result: leads.LeadSearch = {
  id: 3,
  criteria: {
    product: "vacuum flask",
    country: "DE",
    buyerType: "importer",
    exclusions: [],
  },
  query: '"vacuum flask" importer Germany',
  retrievedAt: "2026-11-30T03:00:00Z",
  omittedResults: 1,
  excludedResults: 0,
  groups: [
    {
      domain: "alpha-trading.de",
      results: [
        {
          title: "Alpha Trading GmbH",
          url: "https://alpha-trading.de/",
          description: "<b>Importer</b> of flasks",
        },
      ],
      directory: false,
      suggestedName: "Alpha Trading GmbH",
      customerMatches: [
        {
          customerId: 1,
          customerName: "Alpha Trading GmbH（Hans）",
          reasons: ["客户邮箱域名 alpha-trading.de 与网站一致"],
        },
      ],
      pool: null,
    },
  ],
};

const candidate: leads.LeadCandidate = {
  id: 9,
  domain: "alpha-trading.de",
  name: "Alpha Trading GmbH",
  status: "saved",
  manualSources: [],
  searchProfile: null,
  customerMatches: [],
  createdAt: "2026-11-30T03:01:00Z",
  updatedAt: "2026-11-30T03:01:00Z",
};

beforeEach(() => {
  vi.mocked(search.getSearchStatus).mockResolvedValue(ready);
  vi.mocked(search.cancelSearchTest).mockResolvedValue(true);
  vi.mocked(leads.getLeadCountries).mockResolvedValue([["DE", "Germany"]]);
  vi.mocked(leads.previewLeadQuery).mockResolvedValue(result.query);
  vi.mocked(leads.searchLeads).mockResolvedValue(result);
  vi.mocked(leads.listLeadSearches).mockResolvedValue([]);
  vi.mocked(leads.listLeadCandidates).mockResolvedValue([]);
  vi.mocked(leads.listLeadReviews).mockResolvedValue([]);
  vi.mocked(leads.getLeadDefaultProfile).mockResolvedValue(null);
  vi.mocked(leads.markLeadCandidate).mockResolvedValue(candidate);
  vi.mocked(leads.setLeadCandidateStatus).mockResolvedValue({
    ...candidate,
    status: "ignored",
  });
});
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe("LeadWorkspace", { timeout: 15_000 }, () => {
  it("shows the exact query before searching and sends the edited text", async () => {
    render(<LeadWorkspace />);
    expect(screen.getByText(/公开获客搜索/)).toBeVisible();
    await userEvent.type(screen.getByLabelText("产品或服务"), "vacuum flask");
    await chooseSelectOption("目标国家", "Germany（DE）");
    await userEvent.type(screen.getByLabelText("排除词"), "amazon，alibaba");
    expect(
      screen.queryByRole("button", { name: "搜索公开企业" }),
    ).not.toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "生成搜索语句" }));
    expect(leads.previewLeadQuery).toHaveBeenCalledWith({
      product: "vacuum flask",
      country: "DE",
      buyerType: "importer",
      exclusions: ["amazon", "alibaba"],
    });
    const query = await screen.findByLabelText(/将发送的搜索语句/);
    expect(query).toHaveValue(result.query);
    await userEvent.type(query, " thermos");

    await userEvent.click(screen.getByRole("button", { name: "搜索公开企业" }));
    expect(leads.searchLeads).toHaveBeenCalledWith(
      expect.objectContaining({ query: `${result.query} thermos` }),
    );
    expect(await screen.findByText("搜索结果 · 1 个网站")).toBeVisible();
    // Provider text is shown as text, never as markup.
    expect(screen.getByText(/<b>Importer<\/b> of flasks/)).toBeVisible();
    expect(screen.getByRole("note")).toHaveTextContent(
      "客户邮箱域名 alpha-trading.de 与网站一致",
    );
    expect(screen.getByText(/另有 1 条结果/)).toBeVisible();
    expect(screen.queryByText(/含排除词/)).not.toBeInTheDocument();
  });

  it("counts results removed for exclusion words beside the omitted ones", async () => {
    vi.mocked(leads.searchLeads).mockResolvedValue({
      ...result,
      omittedResults: 0,
      excludedResults: 14,
    });
    render(<LeadWorkspace />);
    await userEvent.type(screen.getByLabelText("产品或服务"), "flask");
    await userEvent.click(screen.getByRole("button", { name: "生成搜索语句" }));
    await userEvent.click(
      await screen.findByRole("button", { name: "搜索公开企业" }),
    );
    expect(await screen.findByText("搜索结果 · 1 个网站")).toBeVisible();
    expect(screen.getByText(/另有 14 条结果含排除词，已去掉/)).toBeVisible();
    expect(screen.queryByText(/不安全或超出上限/)).not.toBeInTheDocument();
  });

  it("fills the form from a described request only when adopted, and never searches", async () => {
    vi.mocked(getAiStatus).mockResolvedValue(modelStatus);
    vi.mocked(leads.parseLeadRequest).mockResolvedValue(parsed);
    render(<LeadWorkspace />);
    await userEvent.type(
      await screen.findByLabelText("需求描述"),
      "找德国的 vacuum flask 分销商",
    );
    expect(getAiStatus).not.toHaveBeenCalled();
    await userEvent.click(
      screen.getByText(/用一句话描述要找的客户/, { selector: "summary" }),
    );
    await userEvent.click(
      screen.getByRole("button", { name: "查看模型与发送范围" }),
    );
    expect(
      await screen.findByText("将发送描述：找德国的 vacuum flask 分销商"),
    ).toBeVisible();
    expect(leads.parseLeadRequest).not.toHaveBeenCalled();
    await userEvent.click(
      screen.getByRole("button", { name: "发送描述并整理条件" }),
    );
    expect(leads.parseLeadRequest).toHaveBeenCalledWith({
      request: "找德国的 vacuum flask 分销商",
      expectedSettings: modelStatus.settings,
    });
    expect(await screen.findByText(/依据原话「德国」/)).toBeVisible();
    expect(screen.getByLabelText("产品或服务")).toHaveValue("");

    await userEvent.click(screen.getByRole("button", { name: "填入搜索条件" }));
    expect(screen.getByLabelText("产品或服务")).toHaveValue("vacuum flask");
    expect(
      screen.getByRole("combobox", { name: "买家类型" }),
    ).toHaveTextContent("分销商");
    expect(screen.getByLabelText("排除词")).toHaveValue("amazon, alibaba");
    expect(leads.previewLeadQuery).not.toHaveBeenCalled();
    expect(leads.searchLeads).not.toHaveBeenCalled();
  });

  it("keeps conditions the request does not state and what it could not cover", async () => {
    vi.mocked(getAiStatus).mockResolvedValue(modelStatus);
    vi.mocked(leads.parseLeadRequest).mockResolvedValue({
      ...parsed,
      criteria: {
        product: "LED",
        country: "",
        buyerType: "any",
        exclusions: [],
      },
      unresolved: ["德国和法国"],
    });
    render(<LeadWorkspace />);
    await userEvent.type(
      await screen.findByLabelText("产品或服务"),
      "原有产品",
    );
    await userEvent.type(screen.getByLabelText("排除词"), "amazon");
    await userEvent.click(
      screen.getByText(/用一句话描述要找的客户/, { selector: "summary" }),
    );
    const request = screen.getByLabelText("需求描述");
    await userEvent.type(request, "德国和法国的 LED 买家");
    await userEvent.click(
      screen.getByRole("button", { name: "查看模型与发送范围" }),
    );
    await userEvent.click(
      await screen.findByRole("button", { name: "发送描述并整理条件" }),
    );
    await userEvent.click(
      await screen.findByRole("button", { name: "填入搜索条件" }),
    );
    expect(screen.getByLabelText("产品或服务")).toHaveValue("LED");
    expect(
      screen.getByRole("combobox", { name: "买家类型" }),
    ).toHaveTextContent("进口商");
    expect(screen.getByLabelText("排除词")).toHaveValue("amazon");
    expect(
      screen.getByText(/描述中未放进条件的内容：德国和法国/),
    ).toBeVisible();
    // A new description starts over.
    await userEvent.type(request, "。");
    expect(screen.queryByText(/描述中未放进条件的内容/)).toBeNull();
  });

  it("keeps the review and send buttons focusable while busy and ignores repeated presses", async () => {
    // Unmounting cancels the request that is still running.
    vi.mocked(cancelAiTest).mockResolvedValue(true);
    let loaded: (value: AiStatus) => void = () => undefined;
    vi.mocked(getAiStatus).mockReturnValueOnce(
      new Promise((resolve) => {
        loaded = resolve;
      }),
    );
    vi.mocked(leads.parseLeadRequest).mockReturnValueOnce(
      new Promise(() => undefined),
    );
    render(<LeadWorkspace />);
    await userEvent.click(
      await screen.findByText(/用一句话描述要找的客户/, {
        selector: "summary",
      }),
    );
    const review = screen.getByRole("button", { name: "查看模型与发送范围" });
    // Nothing to send: a real block, not a busy state.
    expect(review).toBeDisabled();
    await userEvent.type(screen.getByLabelText("需求描述"), "flask");
    expect(review).toBeEnabled();

    // WebKit restarts Tab at the top of the page when a focused button is disabled.
    await userEvent.tab();
    expect(review).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    expect(review).toBeEnabled();
    expect(review).toHaveAttribute("aria-disabled", "true");
    await userEvent.keyboard("{Enter}");
    expect(getAiStatus).toHaveBeenCalledTimes(1);
    await act(async () => loaded(modelStatus));
    expect(review).not.toHaveAttribute("aria-disabled");

    await userEvent.tab();
    const send = screen.getByRole("button", { name: "发送描述并整理条件" });
    expect(send).toHaveFocus();
    await userEvent.keyboard("{Enter}");
    expect(send).toBeEnabled();
    expect(send).toHaveAttribute("aria-disabled", "true");
    await userEvent.keyboard("{Enter}");
    expect(leads.parseLeadRequest).toHaveBeenCalledTimes(1);
    await userEvent.tab();
    expect(screen.getByRole("button", { name: "取消模型生成" })).toHaveFocus();
  });

  it("drops a running reading when the request changes and keeps the form on failure", async () => {
    vi.mocked(getAiStatus).mockResolvedValue(modelStatus);
    vi.mocked(cancelAiTest).mockResolvedValue(true);
    let finish: (value: leads.LeadQueryPreview) => void = () => undefined;
    vi.mocked(leads.parseLeadRequest).mockReturnValueOnce(
      new Promise((resolve) => {
        finish = resolve;
      }),
    );
    render(<LeadWorkspace />);
    await userEvent.type(
      await screen.findByLabelText("产品或服务"),
      "原有产品",
    );
    await userEvent.click(
      screen.getByText(/用一句话描述要找的客户/, { selector: "summary" }),
    );
    const request = screen.getByLabelText("需求描述");
    await userEvent.type(request, "flask");
    const send = async () => {
      await userEvent.click(
        screen.getByRole("button", { name: "查看模型与发送范围" }),
      );
      await userEvent.click(
        await screen.findByRole("button", { name: "发送描述并整理条件" }),
      );
    };
    await send();
    await userEvent.type(request, "s");
    expect(cancelAiTest).toHaveBeenCalledTimes(1);
    finish(parsed);
    expect(screen.queryByRole("button", { name: "填入搜索条件" })).toBeNull();

    vi.mocked(leads.parseLeadRequest).mockRejectedValueOnce(
      "模型写的「保温杯」不是你原话中的内容，已拒绝整个结果；表单未更改。",
    );
    await send();
    expect(await screen.findByText(/不是你原话中的内容/)).toBeVisible();
    expect(screen.getByLabelText("产品或服务")).toHaveValue("原有产品");
    expect(request).toHaveValue("flasks");
  });

  it("blocks searching until search is enabled but keeps the pool readable", async () => {
    vi.mocked(search.getSearchStatus).mockResolvedValue({
      ...ready,
      credentialStored: false,
    });
    vi.mocked(leads.listLeadCandidates).mockResolvedValue([candidate]);
    render(<LeadWorkspace />);
    expect(await screen.findByText(/公开搜索未启用/)).toBeVisible();
    expect(
      await screen.findByText(/alpha-trading\.de · 0 条人工来源/),
    ).toBeVisible();
    await userEvent.type(screen.getByLabelText("产品或服务"), "flask");
    await userEvent.click(screen.getByRole("button", { name: "生成搜索语句" }));
    expect(
      await screen.findByRole("button", { name: "搜索公开企业" }),
    ).toBeDisabled();
  });

  it("keeps earlier results when a search fails and supports cancel", async () => {
    let fail: (reason: unknown) => void = () => undefined;
    vi.mocked(leads.searchLeads)
      .mockResolvedValueOnce(result)
      .mockReturnValueOnce(
        new Promise((_, reject) => {
          fail = reject;
        }),
      );
    vi.mocked(search.cancelSearchTest).mockImplementation(async () => {
      fail("已取消搜索。已发送的查询无法撤回，应用不再处理其响应。");
      return true;
    });
    render(<LeadWorkspace />);
    await userEvent.type(screen.getByLabelText("产品或服务"), "flask");
    await userEvent.click(screen.getByRole("button", { name: "生成搜索语句" }));
    await userEvent.click(
      await screen.findByRole("button", { name: "搜索公开企业" }),
    );
    expect(await screen.findByText("搜索结果 · 1 个网站")).toBeVisible();

    await userEvent.click(screen.getByRole("button", { name: "搜索公开企业" }));
    await userEvent.click(screen.getByRole("button", { name: "取消搜索" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("无法撤回");
    expect(screen.getByText("搜索结果 · 1 个网站")).toBeVisible();
  });

  it("saves to the pool without creating a customer and can ignore later", async () => {
    vi.mocked(leads.listLeadCandidates)
      .mockResolvedValueOnce([])
      .mockResolvedValue([candidate]);
    render(<LeadWorkspace />);
    await userEvent.type(screen.getByLabelText("产品或服务"), "flask");
    await userEvent.click(screen.getByRole("button", { name: "生成搜索语句" }));
    await userEvent.click(
      await screen.findByRole("button", { name: "搜索公开企业" }),
    );
    // A new lead is saved under the name the user confirms, not the result title.
    const name = await screen.findByLabelText("企业名称（保存前确认）");
    await userEvent.clear(name);
    expect(screen.getByRole("button", { name: "保存到线索池" })).toBeDisabled();
    await userEvent.type(name, "Alpha Trading GmbH");
    await userEvent.click(screen.getByRole("button", { name: "保存到线索池" }));
    expect(leads.markLeadCandidate).toHaveBeenCalledWith(
      3,
      "alpha-trading.de",
      "saved",
      "Alpha Trading GmbH",
    );
    expect(await screen.findByText(/未创建客户/)).toBeVisible();
    expect(screen.getByText("已在线索池")).toBeVisible();

    // The last ignore button belongs to the pool card (the result card keeps its own).
    const ignore = await screen.findAllByRole("button", { name: "忽略" });
    await userEvent.click(ignore[ignore.length - 1]);
    expect(leads.setLeadCandidateStatus).toHaveBeenCalledWith(
      9,
      "ignored",
      undefined,
    );
  });

  it("filters the pool and separates saved from ignored", async () => {
    vi.mocked(leads.listLeadCandidates).mockResolvedValue([
      candidate,
      {
        ...candidate,
        id: 10,
        domain: "beta.de",
        name: "Beta",
        status: "ignored",
      },
    ]);
    render(<LeadWorkspace />);
    expect(
      await screen.findByText(/alpha-trading\.de · 0 条人工来源/),
    ).toBeVisible();
    expect(screen.queryByText(/beta\.de/)).not.toBeInTheDocument();
    await userEvent.type(screen.getByLabelText("检索线索池"), "zzz");
    expect(screen.getByText("没有符合检索条件的线索。")).toBeVisible();
    await userEvent.clear(screen.getByLabelText("检索线索池"));
    await userEvent.click(screen.getByRole("button", { name: /已忽略/ }));
    expect(screen.getByText(/beta\.de · 0 条人工来源/)).toBeVisible();
    expect(screen.getByRole("button", { name: "恢复到已保存" })).toBeVisible();
  });
  it("asks for a name before restoring a site that was ignored unnamed", async () => {
    vi.mocked(leads.listLeadCandidates).mockResolvedValue([
      {
        ...candidate,
        id: 10,
        domain: "beta.de",
        name: "beta.de",
        status: "ignored",
      },
    ]);
    render(<LeadWorkspace />);
    await userEvent.click(
      await screen.findByRole("button", { name: /已忽略/ }),
    );
    const restore = screen.getByRole("button", { name: "恢复到已保存" });
    expect(restore).toBeDisabled();
    await userEvent.type(
      screen.getByLabelText("企业名称（恢复前确认）"),
      "Beta GmbH",
    );
    await userEvent.click(restore);
    expect(leads.setLeadCandidateStatus).toHaveBeenCalledWith(
      10,
      "saved",
      "Beta GmbH",
    );
  });
  it("does not get stuck when a snapshot is opened during a search", async () => {
    let finish: (value: leads.LeadSearch) => void = () => undefined;
    vi.mocked(leads.listLeadSearches).mockResolvedValue([
      { id: 1, query: "older", retrievedAt: result.retrievedAt, domains: 0 },
    ]);
    vi.mocked(leads.getLeadSearch).mockResolvedValue({
      ...result,
      id: 1,
      query: "older",
      groups: [],
    });
    vi.mocked(leads.searchLeads).mockReturnValueOnce(
      new Promise((resolve) => {
        finish = resolve;
      }),
    );
    render(<LeadWorkspace />);
    await userEvent.type(screen.getByLabelText("产品或服务"), "flask");
    await userEvent.click(screen.getByRole("button", { name: "生成搜索语句" }));
    await userEvent.click(
      await screen.findByRole("button", { name: "搜索公开企业" }),
    );
    await userEvent.click(await screen.findByRole("button", { name: /older/ }));
    expect(await screen.findByText("搜索结果 · 0 个网站")).toBeVisible();
    finish(result);
    // The finished search ends the running state; the opened snapshot stays on screen.
    expect(
      await screen.findByRole("button", { name: "搜索公开企业" }),
    ).toBeEnabled();
    expect(screen.getByText("搜索结果 · 0 个网站")).toBeVisible();
  });

  it("offers to cancel a search still running from an earlier visit", async () => {
    vi.mocked(search.getSearchStatus)
      .mockResolvedValueOnce({ ...ready, testRunning: true })
      .mockResolvedValue(ready);
    render(<LeadWorkspace />);
    await userEvent.click(
      await screen.findByRole("button", { name: "取消那次搜索" }),
    );
    expect(search.cancelSearchTest).toHaveBeenCalled();
    expect(screen.queryByText(/之前发起的一次搜索/)).not.toBeInTheDocument();
  });

  it("keeps directory sites unsavable and result badges in sync with the pool", async () => {
    vi.mocked(leads.searchLeads).mockResolvedValue({
      ...result,
      groups: [
        {
          ...result.groups[0],
          pool: { candidateId: 9, status: "saved", name: "Alpha Trading GmbH" },
        },
        {
          domain: "linkedin.com",
          results: [
            {
              title: "Acme",
              url: "https://linkedin.com/company/acme",
              description: "",
            },
          ],
          customerMatches: [],
          pool: null,
          directory: true,
          suggestedName: "Acme",
        },
      ],
    });
    vi.mocked(leads.listLeadCandidates).mockResolvedValue([candidate]);
    render(<LeadWorkspace />);
    await userEvent.type(screen.getByLabelText("产品或服务"), "flask");
    await userEvent.click(screen.getByRole("button", { name: "生成搜索语句" }));
    await userEvent.click(
      await screen.findByRole("button", { name: "搜索公开企业" }),
    );
    expect(await screen.findByText(/平台或目录网站/)).toBeVisible();
    expect(screen.getByText("已在线索池")).toBeVisible();
    // Ignoring from the pool updates the open result card.
    const ignore = screen.getAllByRole("button", { name: "忽略" });
    await userEvent.click(ignore[ignore.length - 1]);
    expect(await screen.findByText("已忽略")).toBeVisible();
    expect(
      screen.getAllByRole("button", { name: /保存到线索池/ }),
    ).toHaveLength(1);
  });
  it("filters by pending verification and closes the panel when a lead is ignored", async () => {
    vi.mocked(leads.listLeadCandidates).mockResolvedValue([candidate]);
    vi.mocked(leads.listLeadReviews).mockResolvedValue([
      {
        candidateId: 9,
        evaluationError: null,
        review: null,
        brief: null,
        link: null,
        evaluation: {
          profile: result.criteria,
          evaluatedAt: "2026-11-30T04:00:00Z",
          stale: false,
          assessment: {
            ruleVersion: "lead-rules-v1",
            matchScore: 50,
            evidenceScore: 50,
            grade: "b",
            conflicts: [],
            nextSteps: [],
            findings: [
              {
                dimension: "market",
                label: "目标市场",
                weight: 25,
                status: "unknown",
                explanation: "",
                citations: [],
              },
            ],
          },
        },
      },
    ]);
    render(<LeadWorkspace />);
    expect(await screen.findByText(/规则：B 级/)).toBeVisible();
    await chooseSelectOption("评估分级", "有待核实项");
    expect(screen.getByText(/alpha-trading\.de · 0 条人工来源/)).toBeVisible();
    await chooseSelectOption("评估分级", "A 级");
    expect(screen.queryByText(/alpha-trading\.de · 0 条人工来源/)).toBeNull();
    await chooseSelectOption("评估分级", "全部");

    await userEvent.click(
      screen.getByRole("button", { name: "评估与转为客户" }),
    );
    expect(await screen.findByLabelText("调整理由")).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "忽略" }));
    await userEvent.click(screen.getByRole("button", { name: /已忽略/ }));
    expect(screen.queryByLabelText("调整理由")).toBeNull();
  });

  it("counts the user's own sources apart and shows a change at once", async () => {
    vi.mocked(leads.listLeadCandidates).mockResolvedValue([candidate]);
    const source = {
      title: "名片",
      url: "",
      description: "Importer",
      retrievedAt: "2026-11-29",
      query: "",
      manual: true,
    };
    vi.mocked(leads.addLeadSource).mockResolvedValue({
      candidate: { ...candidate, manualSources: [source] },
      review: {
        candidateId: 9,
        evaluationError: null,
        evaluation: null,
        review: null,
        brief: null,
        link: null,
      },
    });
    render(<LeadWorkspace />);
    expect(
      await screen.findByText(/alpha-trading\.de · 0 条人工来源 · 更新于/),
    ).toBeVisible();
    await userEvent.click(
      screen.getByRole("button", { name: "评估与转为客户" }),
    );
    await userEvent.click(
      screen.getByText("补充一条来源", { selector: "summary" }),
    );
    await userEvent.type(screen.getByLabelText("来源名称"), "名片");
    await userEvent.type(screen.getByLabelText("原文摘录"), "Importer");
    await userEvent.type(screen.getByLabelText("看到的日期"), "2026-11-29");
    await userEvent.click(screen.getByRole("button", { name: "保存补充来源" }));
    expect(await screen.findByText(/· 1 条人工来源 · 更新于/)).toBeVisible();
  });
});

it("protects drafts before collapsing, switching pool tabs or ignoring the edited lead", async () => {
  const user = userEvent.setup();
  vi.mocked(leads.listLeadCandidates).mockResolvedValue([candidate]);
  render(
    <UnsavedChangesProvider>
      <LeadWorkspace />
    </UnsavedChangesProvider>,
  );
  await user.click(
    await screen.findByRole("button", { name: "评估与转为客户" }),
  );
  await user.type(screen.getByLabelText("人工备注"), "保留这条线索");
  for (const name of ["收起评估", "已忽略（0）", "忽略"]) {
    await user.click(screen.getByRole("button", { name }));
    expect(screen.getByRole("dialog")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "继续编辑" }));
    expect(screen.getByLabelText("人工备注")).toHaveValue("保留这条线索");
  }
  expect(leads.setLeadCandidateStatus).not.toHaveBeenCalled();
  await user.click(screen.getByRole("button", { name: "收起评估" }));
  await user.click(screen.getByRole("button", { name: "放弃并离开" }));
  expect(screen.queryByLabelText("人工备注")).not.toBeInTheDocument();
});

it("locks lead input and prevents repeated ignore or collapse while status is being written", async () => {
  const user = userEvent.setup();
  let reject!: (reason: string) => void;
  vi.mocked(leads.listLeadCandidates).mockResolvedValue([candidate]);
  vi.mocked(leads.setLeadCandidateStatus).mockReturnValueOnce(
    new Promise((_, fail) => {
      reject = fail;
    }),
  );
  render(
    <UnsavedChangesProvider>
      <LeadWorkspace />
    </UnsavedChangesProvider>,
  );
  await user.click(
    await screen.findByRole("button", { name: "评估与转为客户" }),
  );
  await user.click(screen.getByRole("button", { name: "忽略" }));
  expect(screen.getByLabelText("人工备注")).toBeDisabled();
  await user.click(screen.getByRole("button", { name: "忽略" }));
  await user.click(screen.getByRole("button", { name: "收起评估" }));
  await user.click(screen.getByRole("button", { name: "已忽略（0）" }));
  expect(leads.setLeadCandidateStatus).toHaveBeenCalledOnce();
  expect(screen.getByLabelText("人工备注")).toBeInTheDocument();
  await act(async () => reject("状态保存失败"));
  expect(await screen.findByRole("alert")).toHaveTextContent("状态保存失败");
  expect(screen.getByLabelText("人工备注")).toBeEnabled();
  await user.type(screen.getByLabelText("人工备注"), "失败后继续复核");
  await user.click(screen.getByRole("button", { name: "收起评估" }));
  expect(screen.getByRole("dialog")).toBeVisible();
});

function profileReview(
  id: number,
  profile: leads.LeadCriteria,
  stale = false,
): leads.LeadReview {
  return {
    candidateId: id,
    evaluationError: null,
    review: null,
    brief: null,
    link: null,
    evaluation: {
      profile,
      stale,
      evaluatedAt: "2026-12-05T00:00:00Z",
      assessment: {
        ruleVersion: "lead-rules-v1",
        matchScore: 50,
        evidenceScore: 50,
        grade: "b",
        findings: [],
        conflicts: [],
        nextSteps: [],
      },
    },
  };
}

it("combines evaluation or retained search targets without guessing unknown profiles", async () => {
  const user = userEvent.setup();
  const names = [
    "alpha-trading.de",
    "beta.co.uk",
    "gamma.de",
    "unknown.example",
    "any.example",
    "searched.example",
  ];
  vi.mocked(leads.getLeadCountries).mockResolvedValue([
    ["DE", "Germany"],
    ["GB", "United Kingdom"],
  ]);
  vi.mocked(leads.listLeadCandidates).mockResolvedValue(
    names.map((domain, index) => ({
      ...candidate,
      id: index + 1,
      domain,
      name: domain,
      searchProfile:
        index === 0
          ? {
              product: "other product",
              country: "GB",
              buyerType: "retailer",
              exclusions: [],
            }
          : index === 5
            ? {
                product: "vacuum flask",
                country: "DE",
                buyerType: "manufacturer",
                exclusions: [],
              }
            : null,
    })),
  );
  vi.mocked(leads.listLeadReviews).mockResolvedValue([
    profileReview(1, {
      product: "vacuum flask",
      country: "DE",
      buyerType: "importer",
      exclusions: [],
    }),
    profileReview(
      2,
      {
        product: "vacuum flask",
        country: "GB",
        buyerType: "importer",
        exclusions: [],
      },
      true,
    ),
    profileReview(3, {
      product: "lunch box",
      country: "DE",
      buyerType: "distributor",
      exclusions: [],
    }),
    profileReview(5, {
      product: "vacuum flask",
      country: "",
      buyerType: "any",
      exclusions: [],
    }),
  ]);
  render(<LeadWorkspace />);
  const row = (domain: string) =>
    screen.queryByText(
      new RegExp(`^${domain.replace(/\./g, "\\.")} · 0 条人工来源`),
    );
  expect(
    await screen.findByText(/^unknown\.example · 0 条人工来源/),
  ).toBeVisible();
  await user.type(screen.getByLabelText("按目标产品筛选"), " VACUUM ");
  expect(row("alpha-trading.de")).toBeVisible();
  expect(row("searched.example")).toBeVisible(); // A retained search target works without an evaluation.
  expect(row("beta.co.uk")).toBeVisible(); // An expired evaluation still records its original target.
  expect(row("gamma.de")).toBeNull();
  expect(row("unknown.example")).toBeNull();
  await chooseSelectOption("按目标国家筛选", "Germany（DE）");
  expect(row("alpha-trading.de")).toBeVisible();
  expect(row("beta.co.uk")).toBeNull();
  await chooseSelectOption("按目标买家类型筛选", "分销商");
  expect(screen.getByText("没有符合检索条件的线索。")).toBeVisible();
  await chooseSelectOption("按目标买家类型筛选", "全部目标买家类型");
  await chooseSelectOption("按目标国家筛选", "不限国家的画像");
  expect(row("any.example")).toBeVisible();
  expect(row("unknown.example")).toBeNull(); // Unknown is different from explicitly unconstrained.
  await chooseSelectOption("按目标国家筛选", "全部目标国家");
  await user.clear(screen.getByLabelText("按目标产品筛选"));
  await chooseSelectOption("按目标买家类型筛选", "不限");
  expect(row("any.example")).toBeVisible();
  expect(row("alpha-trading.de")).toBeNull();
  await chooseSelectOption("按目标买家类型筛选", "全部目标买家类型");
  expect(row("unknown.example")).toBeVisible();
  await chooseSelectOption("按目标买家类型筛选", "生产商");
  expect(row("searched.example")).toBeVisible();
  expect(row("alpha-trading.de")).toBeNull();
  expect(leads.searchLeads).not.toHaveBeenCalled();
  expect(getAiStatus).not.toHaveBeenCalled();
});

it("keeps a draft visible when target filters exclude it, then applies filters after guarded collapse", async () => {
  const user = userEvent.setup();
  vi.mocked(leads.getLeadCountries).mockResolvedValue([
    ["DE", "Germany"],
    ["GB", "United Kingdom"],
  ]);
  vi.mocked(leads.listLeadCandidates).mockResolvedValue([candidate]);
  vi.mocked(leads.listLeadReviews).mockResolvedValue([
    profileReview(candidate.id, {
      product: "vacuum flask",
      country: "DE",
      buyerType: "importer",
      exclusions: [],
    }),
  ]);
  render(
    <UnsavedChangesProvider>
      <LeadWorkspace />
    </UnsavedChangesProvider>,
  );
  await user.click(
    await screen.findByRole("button", { name: "评估与转为客户" }),
  );
  await user.type(screen.getByLabelText("人工备注"), "不要丢失");
  await chooseSelectOption("按目标国家筛选", "United Kingdom（GB）");
  expect(screen.getByLabelText("人工备注")).toHaveValue("不要丢失");
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "收起评估" }));
  expect(screen.getByRole("dialog")).toBeVisible();
  await user.click(screen.getByRole("button", { name: "放弃并离开" }));
  expect(screen.getByText("没有符合检索条件的线索。")).toBeVisible();
  expect(screen.queryByLabelText("人工备注")).not.toBeInTheDocument();
});

it("does not replace an unreadable evaluation with a different search target and can retry without losing filters", async () => {
  const user = userEvent.setup();
  vi.mocked(leads.getLeadCountries).mockResolvedValue([
    ["DE", "Germany"],
    ["GB", "United Kingdom"],
  ]);
  vi.mocked(leads.listLeadCandidates).mockResolvedValue([
    {
      ...candidate,
      searchProfile: {
        product: "vacuum flask",
        country: "GB",
        buyerType: "importer",
        exclusions: [],
      },
    },
  ]);
  vi.mocked(leads.listLeadReviews)
    .mockRejectedValueOnce("评估读取失败")
    .mockResolvedValueOnce([
      {
        ...profileReview(candidate.id, {
          product: "vacuum flask",
          country: "DE",
          buyerType: "importer",
          exclusions: [],
        }),
        review: {
          priority: "high",
          reason: "保存的复核理由",
          note: "不能清空的原备注",
          updatedAt: "2026-12-05T00:00:00Z",
        },
      },
    ]);
  render(<LeadWorkspace />);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "评估状态尚未确认",
  );
  const expand = screen.getByRole("button", { name: "评估与转为客户" });
  expect(expand).toBeDisabled();
  await user.click(expand);
  expect(screen.queryByLabelText("人工备注")).not.toBeInTheDocument();
  await chooseSelectOption("按目标国家筛选", "United Kingdom（GB）");
  expect(
    screen.queryByText(/^alpha-trading\.de · 0 条人工来源/),
  ).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "重试读取线索与评估" }));
  await waitFor(() =>
    expect(screen.queryByRole("alert")).not.toBeInTheDocument(),
  );
  expect(
    screen.getByRole("combobox", { name: "按目标国家筛选" }),
  ).toHaveTextContent("United Kingdom（GB）");
  expect(
    screen.queryByText(/^alpha-trading\.de · 0 条人工来源/),
  ).not.toBeInTheDocument();
  await chooseSelectOption("按目标国家筛选", "Germany（DE）");
  expect(
    await screen.findByText(/^alpha-trading\.de · 0 条人工来源/),
  ).toBeVisible();
  await user.click(screen.getByRole("button", { name: "评估与转为客户" }));
  expect(screen.getByLabelText("人工备注")).toHaveValue("不能清空的原备注");
  expect(screen.getByLabelText("调整理由")).toHaveValue("保存的复核理由");
  expect(
    within(screen.getByRole("group", { name: "人工复核" })).getByRole(
      "combobox",
      { name: "人工优先级" },
    ),
  ).toHaveTextContent("优先跟进");
  await user.click(screen.getByRole("button", { name: "收起评估" }));
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
});

it("keeps an unreadable saved assessment distinct from never evaluated and preserves manual review", async () => {
  const user = userEvent.setup();
  vi.mocked(leads.getLeadCountries).mockResolvedValue([
    ["DE", "Germany"],
    ["GB", "United Kingdom"],
  ]);
  vi.mocked(leads.listLeadCandidates).mockResolvedValue([
    {
      ...candidate,
      searchProfile: {
        product: "vacuum flask",
        country: "GB",
        buyerType: "importer",
        exclusions: [],
      },
    },
  ]);
  vi.mocked(leads.listLeadReviews).mockResolvedValue([
    {
      candidateId: candidate.id,
      evaluation: null,
      evaluationError: "已有评估记录无法读取；请重新确认画像。",
      brief: null,
      link: null,
      review: {
        priority: "high",
        reason: "保存的理由",
        note: "保留原备注",
        updatedAt: "2026-12-05T00:00:00Z",
      },
    },
  ]);
  render(
    <UnsavedChangesProvider>
      <LeadWorkspace />
    </UnsavedChangesProvider>,
  );
  expect(await screen.findByText(/有 1 条已有评估无法读取/)).toBeVisible();
  await chooseSelectOption("按目标国家筛选", "United Kingdom（GB）");
  expect(
    screen.queryByText(/^alpha-trading\.de · 0 条人工来源/),
  ).not.toBeInTheDocument();
  expect(screen.getByText(/有 1 条已有评估无法读取/)).toBeVisible();
  await chooseSelectOption("按目标国家筛选", "全部目标国家");
  await chooseSelectOption("评估分级", "未评估");
  expect(
    screen.queryByText(/^alpha-trading\.de · 0 条人工来源/),
  ).not.toBeInTheDocument();
  await chooseSelectOption("评估分级", "有待核实项");
  expect(
    await screen.findByText(/^alpha-trading\.de · 0 条人工来源/),
  ).toBeVisible();
  await user.click(screen.getByRole("button", { name: "评估与转为客户" }));
  expect(
    within(screen.getByRole("group", { name: "目标客户画像" })).getByLabelText(
      "产品或服务",
    ),
  ).toHaveValue("");
  expect(leads.getLeadDefaultProfile).not.toHaveBeenCalled();
  expect(screen.getByLabelText("人工备注")).toHaveValue("保留原备注");
  expect(screen.getByLabelText("调整理由")).toHaveValue("保存的理由");
  await user.click(screen.getByRole("button", { name: "收起评估" }));
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
});
