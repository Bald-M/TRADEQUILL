// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  cancelAiTest,
  clearAiCredential,
  getAiStatus,
  listAiModels,
  saveAiSettings,
  setAiCredential,
  testAiConnection,
  type AiProvider,
  type AiStatus,
} from "@/lib/ai";
import { AiSettingsCard } from "./AiSettingsCard";

vi.mock("@/lib/ai", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/ai")>();
  return {
    ...actual,
    getAiStatus: vi.fn(),
    listAiModels: vi.fn(),
    saveAiSettings: vi.fn(),
    setAiCredential: vi.fn(),
    clearAiCredential: vi.fn(),
    testAiConnection: vi.fn(),
    cancelAiTest: vi.fn(),
  };
});

const keys = (...stored: AiProvider[]): AiStatus["credentials"] =>
  (["deepseek", "openai", "anthropic"] as const).map((provider) => ({
    provider,
    stored: stored.includes(provider),
    error: null,
  }));

const disabled: AiStatus = {
  settings: {
    enabled: false,
    provider: "anthropic",
    model: "claude-opus-5-5",
  },
  credentials: keys(),
  settingsError: null,
  testRunning: false,
};
const ready: AiStatus = {
  ...disabled,
  settings: { ...disabled.settings, enabled: true },
  credentials: keys("anthropic"),
};
const claudeModels = [
  { id: "claude-opus-5-5", label: "Claude Opus 5.5（claude-opus-5-5）" },
  { id: "claude-haiku-5-5", label: "Claude Haiku 5.5（claude-haiku-5-5）" },
];

beforeEach(() => {
  vi.mocked(getAiStatus).mockReset();
  vi.mocked(listAiModels).mockReset().mockResolvedValue(claudeModels);
  vi.mocked(saveAiSettings).mockReset();
  vi.mocked(setAiCredential).mockReset();
  vi.mocked(testAiConnection).mockReset();
  vi.mocked(cancelAiTest).mockReset();
  vi.mocked(clearAiCredential).mockReset();
});
afterEach(cleanup);

