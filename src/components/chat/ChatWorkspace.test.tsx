// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import "@/test/select";
import {
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { getAiStatus, listAiModels, type AiStatus } from "@/lib/ai";
import {
  chatReplyRunning,
  createChatSession,
  deleteChatSession,
  listChatMessages,
  listChatSessions,
  regenerateChatReply,
  renameChatSession,
  sendChatMessage,
  setChatSessionModel,
  stopChatReply,
  type ChatMessage,
  type ChatSession,
  type SendResult,
} from "@/lib/chat";
import { ChatWorkspace } from "./ChatWorkspace";

vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({
  writeText: vi.fn().mockResolvedValue(undefined),
}));
vi.mock("@/lib/ai", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/ai")>();
  return { ...actual, getAiStatus: vi.fn(), listAiModels: vi.fn() };
});
vi.mock("@/lib/chat", () => ({
  chatReplyRunning: vi.fn(),
  createChatSession: vi.fn(),
  deleteChatSession: vi.fn(),
  listChatMessages: vi.fn(),
  listChatSessions: vi.fn(),
  regenerateChatReply: vi.fn(),
  renameChatSession: vi.fn(),
  sendChatMessage: vi.fn(),
  setChatSessionModel: vi.fn(),
  stopChatReply: vi.fn(),
}));

const status = (enabled: boolean, ...stored: string[]): AiStatus => ({
  settings: { enabled, provider: "deepseek", model: "deepseek-chat" },
  credentials: (["deepseek", "openai", "anthropic"] as const).map(
    (provider) => ({
      provider,
      stored: stored.includes(provider),
      error: null,
    }),
  ),
  settingsError: null,
  testRunning: false,
});

const session: ChatSession = {
  id: 1,
  title: "邮件改写",
  provider: "deepseek",
  model: "deepseek-chat",
  createdAt: "2026-12-07T01:00:00Z",
  updatedAt: "2026-12-07T01:00:00Z",
};
const user = (id: number, content: string): ChatMessage => ({
  id,
  sessionId: 1,
  role: "user",
  content,
  status: "complete",
  provider: null,
  model: null,
  reportedModel: null,
  inputTokens: null,
  outputTokens: null,
  createdAt: "2026-12-07T01:00:00Z",
});
const answer = (
  id: number,
  content: string,
  extra: Partial<ChatMessage> = {},
): ChatMessage => ({
  ...user(id, content),
  role: "assistant",
  provider: "openai",
  model: "gpt-5",
  inputTokens: 12,
  outputTokens: null,
  ...extra,
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const openSettings = vi.fn();
const renderChat = () =>
  render(<ChatWorkspace active onOpenSettings={openSettings} />);

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(getAiStatus).mockResolvedValue(status(true, "deepseek", "openai"));
  vi.mocked(listAiModels).mockResolvedValue([
    { id: "deepseek-chat", label: "deepseek-chat" },
    { id: "deepseek-reasoner", label: "deepseek-reasoner" },
  ]);
  vi.mocked(listChatSessions).mockResolvedValue([session]);
  vi.mocked(listChatMessages).mockResolvedValue([]);
  vi.mocked(chatReplyRunning).mockResolvedValue(false);
  vi.mocked(stopChatReply).mockResolvedValue(true);
});
afterEach(cleanup);

