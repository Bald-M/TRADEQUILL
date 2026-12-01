import { expect, it } from "vitest";
import type { Client, Platform } from "@/lib/agents";
import { agentSnippets } from "./agent-snippets";

const clients: Client[] = ["claude-code", "codex", "dsh"];
const platforms: Platform[] = ["macos", "windows"];
const combos = clients.flatMap((client) =>
  platforms.map((platform) => ({ client, platform, port: 47823 })),
);

function allText(input: { client: Client; platform: Platform; port: number }) {
  const s = agentSnippets(input);
  return [s.envStep, s.registerStep, s.configFile?.path, s.configFile?.body]
    .filter(Boolean)
    .join("\n");
}

it("never_contains_token_like_text", () => {
  for (const input of combos) {
    const text = allText(input);
    expect(text).not.toMatch(/tq_[A-Za-z0-9_-]{10,}/);
    expect(agentSnippets(input).envStep).toContain("<创建时显示的令牌>");
  }
});

it("uses_per_client_env_var", () => {
  const vars: Record<Client, string> = {
    "claude-code": "TRADEQUILL_TOKEN_CLAUDE",
    codex: "TRADEQUILL_TOKEN_CODEX",
    dsh: "TRADEQUILL_TOKEN_DSH",
  };
  for (const input of combos) {
    const s = agentSnippets(input);
    expect(s.envStep).toContain(vars[input.client]);
    expect(allText(input)).toContain(vars[input.client]);
    for (const other of clients.filter((c) => c !== input.client)) {
      expect(allText(input)).not.toContain(vars[other]);
    }
  }
  expect(
    agentSnippets({ client: "codex", platform: "macos", port: 1 }).envStep,
  ).toBe(
    `echo 'export TRADEQUILL_TOKEN_CODEX="<创建时显示的令牌>"' >> ~/.zshrc`,
  );
  expect(
    agentSnippets({ client: "codex", platform: "windows", port: 1 }).envStep,
  ).toBe(
    `[Environment]::SetEnvironmentVariable('TRADEQUILL_TOKEN_CODEX', '<创建时显示的令牌>', 'User')`,
  );
});

it("env_step_has_new_terminal_hint", () => {
  for (const input of combos) {
    const { envHint } = agentSnippets(input);
    expect(envHint).toBe(
      input.platform === "windows"
        ? "设置后需重新打开 PowerShell 或客户端才能读到。"
        : "写入后新开一个终端窗口（或执行 source ~/.zshrc）再运行下一步。",
    );
    expect(envHint).not.toMatch(/tq_[A-Za-z0-9_-]{10,}/);
  }
});

it("uses_port", () => {
  for (const input of combos) {
    const text = allText({ ...input, port: 51234 });
    expect(text).toContain("http://127.0.0.1:51234/mcp");
    expect(text).not.toContain("47823");
  }
  const codex = agentSnippets({
    client: "codex",
    platform: "macos",
    port: 51234,
  });
  expect(codex.registerStep).toBe(
    "codex mcp add tradequill --url http://127.0.0.1:51234/mcp --bearer-token-env-var TRADEQUILL_TOKEN_CODEX",
  );
  expect(codex.configFile).toEqual({
    path: "~/.codex/config.toml",
    body: '[mcp_servers.tradequill]\nurl = "http://127.0.0.1:51234/mcp"\nbearer_token_env_var = "TRADEQUILL_TOKEN_CODEX"\n',
  });
  const dsh = agentSnippets({ client: "dsh", platform: "macos", port: 51234 });
  expect(dsh.registerStep).toContain("$DSH_HOME/cordis.patch.yml");
  expect(dsh.registerStep).toContain("不要覆盖");
  expect(dsh.configFile?.path).toBe("$DSH_HOME/cordis.patch.yml");
  expect(dsh.configFile?.body).toContain("serverName: tradequill");
  expect(dsh.configFile?.body).toContain("transport: streamable-http");
  expect(dsh.configFile?.body).toContain(
    "Authorization: !!js '`Bearer ${process.env.TRADEQUILL_TOKEN_DSH}`'",
  );
});

it("claude_uses_user_scope", () => {
  expect(
    agentSnippets({ client: "claude-code", platform: "macos", port: 47823 })
      .registerStep,
  ).toBe(
    "claude mcp add --transport http --scope user tradequill http://127.0.0.1:47823/mcp --header 'Authorization: Bearer ${TRADEQUILL_TOKEN_CLAUDE}'",
  );
  const windows = agentSnippets({
    client: "claude-code",
    platform: "windows",
    port: 47823,
  }).registerStep;
  expect(windows).toContain("--scope user");
  // Single quotes keep PowerShell from expanding the variable; Claude Code does it.
  expect(windows).toContain(
    "'Authorization: Bearer ${TRADEQUILL_TOKEN_CLAUDE}'",
  );
});
