# 设计：外部 Agent 接入与卖家精灵连接（#76 方案 B）

日期：2026-12-01；对应 Issue：#76（父 #56）；原型：维护者本机 `TradeQuill完整原型.fudehand` 的 B8、B8b 画板。

## 1. 为什么做

团队现在用 Claude Code 直连卖家精灵 `ss_mcp`，配置靠命令行手敲，绑在某个文件夹上（2026-12-01 就因为文件夹改名而“消失”过一次），密钥明文写在 `~/.claude.json`，换一个 Agent（Codex、DeepSeek Harness）又要重新配一遍。

本次让 TradeQuill 成为接入中心：

- 外部 Agent（Claude Code、Codex、DeepSeek Harness）用各自的令牌连进 TradeQuill 的本机 MCP 服务；
- TradeQuill 保管卖家精灵授权（钥匙串），并能测试连接。

这是后续 #64（选品与分析工具）和 #63（`source_query` 代理、用量账本）的地基。本次只打通通道，不提供业务工具。

## 2. 目标

1. 本机 MCP 服务：只监听 `127.0.0.1`，Streamable HTTP，路径 `/mcp`，随应用启动，可在界面停止/启动、改端口。只开放一个工具 `whoami`。
2. Agent 登记：新建（名称、客户端类型、权限）、停用/启用、重置令牌；令牌只显示一次，存系统钥匙串。
3. 接入配置：为 Claude Code、Codex、DeepSeek Harness 各生成一份配置片段，只提供“复制”。
4. 测试连接：对选中 Agent 真实走一次 HTTP + MCP 调用 `whoami`，显示名称、权限、耗时或失败原因。
5. 卖家精灵：填写/更新/清除授权（钥匙串），测试连接只列出工具清单。
6. 审计：每次 MCP 调用（含被拒绝的）写只追加审计日志；页面显示最近调用。

## 3. 非目标

- 替用户写入任何客户端配置文件（“一键连接”）——【已确认 2026-12-01】先只做复制，一键写入以后另开 Issue。
- `whoami` 以外的工具（#64）；`source_query`、缓存、限额、用量数字（#63）。界面上用量区块显示“未接入（#63）”。
- 内置对话 Agent（#70）、团队同步（#71）、侧栏「亚马逊运营」分组（#65）。
- 监听 `127.0.0.1` 以外的地址、远程访问。
- #62 中的业务表。
- 删除 Agent：本次只做停用 / 重新启用。

**反目标**（做出来也算失败）：令牌或卖家精灵授权出现在数据库、日志、配置片段、错误信息或审计记录里；停用 Agent 后旧令牌仍能调用；服务实际未监听而界面显示“运行中”。

## 4. 约束

- 遵循 `AGENTS.md`：密钥只进钥匙串；前端只调明确的业务 IPC；数据库迁移单事务、重复启动保留数据、高版本拒绝降级；界面查浅色/深色、900×600、键盘、加载/空/失败态；浏览器预览不能替代桌面验收；无遥测。
- `DESIGN.md` 的视觉与交互规范，现有设置卡片（`AiSettingsCard`、`SearchSettingsCard`）的写法与组件。
- 依赖按锁文件；新依赖仅限 `rmcp`（3.12，兼容现有 reqwest 0.13）及其 HTTP 服务所需的最小依赖（hyper / axum 二选一，由实现者选更小的）、`uuid`（v7）。
- 业务库 `tradequill.sqlite3` 的 schema 不变（仍为 9）。开着的 PR #103、#104 不受影响。

## 5. 方案比较

| 方案                   | 内容                                                  | 取舍                                               |
| ---------------------- | ----------------------------------------------------- | -------------------------------------------------- |
| A 按原型全做           | 方案 B + `source_query`、缓存、额度、用量、一键写配置 | 一次落地完整，但跨 #63、#64，体量大、风险集中      |
| **B 最小闭环（选定）** | 本节第 2 条                                           | 先替掉手工直连配置，后续工具和代理在同一通道上叠加 |
| C 只做界面             | 页面按原型画好，后端占位                              | 违反“占位页不能描述为可用功能”，否决               |

用户于 2026-12-01 选定 B。

**前置依赖处理【建议】**：#76 被 #62 阻塞，而 #62 又被 #58 阻塞。本次不等 #62：Agent 身份和调用审计是“这台电脑的接入状态”，单独存在本机文件里（见 6.1），字段沿用 #62 的规范；在 #62 上留言说明这两张表已由本单在本机文件中实现，#71 团队同步时只同步名称、客户端、权限、状态等展示信息。

**放置位置【建议】**：#65 的「亚马逊运营」侧栏分组还没做，本次放在「设置」页，新增一张「Agent 与数据源」卡片（位于 AI 服务、公开搜索之后）。#65 完成后整体搬过去，原型 B8 的版式按卡片宽度收敛为纵向排列。

## 6. 设计

### 6.1 数据

【建议】两张表放在应用数据目录下独立的 `agent-access.sqlite3`，不进业务库：