describe("AiSettingsCard", () => {
  it("starts disabled and blocks testing until enabled and saved", async () => {
    vi.mocked(getAiStatus).mockResolvedValue(disabled);
    render(<AiSettingsCard />);
    expect(await screen.findByText("未启用")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "测试连接" })).toBeDisabled();
    expect(screen.getByText("启用并保存设置后才能测试连接。")).toBeVisible();

    vi.mocked(saveAiSettings).mockResolvedValue(ready.settings);
    vi.mocked(getAiStatus).mockResolvedValue({
      ...ready,
      credentials: keys(),
    });
    await userEvent.click(
      screen.getByRole("checkbox", { name: /启用 AI 服务/ }),
    );
    expect(screen.getByRole("button", { name: "保存设置" })).toBeEnabled();
    await userEvent.click(screen.getByRole("button", { name: "保存设置" }));
    expect(saveAiSettings).toHaveBeenCalledWith({
      ...disabled.settings,
      enabled: true,
    });
    expect(
      await screen.findByText(/正在使用 Claude（Anthropic） · claude-opus-5-5/),
    ).toBeVisible();
    // Still no key stored for a remote provider, so testing stays blocked.
    expect(screen.getByRole("button", { name: "测试连接" })).toBeDisabled();
  });

  it("saves the key to the keychain without echoing it back", async () => {
    vi.mocked(getAiStatus).mockResolvedValue({
      ...ready,
      credentials: keys(),
    });
    vi.mocked(setAiCredential).mockResolvedValue();
    render(<AiSettingsCard />);
    const input = await screen.findByLabelText("API Key");
    expect(input).toHaveAttribute("type", "password");
    await userEvent.type(input, "sk-ant-secret");
    vi.mocked(getAiStatus).mockResolvedValue(ready);
    await userEvent.click(screen.getByRole("button", { name: "保存 API Key" }));
    expect(setAiCredential).toHaveBeenCalledWith("anthropic", "sk-ant-secret");
    expect(await screen.findByText(/API Key 已保存到系统钥匙串/)).toBeVisible();
    // Saving the key loads the vendor's models into the dropdown.
    await waitFor(() => expect(listAiModels).toHaveBeenCalledWith("anthropic"));
    expect(await screen.findByText(/共 2 个可用模型/)).toBeVisible();
    expect(screen.getByLabelText("替换 API Key")).toHaveValue("");
    expect(document.body).not.toHaveTextContent("sk-ant-secret");
  });

  it("shows the real result of a connection test and allows retry", async () => {
    vi.mocked(getAiStatus).mockResolvedValue(ready);
    vi.mocked(testAiConnection)
      .mockRejectedValueOnce("凭据无效或已过期，请更换 API Key（HTTP 401）。")
      .mockResolvedValueOnce({
        provider: "anthropic",
        endpoint: "https://api.anthropic.com",
        requestedModel: "claude-opus-5-5",
        reportedModel: "claude-opus-5-5",
        latencyMs: 812,
        inputTokens: 20,
        outputTokens: 3,
      });
    render(<AiSettingsCard />);
    expect(await screen.findByText("https://api.anthropic.com")).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "测试连接" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "连接失败：凭据无效",
    );
    await userEvent.click(screen.getByRole("button", { name: "重新测试" }));
    expect(await screen.findByText("连接成功")).toBeVisible();
    expect(screen.getByText(/耗时 812 ms/)).toHaveTextContent(
      "输入 20 / 输出 3 tokens",
    );
    expect(testAiConnection).toHaveBeenCalledTimes(2);
  });

  it("lets a running test be cancelled", async () => {
    vi.mocked(getAiStatus).mockResolvedValue(ready);
    let reject: (reason: unknown) => void = () => undefined;
    vi.mocked(testAiConnection).mockReturnValue(
      new Promise((_, fail) => {
        reject = fail;
      }),
    );
    vi.mocked(cancelAiTest).mockImplementation(async () => {
      reject(
        "已取消连接测试。已发出的请求内容无法撤回，但应用不会再处理其响应。",
      );
      return true;
    });
    render(<AiSettingsCard />);
    await userEvent.click(
      await screen.findByRole("button", { name: "测试连接" }),
    );
    expect(screen.getByRole("button", { name: "正在测试…" })).toBeDisabled();
    await userEvent.click(screen.getByRole("button", { name: "取消测试" }));
    await waitFor(() =>
      expect(screen.getByRole("alert")).toHaveTextContent("无法撤回"),
    );
    expect(screen.queryByRole("button", { name: "取消测试" })).toBeNull();
  });

  it("explains that a browser preview cannot configure AI", async () => {
    vi.mocked(getAiStatus).mockRejectedValue(
      new Error(
        "当前为界面预览。请使用 pnpm desktop:dev 启动桌面应用以配置 AI 服务。",
      ),
    );
    render(<AiSettingsCard />);
    expect(await screen.findByRole("alert")).toHaveTextContent("界面预览");
    expect(screen.getByRole("button", { name: "重试" })).toBeVisible();
  });
  it("resumes a test still running from an earlier visit and lets it be cancelled", async () => {
    vi.mocked(getAiStatus).mockResolvedValue({ ...ready, testRunning: true });
    vi.mocked(cancelAiTest).mockResolvedValue(true);
    render(<AiSettingsCard />);
    expect(await screen.findByText(/上次发起的连接测试仍在进行/)).toBeVisible();
    expect(screen.getByRole("button", { name: "正在测试…" })).toBeDisabled();
    vi.mocked(getAiStatus).mockResolvedValue(ready);
    await userEvent.click(screen.getByRole("button", { name: "取消测试" }));
    expect(
      await screen.findByRole("button", { name: "测试连接" }),
    ).toBeEnabled();
    expect(cancelAiTest).toHaveBeenCalledTimes(1);
  });

  it("clears an old test result after the key changes and reports a corrupt settings file", async () => {
    vi.mocked(getAiStatus).mockResolvedValue({
      ...ready,
      settingsError: "AI 设置文件已损坏，请重新保存设置。",
    });
    vi.mocked(testAiConnection).mockResolvedValue({
      provider: "anthropic",
      endpoint: "https://api.anthropic.com",
      requestedModel: "claude-opus-5-5",
      reportedModel: "claude-opus-5-5",
      latencyMs: 5,
      inputTokens: null,
      outputTokens: null,
    });
    vi.mocked(clearAiCredential).mockResolvedValue();
    render(<AiSettingsCard />);
    expect(await screen.findByText(/设置文件已损坏/)).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "测试连接" }));
    expect(await screen.findByText("连接成功")).toBeVisible();
    vi.mocked(getAiStatus).mockResolvedValue({
      ...ready,
      credentials: keys(),
    });
    await userEvent.click(screen.getByRole("button", { name: "清除 API Key" }));
    expect(
      await screen.findByText("已从系统钥匙串清除 API Key。"),
    ).toBeVisible();
    expect(screen.queryByText("连接成功")).toBeNull();
  });

  it("switches vendor in a tab, picks a model from its list and saves it as the one in use", async () => {
    vi.mocked(getAiStatus).mockResolvedValue({
      ...ready,
      credentials: keys("anthropic", "deepseek"),
    });
    vi.mocked(listAiModels).mockImplementation(async (provider) =>
      provider === "deepseek"
        ? [
            { id: "deepseek-chat", label: "deepseek-chat" },
            { id: "deepseek-reasoner", label: "deepseek-reasoner" },
          ]
        : claudeModels,
    );
    vi.mocked(saveAiSettings).mockImplementation(async (input) => input);
    render(<AiSettingsCard />);

    const claudeTab = await screen.findByRole("tab", { name: /Claude/ });
    expect(claudeTab).toHaveAttribute("aria-selected", "true");
    expect(claudeTab).toHaveTextContent("使用中");

    await userEvent.click(screen.getByRole("tab", { name: "DeepSeek" }));
    await waitFor(() => expect(listAiModels).toHaveBeenCalledWith("deepseek"));
    // The newest listed model is preselected for a vendor not yet in use.
    const save = await screen.findByRole("button", {
      name: "保存并改用 DeepSeek",
    });
    await waitFor(() => expect(save).toBeEnabled());
    expect(screen.getByRole("combobox", { name: "模型" })).toHaveTextContent(
      "deepseek-chat",
    );
    expect(screen.getByText(/https:\/\/api\.deepseek\.com/)).toBeVisible();

    vi.mocked(getAiStatus).mockResolvedValue({
      ...ready,
      settings: { enabled: true, provider: "deepseek", model: "deepseek-chat" },
      credentials: keys("anthropic", "deepseek"),
    });
    await userEvent.click(save);
    expect(saveAiSettings).toHaveBeenCalledWith({
      enabled: true,
      provider: "deepseek",
      model: "deepseek-chat",
    });
    expect(
      await screen.findByRole("tab", { name: /DeepSeek.*使用中/ }),
    ).toBeVisible();
  });

  it("asks for the vendor's key before listing models and reports a list failure", async () => {
    vi.mocked(getAiStatus).mockResolvedValue(ready);
    vi.mocked(listAiModels).mockRejectedValueOnce(
      "凭据无效或已过期，请更换 API Key（HTTP 401）。",
    );
    render(<AiSettingsCard />);
    // Opening the page sends nothing; the list is read only on request.
    const fetchList = await screen.findByRole("button", {
      name: "获取模型列表",
    });
    expect(listAiModels).not.toHaveBeenCalled();
    await userEvent.click(fetchList);
    expect(await screen.findByText(/获取模型列表失败：凭据无效/)).toBeVisible();

    await userEvent.click(screen.getByRole("tab", { name: /ChatGPT/ }));
    expect(
      screen.getByText(/保存 ChatGPT（OpenAI） 的 API Key 后/),
    ).toBeVisible();
    expect(screen.queryByRole("combobox", { name: "模型" })).toBeNull();
    expect(listAiModels).not.toHaveBeenCalledWith("openai");
    expect(
      screen.getByRole("button", { name: "保存并改用 ChatGPT（OpenAI）" }),
    ).toBeDisabled();

    // Viewing another vendor changes nothing: no unsaved state, testing stays available.
    expect(screen.queryByRole("button", { name: "放弃修改" })).toBeNull();
    expect(screen.getByRole("button", { name: "测试连接" })).toBeEnabled();

    // A key typed for one vendor is never carried into another vendor's form.
    await userEvent.type(screen.getByLabelText("API Key"), "sk-openai-typed");
    await userEvent.click(screen.getByRole("tab", { name: /Claude/ }));
    expect(screen.getByLabelText("替换 API Key")).toHaveValue("");
    expect(screen.getByRole("button", { name: "保存设置" })).toBeDisabled();

    // Arrow keys move between vendor tabs.
    screen.getByRole("tab", { name: /Claude/ }).focus();
    await userEvent.keyboard("{Home}");
    expect(screen.getByRole("tab", { name: "DeepSeek" })).toHaveFocus();
    expect(screen.getByRole("tab", { name: "DeepSeek" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
  });
});
