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
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import * as agents from "@/lib/agents";
import { AgentAccessCard } from "./AgentAccessCard";

vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({ writeText: vi.fn() }));
vi.mock("@/lib/agents", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/agents")>()),
  getAgentOverview: vi.fn(),
  startAgentService: vi.fn(),
  stopAgentService: vi.fn(),
  setAgentPort: vi.fn(),
  createAgent: vi.fn(),
  setAgentStatus: vi.fn(),
  resetAgentToken: vi.fn(),
  testAgentConnection: vi.fn(),
  getSourceStatus: vi.fn(),
  setSourceCredential: vi.fn(),
  clearSourceCredential: vi.fn(),
  testSourceConnection: vi.fn(),
}));

const claude: agents.AgentRecord = {
  id: "a1",
  name: "Claude Code · Mac",
  client: "claude-code",
  platform: "macos",
  permission: "read-submit",
  status: "active",
  lastCallAt: null,
  createdAt: "2026-12-01T00:00:00Z",
};
const empty: agents.AgentOverview = {
  service: { kind: "running", port: 47823 },
  port: 47823,
  platform: "macos",
  agents: [],
  audit: [],
};
const withAgent: agents.AgentOverview = { ...empty, agents: [claude] };

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(agents.getAgentOverview).mockResolvedValue(empty);
  vi.mocked(agents.getSourceStatus).mockResolvedValue({
    credentialStored: false,
    credentialError: null,
    endpoint: "https://mcp.sellersprite.com/v2/mcp",
  });
  vi.mocked(writeText).mockResolvedValue(undefined);
});
afterEach(cleanup);

it("shows_running_service_and_empty_agent_list", async () => {
  render(<AgentAccessCard />);
  expect(await screen.findByText("运行中")).toBeVisible();
  expect(
    screen.getByText("http://127.0.0.1:47823/mcp · 只监听本机"),
  ).toBeVisible();
  expect(screen.getByText("还没有登记的 Agent")).toBeVisible();
  expect(screen.getByText("还没有调用记录")).toBeVisible();
  await userEvent.click(screen.getByRole("button", { name: "复制地址" }));
  expect(writeText).toHaveBeenCalledWith("http://127.0.0.1:47823/mcp");
  vi.mocked(agents.stopAgentService).mockResolvedValue({ kind: "stopped" });
  await userEvent.click(screen.getByRole("button", { name: "停止服务" }));
  expect(await screen.findByText("已停止")).toBeVisible();
  expect(screen.getByRole("button", { name: "启动服务" })).toBeEnabled();
});

it("failed_service_shows_reason_and_port_entry", async () => {
  vi.mocked(agents.getAgentOverview).mockResolvedValue({
    ...empty,
    service: { kind: "failed", port: 47823, reason: "端口 47823 已被占用。" },
  });
  render(<AgentAccessCard />);
  expect(await screen.findByText("启动失败")).toBeVisible();
  expect(screen.getByText(/端口 47823 已被占用。/)).toBeVisible();
  expect(screen.getByText(/请点击「启动服务」/)).toBeVisible();
  const port = screen.getByLabelText("端口");
  expect(port).toHaveValue(47823);
  await userEvent.clear(port);
  await userEvent.type(port, "47824");
  vi.mocked(agents.setAgentPort).mockResolvedValue({
    kind: "failed",
    port: 47823,
    reason: "端口 47823 已被占用。",
  });
  await userEvent.click(screen.getByRole("button", { name: "保存端口" }));
  expect(agents.setAgentPort).toHaveBeenCalledWith(47824);
});

it("create_shows_token_once", async () => {
  const token = "tq_SECRETsecretSECRETsecret0123456789";
  render(<AgentAccessCard />);
  await userEvent.click(
    await screen.findByRole("button", { name: "新建 Agent" }),
  );
  const dialog = await screen.findByRole("dialog", { name: "新建 Agent" });
  expect(within(dialog).getByLabelText("名称")).toHaveValue(
    "Claude Code · Mac",
  );
  await userEvent.click(
    within(dialog).getByRole("radio", { name: /只读 \+ 提交/ }),
  );
  vi.mocked(agents.createAgent).mockResolvedValue({ agent: claude, token });
  vi.mocked(agents.getAgentOverview).mockResolvedValue(withAgent);
  await userEvent.click(within(dialog).getByRole("button", { name: "创建" }));
  expect(agents.createAgent).toHaveBeenCalledWith({
    name: "Claude Code · Mac",
    client: "claude-code",
    permission: "read-submit",
  });
  const shown = await screen.findByRole("dialog", { name: /令牌/ });
  expect(within(shown).getByText(token)).toBeVisible();
  expect(within(shown).getByText(/关闭后无法再次查看/)).toBeVisible();
  await userEvent.click(
    within(shown).getByRole("button", { name: "复制令牌" }),
  );
  expect(writeText).toHaveBeenCalledWith(token);
  await userEvent.click(
    within(shown).getByRole("button", { name: "我已保存，关闭" }),
  );
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(document.body).not.toHaveTextContent(token);
  expect(document.body.innerHTML).not.toContain(token);
});