- 理由：令牌只对本机 MCP 服务有效。放进业务库会随备份恢复、“手动加载数据库文件”把别人电脑上的 Agent 和令牌哈希带进来；业务库在备份时整体加读写锁，MCP 调用和审计会被挡住。独立文件不受这两点影响。
- 不纳入完整备份，也不参与成员间交接；在 `docs/backup-restore.md` 第 2 节表格登记为“不纳入（本机接入状态）”。
- 自己的 `user_version`（从 1 开始），迁移单事务、重复启动保留数据、高版本拒绝降级，与业务库同样要求。

- `ops_agents`：`id`（UUIDv7 文本）、`name`、`client`（`claude-code` / `codex` / `dsh`）、`platform`（`macos` / `windows`，创建时取本机）、`permission`（`read` / `read-submit`）、`status`（`active` / `disabled`）、`token_ref`（钥匙串账户名，形如 `agent-<id>`）、`token_hash`（SHA-256 十六进制，用于常数时间比对，不可逆）、`last_call_at`、以及 #62 要求的 `version`、`updated_by`、`updated_at`、`deleted`（本次不写入 `deleted = 1`）。`last_call_at` 的更新不递增 `version`（它是本机运行状态，不是需要同步的修改）。
- `ops_audit_log`：`id`（UUIDv7）、`at`、`agent_id`（可空：令牌无法识别时为空）、`tool`（或 `initialize`、`tools/list` 等方法名）、`result`（`ok` / `denied` / `error`）、`reason`（固定枚举文本，不含请求内容）、`duration_ms`。用 `BEFORE UPDATE` / `BEFORE DELETE` 触发器拒绝修改，保证只追加。

`updated_by` 本次固定写 `local-user`（团队账号在 #71）。

### 6.2 令牌

- 创建/重置时生成 32 字节随机数，编码为 `tq_` + base64url。明文只在当次 IPC 返回里出现一次，前端弹窗显示并提供复制，关闭后不可再看。
- 明文存钥匙串（服务名沿用 `com.tradequill.desktop.ai` 的命名方式，新服务名 `com.tradequill.desktop.agents`，账户 `agent-<id>`）；数据库只存 `token_ref` 和 `token_hash`。服务端校验只用内存中的哈希表，不在每次请求时读钥匙串。
- 停用、重置即时更新内存哈希表，旧令牌下一次请求即被拒绝。
- 钥匙串存明文的理由：#76 要求；后续“重新显示配置时附带令牌”或一键写入可能需要。若实现者认为无此必要，可只存哈希——这是唯一允许偏离 #76 的点，需在 PR 里说明。【建议】

### 6.3 MCP 服务

- `rmcp` 的 Streamable HTTP 服务端挂在 `http://127.0.0.1:<端口>/mcp`，默认端口 `47823`【建议】，保存在应用数据目录 `agent-settings.json`（与 `ai-settings.json` 同风格，不进业务库、不同步）。
- 鉴权在进入 rmcp 之前的一层完成：只接受 `Authorization: Bearer <令牌>`；缺失、错误、已停用分别记审计 `denied` + 对应原因，HTTP 401/403，响应正文是固定文本，不回显请求头。
- 同时校验 `Host` 头只允许 `127.0.0.1:<端口>` / `localhost:<端口>`，并拒绝带 `Origin` 且不是本机的请求（防 DNS 重绑定和网页跨站调用）。
- 状态（`running` / `stopped` / `failed: 端口被占用` 等）来自真实的 bind 结果；启动失败不弹窗，在卡片上显示原因和改端口入口。
- `whoami` 返回：Agent 名称、客户端、平台、权限、服务版本。工具调用成功更新 `last_call_at`。

### 6.4 接入配置片段

【已确认 2026-12-01】每种客户端用各自的环境变量，避免同一台电脑上 Claude Code 与 Codex 共用 `TRADEQUILL_TOKEN` 而身份混淆。这偏离 #76 原验收条件，实现时同步修改 #76 的该条：

| 客户端           | 环境变量                  | 片段                                                                                                                                                                                                                                                  |
| ---------------- | ------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Claude Code      | `TRADEQUILL_TOKEN_CLAUDE` | `claude mcp add --transport http --scope user tradequill http://127.0.0.1:<端口>/mcp --header 'Authorization: Bearer ${TRADEQUILL_TOKEN_CLAUDE}'`                                                                                                     |
| Codex            | `TRADEQUILL_TOKEN_CODEX`  | `codex mcp add tradequill --url http://127.0.0.1:<端口>/mcp --bearer-token-env-var TRADEQUILL_TOKEN_CODEX`，另附等价的 `~/.codex/config.toml` 片段                                                                                                    |
| DeepSeek Harness | `TRADEQUILL_TOKEN_DSH`    | `@deepseek-ai/dsh-mcp-client` 的 Cordis 补丁条目：`transport: streamable-http`、`serverName: tradequill`、`url`、`headers.Authorization: !!js '\`Bearer ${process.env.TRADEQUILL_TOKEN_DSH}\`'`，并说明合并进 `$DSH_HOME/cordis.patch.yml` 而不是覆盖 |

