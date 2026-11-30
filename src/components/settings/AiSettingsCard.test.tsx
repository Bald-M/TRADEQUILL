// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  cancelAiTest,
  clearAiCredential,
  getAiStatus,
  saveAiSettings,
  setAiCredential,
  testAiConnection,
  type AiStatus,
} from "@/lib/ai";
import { AiSettingsCard } from "./AiSettingsCard";

vi.mock("@/lib/ai", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/ai")>();
  return {
    ...actual,
    getAiStatus: vi.fn(),
    saveAiSettings: vi.fn(),
    setAiCredential: vi.fn(),
    clearAiCredential: vi.fn(),
    testAiConnection: vi.fn(),
    cancelAiTest: vi.fn(),
  };
});

const disabled: AiStatus = {
  settings: {
    enabled: false,
    provider: "anthropic",
    model: "claude-opus-5-5",
    baseUrl: "",
  },
  credentialStored: false,
  credentialError: null,
  settingsError: null,
  endpoint: "https://api.anthropic.com",
  processing: "remote",
  testRunning: false,
};
const ready: AiStatus = {
  ...disabled,
  settings: { ...disabled.settings, enabled: true },
  credentialStored: true,
};

beforeEach(() => {
  vi.mocked(getAiStatus).mockReset();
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
      credentialStored: false,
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
    expect(await screen.findByText(/AI 服务已启用/)).toBeVisible();
    // Still no key stored for a remote provider, so testing stays blocked.
    expect(screen.getByRole("button", { name: "测试连接" })).toBeDisabled();
  });

  it("saves the key to the keychain without echoing it back", async () => {
    vi.mocked(getAiStatus).mockResolvedValue({
      ...ready,
      credentialStored: false,
    });
    vi.mocked(setAiCredential).mockResolvedValue();
    render(<AiSettingsCard />);
    const input = await screen.findByLabelText("API Key");
    expect(input).toHaveAttribute("type", "password");
    await userEvent.type(input, "sk-ant-secret");
    vi.mocked(getAiStatus).mockResolvedValue(ready);
    await userEvent.click(screen.getByRole("button", { name: "保存 API Key" }));
    expect(setAiCredential).toHaveBeenCalledWith("anthropic", "sk-ant-secret");
    expect(
      await screen.findByText("API Key 已保存到系统钥匙串。"),
    ).toBeVisible();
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
        processing: "remote",
        requestedModel: "claude-opus-5-5",
        reportedModel: "claude-opus-5-5",
        latencyMs: 812,
        inputTokens: 20,
        outputTokens: 3,
      });
    render(<AiSettingsCard />);
    expect(await screen.findByText(/远端处理/)).toBeVisible();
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
      processing: "remote",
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
      credentialStored: false,
    });
    await userEvent.click(screen.getByRole("button", { name: "清除 API Key" }));
    expect(
      await screen.findByText("已从系统钥匙串清除 API Key。"),
    ).toBeVisible();
    expect(screen.queryByText("连接成功")).toBeNull();
  });
});
