# 外部 Agent 接入与卖家精灵设置

对应 Issue #76。本文记录外部 Agent 接入本机 MCP 服务以及卖家精灵 MCP 授权的现行行为、数据流和限制。设计依据见 `docs/superpowers/specs/2026-12-01-agent-access-design.md`，上层规划见 [技术方案 7.5](amazon-ops/技术方案.md)。第一版只提供身份和连接验证，不提供任何业务工具。

## 范围

- 本机 MCP 服务：只监听 `127.0.0.1`，Streamable HTTP，路径 `/mcp`，默认端口 47823。端口可在 1024–65535 内修改，保存在应用数据目录的 `agent-settings.json`。随应用启动，在「亚马逊运营 · 团队 → Agent 与数据源」页可启动或停止。
- 唯一工具是 `whoami`，返回调用方的 Agent 名称、客户端和权限，不读写业务数据。
- Agent 登记：客户端为 `claude-code`、`codex`、`dsh`（DeepSeek Harness）；权限为 `read` 或 `read-submit`。同一客户端在同一台电脑上只允许一个启用的 Agent。可停用、重新启用、重置令牌，不提供删除，以保留审计对应关系。
- 卖家精灵 MCP 授权保存与连接测试。数据查询仍由外部 Agent 按 sellersprite 技能直连，直到平台代理 `source_query`（#63）实现；页面上的用量显示“未接入（#63）”。

## 认证

每个请求依次检查，任一步失败即拒绝：

1. Host 必须是 `127.0.0.1:<端口>` 或 `localhost:<端口>`；
2. Origin 不存在或指向本机；
3. `Authorization: Bearer tq_…` 令牌有效；
4. 对应 Agent 处于启用状态，并且每次请求都会回到 `agent-access.sqlite3` 核对该 Agent 仍为启用、令牌哈希未变（在另一个 TradeQuill 窗口里停用或重置也立即生效）。

缺少或无效令牌返回 401；Agent 已停用或 Origin 不是本机返回 403；无法读取接入记录时返回 503「无法核对 Agent 状态」并拒绝请求。Origin 不合法的请求不读取请求体。审计只记录工具调用和被拒绝的请求，成功的 `initialize`、`tools/list` 不记录。

## 存储

- Agent 身份和审计日志在应用数据目录的独立文件 `agent-access.sqlite3`（表 `ops_agents`、`ops_audit_log`），不进入业务库 `tradequill.sqlite3`，不进入完整备份，也不随成员交接的数据库文件带走。原因：令牌只在本机有效，避免恢复或交接把别的电脑的 Agent 带进来，也避免业务库备份期间的写锁影响审计。
- 审计日志由触发器保证只追加，不可改、不可删。记录时间、Agent、工具标签、结果、原因、耗时；不记录令牌。工具标签最长 64 个字符，只允许 `[A-Za-z0-9_./-]`，否则记为 `unknown`。
- 令牌以 `tq_` 开头，创建或重置时只显示一次。明文只存系统钥匙串（服务名 `com.tradequill.desktop.agents`，账号 `agent-<id>`），库里只存 SHA-256 摘要。
- 卖家精灵授权存系统钥匙串（服务名 `com.tradequill.desktop.sources`，账号 `sellersprite`），界面只显示“已保存/未保存”，可替换和清除。
- 团队同步（#71）只同步展示字段，不同步令牌摘要和审计。

## 复制配置

应用只生成可复制的文本，不写任何客户端的配置文件。令牌通过各客户端自己的环境变量引用，不进入配置文本：

| 客户端           | 环境变量                  | 接入方式                                                                                   |
| ---------------- | ------------------------- | ------------------------------------------------------------------------------------------ |
| Claude Code      | `TRADEQUILL_TOKEN_CLAUDE` | `claude mcp add --transport http --scope user …`                                           |
| Codex            | `TRADEQUILL_TOKEN_CODEX`  | `codex mcp add … --bearer-token-env-var …`，或写入 `config.toml`                           |
| DeepSeek Harness | `TRADEQUILL_TOKEN_DSH`    | 为 `@deepseek-ai/dsh-mcp-client` 增加 Cordis 补丁条目，合并进 `$DSH_HOME/cordis.patch.yml` |

DeepSeek Harness 处于公开预览，配置字段可能变化，以其官方文档为准。2026-12-05 已对照 0.2.1-rc.5 自带的 `dsh-mcp-client` 文档核对：条目字段（`serverName`、`transport: streamable-http`、`url`、`headers`）和 `!!js` 读取环境变量的写法与上表一致。

Codex 交互模式下第一次调用工具会请求批准；非交互的 `codex exec` 默认不批准 MCP 工具，需要加 `-c 'mcp_servers.tradequill.tools.whoami.approval_mode="approve"'`。

## 真实客户端验收记录

| 客户端           | 版本       | 平台        | 结果                                                                                                                                                                         |
| ---------------- | ---------- | ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Claude Code      | 2.1.287    | macOS arm64 | 2026-12-01，按生成的命令登记后 `✔ Connected`，停用后收到 403                                                                                                                 |
| Codex            | 0.169.0    | macOS arm64 | 2026-12-05，`codex mcp add` 生成的配置与片段一致；`codex exec` 调用 `whoami` 返回「Codex · Mac」、只读                                                                       |
| DeepSeek Harness | 0.2.1-rc.5 | macOS arm64 | 2026-12-05，片段条目包进 `- insert:` 合并到 `~/.dsh/cordis.patch.yml`，带环境变量启动后调用 `mcp__tradequill__whoami` 返回「DeepSeek Harness · Mac」、只读；验收后已还原配置 |

## 测试连接

页面上的“测试连接”用该 Agent 的令牌对本机服务发起一次真实的 MCP 调用（`whoami`），不是只检查端口。失败分四类：服务未启动、令牌不匹配、已停用、超时。

卖家精灵“测试连接”只向固定端点 `https://mcp.sellersprite.com/v2/mcp` 发送初始化和工具清单请求（请求头 `secret-key`），不调用任何工具，不消耗查询额度。连接超时 10 秒、整体超时 30 秒，不跟随重定向，失败不自动重试；错误按类别提示，不回显授权内容。

## 与 Issue #76 原文的差异

- 令牌环境变量按客户端分开（上表三个），不使用单一 `TRADEQUILL_TOKEN`；2026-12-01 用户确认，避免同机多客户端身份混淆。
- 只提供复制，不自动写客户端配置；2026-12-01 用户确认。
- Agent 身份和审计表放在独立本机文件，而不是 #62 的业务表（原因见存储一节）。

## 未完成与限制

- 待桌面验收：Windows 上的凭据管理器、PowerShell 片段和三种客户端。macOS 上三种客户端和卖家精灵测试连接已验收（见上表和 PR #105）。
- 只有 `whoami`，权限级别 `read-submit` 尚无可提交的工具。
- 过渡期内，外部 Agent 仍可按 sellersprite 技能直连卖家精灵，用量和出处不经过平台，直到 #63 完成。
- 令牌丢失只能重置，无法找回。
- 若在另一个 TradeQuill 窗口里重置令牌，占用端口的那个窗口要等它重新加载接入记录（例如重启应用）后才接受新令牌；旧令牌会立即失效。