describe("ChatWorkspace", () => {
  it("shows a settings guide and sends nothing while AI is off", async () => {
    vi.mocked(getAiStatus).mockResolvedValue(status(false, "deepseek"));
    renderChat();
    expect(await screen.findByText("还不能开始对话")).toBeInTheDocument();
    expect(screen.getByText(/AI 服务未启用/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "前往设置" }));
    expect(openSettings).toHaveBeenCalled();
    expect(listChatSessions).not.toHaveBeenCalled();
    expect(listAiModels).not.toHaveBeenCalled();
  });

  it("asks for a key when AI is on but no vendor is configured", async () => {
    vi.mocked(getAiStatus).mockResolvedValue(status(true));
    renderChat();
    expect(
      await screen.findByText(/还没有保存任何模型服务的 API Key/),
    ).toBeInTheDocument();
    expect(listAiModels).not.toHaveBeenCalled();
  });

  it("shows each reply's vendor, model and token usage, unknown when missing", async () => {
    vi.mocked(listChatMessages).mockResolvedValue([
      user(1, "hi"),
      answer(2, "hello", { status: "interrupted" }),
    ]);
    renderChat();
    const reply = await screen.findByRole("article", { name: "模型回复" });
    expect(within(reply).getByText(/ChatGPT（OpenAI） · gpt-5/)).toBeVisible();
    expect(within(reply).getByText("输入 12 · 输出 未知 tokens")).toBeVisible();
    expect(within(reply).getByText("已中断")).toBeVisible();
    // Unconfigured vendors cannot be picked.
    await userEvent.click(screen.getByRole("combobox", { name: "模型服务" }));
    expect(
      await screen.findByRole("option", {
        name: "Claude（Anthropic）（未配置）",
      }),
    ).toHaveAttribute("data-disabled");
  });

  it("streams a reply, stops with Escape and reloads the stored messages", async () => {
    const pending = deferred<SendResult>();
    let push: (text: string) => void = () => undefined;
    vi.mocked(sendChatMessage).mockImplementation((_id, _c, _m, onText) => {
      push = onText;
      return pending.promise;
    });
    renderChat();
    const input = await screen.findByRole("textbox", { name: "消息" });
    await userEvent.type(input, "第一行{Shift>}{Enter}{/Shift}第二行");
    expect(input).toHaveValue("第一行\n第二行");
    await userEvent.type(input, "{Enter}");
    expect(sendChatMessage).toHaveBeenCalledWith(
      1,
      "第一行\n第二行",
      { provider: "deepseek", model: "deepseek-chat" },
      expect.any(Function),
    );
    expect(input).toHaveValue("");
    push("Hel");
    push("lo");
    expect(await screen.findByText("Hello")).toBeVisible();
    await userEvent.keyboard("{Escape}");
    expect(stopChatReply).toHaveBeenCalled();

    vi.mocked(listChatMessages).mockResolvedValue([
      user(1, "第一行\n第二行"),
      answer(2, "Hello", { status: "interrupted" }),
    ]);
    pending.resolve({ message: null, error: "已停止生成。" });
    expect(await screen.findByText("已中断")).toBeVisible();
    expect(screen.getByRole("alert")).toHaveTextContent("已停止生成。");
  });

  it("keeps the draft when nothing was stored and retries a failed reply", async () => {
    vi.mocked(sendChatMessage).mockRejectedValueOnce(
      "AI 服务未启用，未发送任何请求。",
    );
    renderChat();
    const input = await screen.findByRole("textbox", { name: "消息" });
    await userEvent.type(input, "hello{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent("未启用");
    expect(input).toHaveValue("hello");
    // Nothing was stored, so there is nothing to retry.
    expect(
      screen.queryByRole("button", { name: /重试|重新生成/ }),
    ).not.toBeInTheDocument();

    // Stored, but the vendor failed: the message stays and can be retried.
    vi.mocked(sendChatMessage).mockResolvedValueOnce({
      message: null,
      error: "凭据无效或已过期，请更换 API Key（HTTP 401）。",
    });
    vi.mocked(listChatMessages).mockResolvedValue([user(1, "hello")]);
    await userEvent.click(screen.getByRole("button", { name: "发送" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("凭据无效");
    expect(input).toHaveValue("");
    vi.mocked(regenerateChatReply).mockResolvedValueOnce({
      message: answer(2, "ok"),
      error: null,
    });
    vi.mocked(listChatMessages).mockResolvedValue([
      user(1, "hello"),
      answer(2, "ok"),
    ]);
    await userEvent.click(screen.getByRole("button", { name: "重试" }));
    expect(regenerateChatReply).toHaveBeenCalledWith(
      1,
      { provider: "deepseek", model: "deepseek-chat" },
      expect.any(Function),
    );
    expect(await screen.findByText("ok")).toBeVisible();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("switches the model for later messages", async () => {
    vi.mocked(setChatSessionModel).mockResolvedValue({
      ...session,
      model: "deepseek-reasoner",
    });
    renderChat();
    await userEvent.click(
      await screen.findByRole("combobox", { name: "模型" }),
    );
    await userEvent.click(
      await screen.findByRole("option", { name: "deepseek-reasoner" }),
    );
    expect(setChatSessionModel).toHaveBeenCalledWith(1, {
      provider: "deepseek",
      model: "deepseek-reasoner",
    });
    expect(screen.getByRole("combobox", { name: "模型" })).toHaveTextContent(
      "deepseek-reasoner",
    );
  });

  it("creates, renames and deletes sessions after confirmation", async () => {
    vi.mocked(createChatSession).mockResolvedValue({
      ...session,
      id: 2,
      title: "新对话",
    });
    vi.mocked(renameChatSession).mockResolvedValue({
      ...session,
      title: "术语解释",
    });
    renderChat();
    await userEvent.click(
      await screen.findByRole("button", { name: "新建对话" }),
    );
    expect(createChatSession).toHaveBeenCalledWith({
      provider: "deepseek",
      model: "deepseek-chat",
    });
    expect(
      await screen.findByRole("heading", { name: "新对话" }),
    ).toBeVisible();

    await userEvent.click(
      screen.getByRole("button", { name: "重命名「邮件改写」" }),
    );
    const name = screen.getByRole("textbox", { name: "会话名称" });
    await userEvent.clear(name);
    await userEvent.type(name, "术语解释{Enter}");
    expect(renameChatSession).toHaveBeenCalledWith(1, "术语解释");

    await userEvent.click(
      await screen.findByRole("button", { name: "删除「术语解释」" }),
    );
    const confirm = screen.getByRole("group", { name: "删除「术语解释」" });
    expect(within(confirm).getByRole("button", { name: "保留" })).toHaveFocus();
    await userEvent.click(
      within(confirm).getByRole("button", { name: "保留" }),
    );
    expect(
      screen.getByRole("button", { name: "删除「术语解释」" }),
    ).toHaveFocus();
    await userEvent.click(
      screen.getByRole("button", { name: "删除「术语解释」" }),
    );
    vi.mocked(listChatSessions).mockResolvedValue([]);
    await userEvent.click(screen.getByRole("button", { name: "删除" }));
    expect(deleteChatSession).toHaveBeenCalledWith(1);
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "新建对话" })).toHaveFocus(),
    );
    await waitFor(() =>
      expect(
        screen.queryByRole("button", { name: /术语解释/ }),
      ).not.toBeInTheDocument(),
    );
  });

  it("offers to stop a reply still running from before a remount", async () => {
    vi.mocked(chatReplyRunning).mockResolvedValue(true);
    renderChat();
    expect(await screen.findByText(/之前的一条回复仍在后台生成/)).toBeVisible();
    const input = screen.getByRole("textbox", { name: "消息" });
    await userEvent.type(input, "hi{Enter}");
    expect(sendChatMessage).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "停止" }));
    expect(stopChatReply).toHaveBeenCalled();
    await waitFor(() =>
      expect(
        screen.queryByText(/之前的一条回复仍在后台生成/),
      ).not.toBeInTheDocument(),
    );
  });
});
