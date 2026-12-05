// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as conversation from "@/lib/conversation";
import { cancelAiTest, getAiStatus, type AiStatus } from "@/lib/ai";
import type { BusinessSnapshot } from "@/lib/business";
import { chooseSelectOption } from "@/test/select";
import { ConversationWorkspace } from "./ConversationWorkspace";

vi.mock("@/lib/conversation", async (original) => ({
  ...(await original<typeof import("@/lib/conversation")>()),
  analyzeConversation: vi.fn(),
}));
vi.mock("@/lib/ai", async (original) => ({
  ...(await original<typeof import("@/lib/ai")>()),
  getAiStatus: vi.fn(),
  cancelAiTest: vi.fn(),
}));

const status: AiStatus = {
  settings: { enabled: true, provider: "deepseek", model: "synthetic-model" },
  credentials: [
    { provider: "deepseek", stored: true, error: null },
    { provider: "openai", stored: false, error: null },
    { provider: "anthropic", stored: false, error: null },
  ],
  settingsError: null,
  testRunning: false,
};

const snapshot = {
  customers: [
    {
      id: 1,
      name: "Anna",
      company: "Alpha GmbH",
      email: "anna@alpha.example",
      phone: "",
      country: "Germany",
      source: "展会",
      notes: "",
      createdAt: "2026-11-01T00:00:00Z",
      updatedAt: "2026-11-01T00:00:00Z",
    },
  ],
  inquiries: [
    {
      id: 7,
      customerId: 1,
      receivedOn: "2026-11-02",
      content: "Need 500 flasks",
      source: "邮件",
      country: "Germany",
      products: ["flask"],
      stage: "new",
      createdAt: "2026-11-02T00:00:00Z",
      updatedAt: "2026-11-02T00:00:00Z",
    },
  ],
  quotes: [],
  samples: [],
  tasks: [],
} as unknown as BusinessSnapshot;

const DIALOGUE = "Buyer: we need 500 pcs vacuum flask";