it("switching_client_tab_changes_snippet", async () => {
  vi.mocked(agents.getAgentOverview).mockResolvedValue(withAgent);
  render(<AgentAccessCard />);
  expect(
    await screen.findByText(/claude mcp add --transport http --scope user/),
  ).toBeVisible();
  expect(screen.getByRole("tab", { name: "Claude Code" })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  await userEvent.click(screen.getByRole("tab", { name: "Codex" }));
  expect(
    await screen.findByText(/codex mcp add tradequill --url/),
  ).toBeVisible();
  expect(screen.queryByText(/claude mcp add/)).toBeNull();
  await userEvent.click(screen.getByRole("tab", { name: "DeepSeek Harness" }));
  expect(await screen.findByText(/serverName: tradequill/)).toBeVisible();
  expect(document.body).not.toHaveTextContent(/tq_[A-Za-z0-9_-]{10,}/);
});

it("test_connection_shows_result_and_error", async () => {
  vi.mocked(agents.getAgentOverview).mockResolvedValue(withAgent);
  vi.mocked(agents.testAgentConnection)
    .mockResolvedValueOnce({
      name: "Claude Code · Mac",
      permission: "read-submit",
      elapsedMs: 18,
    })
    .mockRejectedValueOnce("令牌不匹配。");
  render(<AgentAccessCard />);
  await userEvent.click(
    await screen.findByRole("button", { name: "测试连接" }),
  );
  expect(agents.testAgentConnection).toHaveBeenCalledWith("a1");
  expect(
    await screen.findByText(
      /whoami 返回「Claude Code · Mac，只读 \+ 提交」18 ms/,
    ),
  ).toBeVisible();
  await userEvent.click(screen.getByRole("button", { name: "测试连接" }));
  expect(await screen.findByText(/令牌不匹配。/)).toBeVisible();
  expect(screen.queryByText(/whoami 返回/)).toBeNull();
});

it("source_section_never_echoes_credential", async () => {
  const secret = "sellersprite-private-secret";
  render(<AgentAccessCard />);
  expect(await screen.findByText("未保存授权")).toBeVisible();
  const input = screen.getByLabelText("卖家精灵授权");
  expect(input).toHaveAttribute("type", "password");
  await userEvent.type(input, secret);
  vi.mocked(agents.setSourceCredential).mockResolvedValue(undefined);
  vi.mocked(agents.getSourceStatus).mockResolvedValue({
    credentialStored: true,
    credentialError: null,
    endpoint: "https://mcp.sellersprite.com/v2/mcp",
  });
  await userEvent.click(screen.getByRole("button", { name: "保存授权" }));
  expect(agents.setSourceCredential).toHaveBeenCalledWith(secret);
  expect(await screen.findByText("已保存授权")).toBeVisible();
  expect(screen.getByLabelText("卖家精灵授权")).toHaveValue("");
  expect(document.body).not.toHaveTextContent(secret);
});

it("usage_shows_not_connected", async () => {
  render(<AgentAccessCard />);
  expect(await screen.findByText(/未接入（#63）/)).toBeVisible();
  expect(
    screen.getByText(/测试只列出工具清单，不消耗查询次数。/),
  ).toBeVisible();
});

it("token_dialog_ignores_escape_and_outside_click", async () => {
  const token = "tq_SECRETsecretSECRETsecret0123456789";
  vi.mocked(agents.getAgentOverview).mockResolvedValue(withAgent);
  vi.mocked(agents.resetAgentToken).mockResolvedValue({ agent: claude, token });
  render(<AgentAccessCard />);
  await userEvent.click(
    await screen.findByRole("button", { name: "重置令牌" }),
  );
  const confirm = await screen.findByRole("dialog", { name: "重置令牌？" });
  await userEvent.click(
    within(confirm).getByRole("button", { name: "确认重置" }),
  );
  const shown = await screen.findByRole("dialog", { name: /的令牌/ });
  await userEvent.keyboard("{Escape}");
  expect(screen.getByRole("dialog", { name: /的令牌/ })).toBeVisible();
  fireEvent.pointerDown(document.body);
  expect(screen.getByRole("dialog", { name: /的令牌/ })).toBeVisible();
  expect(within(shown).getByText(token)).toBeVisible();
  await userEvent.click(
    within(shown).getByRole("button", { name: "我已保存，关闭" }),
  );
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("reset_failure_shows_inside_dialog", async () => {
  vi.mocked(agents.getAgentOverview).mockResolvedValue(withAgent);
  vi.mocked(agents.resetAgentToken).mockRejectedValue("钥匙串不可用。");
  render(<AgentAccessCard />);
  await userEvent.click(
    await screen.findByRole("button", { name: "重置令牌" }),
  );
  const dialog = await screen.findByRole("dialog", { name: "重置令牌？" });
  await userEvent.click(
    within(dialog).getByRole("button", { name: "确认重置" }),
  );
  expect(await within(dialog).findByRole("alert")).toHaveTextContent(
    "钥匙串不可用。",
  );
  expect(
    within(dialog).getByRole("button", { name: "确认重置" }),
  ).toBeEnabled();
});

it("test_connection_refreshes_audit", async () => {
  vi.mocked(agents.getAgentOverview).mockResolvedValue(withAgent);
  vi.mocked(agents.testAgentConnection).mockRejectedValue("令牌不匹配。");
  render(<AgentAccessCard />);
  const button = await screen.findByRole("button", { name: "测试连接" });
  expect(screen.getByText("还没有调用记录")).toBeVisible();
  vi.mocked(agents.getAgentOverview).mockResolvedValue({
    ...withAgent,
    audit: [
      {
        at: "2026-12-01T00:00:00Z",
        agentName: null,
        tool: "whoami",
        result: "denied",
        reason: "令牌无效",
        durationMs: 3,
      },
    ],
  });
  await userEvent.click(button);
  expect(await screen.findByText(/拒绝（令牌无效）/)).toBeVisible();
});

it("env_step_shows_new_terminal_hint", async () => {
  vi.mocked(agents.getAgentOverview).mockResolvedValue(withAgent);
  render(<AgentAccessCard />);
  expect(
    await screen.findByText(
      "写入后新开一个终端窗口（或执行 source ~/.zshrc）再运行下一步。",
    ),
  ).toBeVisible();
});