- 每种片段前面加“第 1 步：设置环境变量”，按本机系统给出 zsh（`~/.zshrc` 中 `export`）或 PowerShell（`[Environment]::SetEnvironmentVariable(..., 'User')`）写法，变量值写占位 `<创建时显示的令牌>`，片段里永远不出现令牌明文。
- Claude Code 用 `--scope user`，避免再次绑死在某个文件夹上（本次问题的起因）。
- dsh 仍是公开预览版，字段以实现当期的 mcp-client README 为准，模板单独放一个文件便于维护。
- 本机同一客户端只允许一个“已启用”的 Agent（原型：“一台电脑上的一个客户端算一个 Agent”）；已停用的不占名额，重新启用时若已有启用中的同类 Agent 则拒绝并说明。

### 6.5 测试连接

后端用 rmcp 客户端（reqwest 传输）以该 Agent 的令牌（从钥匙串读）真实请求本机服务：`initialize` → `tools/call whoami`，返回结果和耗时；失败分为：服务未启动、令牌不匹配、Agent 已停用、超时。这条调用同样写审计日志。它只验证 TradeQuill 一侧；“三种真实客户端各连一次”作为桌面验收项手工完成并记录版本。

### 6.6 卖家精灵

- 授权存钥匙串，服务名 `com.tradequill.desktop.sources`，账户 `sellersprite`；`source-settings.json` 只存端点 `https://mcp.sellersprite.com/v2/mcp`（固定，不可在界面改）。
- 测试连接：rmcp 客户端带请求头 `secret-key: <授权>`，`initialize` + `tools/list`，显示工具数量和前若干个工具名；不调用任何工具。连接超时 10 秒、总超时 30 秒、不跟随重定向、错误按 401/403/429/5xx/网络分类，错误文本里出现的授权替换为“[已隐藏]”（沿用 `ai.rs` 做法）。
- 界面提示：过渡期外部 Agent 仍可按 sellersprite 技能直连；`source_query` 上线（#63）后移除直连配置。

### 6.7 界面（设置页「Agent 与数据源」卡片）

自上而下：

```
本机 MCP 服务  [运行中]  http://127.0.0.1:47823/mcp · 只监听本机   [复制地址] [停止服务] [端口…]
已登记的 Agent                                              [新建 Agent]
  Claude Code · Mac   只读+提交 · 最近调用 3 分钟前   [已启用]  (选中)
  Codex · Mac         只读 · 已停用
接入配置 · Claude Code · Mac
  [Claude Code | Codex | DeepSeek Harness]   ← 随选中 Agent 的客户端，可切换查看
  1 设置环境变量 …   2 登记命令 …   [复制]
  [测试连接] [重置令牌] [停用]     测试结果：whoami 返回「Claude Code · Mac，只读+提交」18 ms
数据源 · 卖家精灵  [已保存授权 / 未保存]  [测试连接] [更新授权] [清除]
  用量：未接入（#63）
最近调用（最近 20 条）  时间 · Agent · 工具 · 结果 · 耗时
```

弹窗：新建 Agent（客户端、名称自动生成可改、权限两档）；令牌一次性展示（复制按钮 + “关闭后无法再次查看”）；重置令牌确认。

状态：加载、空 Agent 列表、空审计、服务启动失败、卖家精灵授权无效。

### 6.8 IPC

只增加明确的业务命令，例如：`agent_service_status` / `start` / `stop` / `set_port`、`agent_list` / `create` / `set_status` / `reset_token`、`agent_test_connection`、`agent_audit_recent`、`source_status` / `set_credential` / `clear_credential` / `test_connection`。不暴露 SQL、路径或任意 URL。

## 7. 验证

- Rust 单元/集成测试：`agent-access.sqlite3` 建表、重复启动保留数据、高版本拒绝降级；令牌生成/哈希/停用即时失效；鉴权（缺失、错误、停用、Host/Origin）；审计只追加（UPDATE/DELETE 被拒）；`whoami` 端到端（本机起服务、rmcp 客户端调用）；卖家精灵测试用本机假 MCP 服务，不消耗真实次数。
- 前端测试：卡片各状态、令牌弹窗只显示一次、配置片段不含令牌。
- `cargo fmt`、Clippy、相关测试；前端类型检查、格式检查、构建，按 `.github/workflows/check.yml`。
- 桌面手工验收（macOS）：浅/深色、900×600、键盘；Claude Code、Codex 真实连接并调用 `whoami`；卖家精灵真实授权测试一次。DeepSeek Harness 若本机未安装，记为未验证。Windows 未实测的项不标为已验证。
- 文档：新增 `docs/agent-access.md`；`docs/backup-restore.md` 登记不纳入的 `agent-access.sqlite3`；技术方案 7.5 节补 DeepSeek Harness 与卖家精灵设置，按约定升版本并在总览第 14 节加变更记录。

## 8. 留给实现者

- hyper 还是 axum 承载 rmcp 服务；端口占用检测方式；前端组件拆分；钥匙串读写的测试替身沿用 `SecretStore` trait。
- 审计日志的保留量（本次不清理）。