beforeEach(() => {
  conversation.rememberConversation(conversation.emptyConversation());
  vi.mocked(getAiStatus).mockResolvedValue(status);
  vi.mocked(cancelAiTest).mockResolvedValue(true);
  vi.mocked(conversation.analyzeConversation).mockResolvedValue({
    body: "对话分析（模型辅助）\n核心诉求：\n- 采购保温杯【原文：「500 pcs vacuum flask」】",
    generation: {
      provider: "deepseek",
      model: "synthetic-model",
      reportedModel: null,
      endpoint: "https://api.deepseek.com",
      generatedAt: "2026-12-05T00:00:00Z",
      inputTokens: 50,
      outputTokens: 30,
    },
  });
});
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe("ConversationWorkspace", { timeout: 15_000 }, () => {
  it("sends only the reviewed conversation and keeps the edited analysis in memory", async () => {
    const view = render(<ConversationWorkspace snapshot={snapshot} />);
    const review = screen.getByRole("button", { name: "查看模型与发送范围" });
    expect(review).toBeDisabled();
    await userEvent.type(screen.getByLabelText("对话"), DIALOGUE);
    await chooseSelectOption("关联客户（可选）", "Alpha GmbH（Anna）");
    await chooseSelectOption("关联询盘（可选）", "2026-11-02 · flask");
    await userEvent.click(review);
    // Shown in the send review and beside the analysis.
    expect(
      await screen.findAllByText(DIALOGUE, { selector: "p" }),
    ).toHaveLength(2);
    // The inquiry is not part of what is sent until ticked; the customer never is.
    expect(screen.queryByText("Need 500 flasks")).toBeNull();
    expect(screen.getByText(/不发送客户姓名、公司或联系方式/)).toBeVisible();
    await userEvent.click(
      screen.getByRole("checkbox", { name: /同时发送这条询盘的内容/ }),
    );
    // Changing what is sent asks for a new review.
    await userEvent.click(
      screen.getByRole("button", { name: "查看模型与发送范围" }),
    );
    expect(await screen.findByText("Need 500 flasks")).toBeVisible();
    expect(conversation.analyzeConversation).not.toHaveBeenCalled();
    await userEvent.click(
      screen.getByRole("button", { name: "发送对话并生成分析预览" }),
    );
    expect(conversation.analyzeConversation).toHaveBeenCalledWith({
      dialogue: DIALOGUE,
      background: "",
      customerId: 1,
      inquiryId: 7,
      includeInquiry: true,
      expectedSettings: status.settings,
    });
    await userEvent.click(
      await screen.findByRole("button", { name: "采用为分析确认稿" }),
    );
    const analysis = screen.getByLabelText("确认稿（可编辑）");
    expect(analysis).toHaveValue(
      "对话分析（模型辅助）\n核心诉求：\n- 采购保温杯【原文：「500 pcs vacuum flask」】",
    );
    await userEvent.type(analysis, "\n人工补充");

    // Leaving the page and coming back keeps everything; nothing is written to disk.
    view.unmount();
    render(<ConversationWorkspace snapshot={snapshot} />);
    expect(screen.getByLabelText("对话")).toHaveValue(DIALOGUE);
    expect(
      screen.getByLabelText<HTMLTextAreaElement>("确认稿（可编辑）").value,
    ).toContain("人工补充");
    await userEvent.click(screen.getByRole("button", { name: "清除本次内容" }));
    expect(screen.getByRole("button", { name: "保留" })).toHaveFocus();
    await userEvent.click(screen.getByRole("button", { name: "保留" }));
    expect(screen.getByRole("button", { name: "清除本次内容" })).toHaveFocus();
    // A different conversation makes the adopted analysis stale.
    await userEvent.type(screen.getByLabelText("对话"), "!");
    expect(screen.getByText(/根据之前的对话或关联客户生成/)).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "清除本次内容" }));
    await userEvent.click(screen.getByRole("button", { name: "清除" }));
    expect(screen.getByLabelText("对话")).toHaveFocus();
    expect(screen.getByLabelText("对话")).toHaveValue("");
    expect(screen.getByLabelText("确认稿（可编辑）")).toHaveValue("");
  });

  it("drops links to a deleted customer and re-reviews an edited inquiry", async () => {
    conversation.rememberConversation({
      ...conversation.emptyConversation(),
      dialogue: DIALOGUE,
      customerId: 9,
      inquiryId: 12,
      includeInquiry: true,
    });
    const view = render(<ConversationWorkspace snapshot={snapshot} />);
    await vi.waitFor(() =>
      expect(conversation.rememberedConversation().customerId).toBeNull(),
    );
    expect(conversation.rememberedConversation().inquiryId).toBeNull();
    await chooseSelectOption("关联客户（可选）", "Alpha GmbH（Anna）");
    await chooseSelectOption("关联询盘（可选）", "2026-11-02 · flask");
    await userEvent.click(
      screen.getByRole("checkbox", { name: /同时发送这条询盘的内容/ }),
    );
    await userEvent.click(
      screen.getByRole("button", { name: "查看模型与发送范围" }),
    );
    expect(
      await screen.findByRole("button", { name: "发送对话并生成分析预览" }),
    ).toBeVisible();
    const edited = {
      ...snapshot,
      inquiries: [{ ...snapshot.inquiries[0], content: "Need 800 flasks" }],
    } as BusinessSnapshot;
    view.rerender(<ConversationWorkspace snapshot={edited} />);
    expect(
      screen.queryByRole("button", { name: "发送对话并生成分析预览" }),
    ).toBeNull();
  });

  it("refuses over-long input instead of cutting it and keeps input on failure", async () => {
    render(<ConversationWorkspace snapshot={snapshot} />);
    fireEvent.change(screen.getByLabelText("对话"), {
      target: { value: "字".repeat(conversation.MAX_DIALOGUE_CHARS + 1) },
    });
    expect(screen.getByText(/不会自动截断/)).toBeVisible();
    fireEvent.change(screen.getByLabelText("对话"), {
      target: { value: "a\u000Bb" },
    });
    expect(screen.getByText(/控制字符/)).toBeVisible();
    expect(
      screen.getByRole("button", { name: "查看模型与发送范围" }),
    ).toBeDisabled();

    fireEvent.change(screen.getByLabelText("对话"), {
      target: { value: DIALOGUE },
    });
    vi.mocked(conversation.analyzeConversation).mockRejectedValueOnce(
      "模型引用的「x」不是对话原文，已拒绝整个结果；对话未更改。",
    );
    await userEvent.click(
      screen.getByRole("button", { name: "查看模型与发送范围" }),
    );
    await userEvent.click(
      await screen.findByRole("button", { name: "发送对话并生成分析预览" }),
    );
    expect(await screen.findByText(/不是对话原文/)).toBeVisible();
    expect(screen.getByLabelText("对话")).toHaveValue(DIALOGUE);
  });
});
