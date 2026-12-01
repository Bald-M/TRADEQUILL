import type { Client, Platform } from "@/lib/agents";

export interface AgentSnippets {
  envStep: string;
  registerStep: string;
  configFile?: { path: string; body: string };
}

export const TOKEN_PLACEHOLDER = "<创建时显示的令牌>";

export const TOKEN_ENV_VARS: Record<Client, string> = {
  "claude-code": "TRADEQUILL_TOKEN_CLAUDE",
  codex: "TRADEQUILL_TOKEN_CODEX",
  dsh: "TRADEQUILL_TOKEN_DSH",
};

/** Builds copyable setup steps; tokens only ever appear as the placeholder. */
export function agentSnippets(input: {
  client: Client;
  platform: Platform;
  port: number;
}): AgentSnippets {
  const variable = TOKEN_ENV_VARS[input.client];
  const url = `http://127.0.0.1:${input.port}/mcp`;
  const envStep =
    input.platform === "windows"
      ? `[Environment]::SetEnvironmentVariable('${variable}', '${TOKEN_PLACEHOLDER}', 'User')`
      : `echo 'export ${variable}="${TOKEN_PLACEHOLDER}"' >> ~/.zshrc`;

  switch (input.client) {
    case "claude-code":
      // Single quotes are literal in both zsh and PowerShell, so Claude Code expands ${…} itself.
      return {
        envStep,
        registerStep: `claude mcp add --transport http --scope user tradequill ${url} --header 'Authorization: Bearer \${${variable}}'`,
      };
    case "codex":
      return {
        envStep,
        registerStep: `codex mcp add tradequill --url ${url} --bearer-token-env-var ${variable}`,
        configFile: {
          path: "~/.codex/config.toml",
          body: `[mcp_servers.tradequill]\nurl = "${url}"\nbearer_token_env_var = "${variable}"\n`,
        },
      };
    case "dsh":
      return {
        envStep,
        registerStep:
          "把下面的条目合并到 $DSH_HOME/cordis.patch.yml 的 insert 补丁里，不要覆盖已有内容。",
        configFile: {
          path: "$DSH_HOME/cordis.patch.yml",
          body: [
            "- id: tradequill",
            "  name: '@deepseek-ai/dsh-mcp-client'",
            "  config:",
            "    serverName: tradequill",
            "    transport: streamable-http",
            `    url: ${url}`,
            "    headers:",
            `      Authorization: !!js '\`Bearer \${process.env.${variable}}\`'`,
            "",
          ].join("\n"),
        },
      };
  }
}
