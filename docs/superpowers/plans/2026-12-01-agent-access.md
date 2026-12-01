# 外部 Agent 接入与卖家精灵连接 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** TradeQuill 在本机 `127.0.0.1` 提供带令牌鉴权的 MCP 服务（只开放 `whoami`），能登记 Claude Code / Codex / DeepSeek Harness 三类 Agent 并生成可复制的接入配置，同时保管卖家精灵授权并测试连接。

**Architecture:** Rust 新模块 `agents`（本机库 `agent-access.sqlite3`、令牌、hyper + rmcp 的 Streamable HTTP 服务、自测客户端）和 `sources`（卖家精灵授权与 `tools/list` 测试）；Tauri IPC 只暴露明确业务命令；前端在设置页新增「Agent 与数据源」卡片，配置片段由前端纯函数生成。

**Tech Stack:** Tauri 2、Rust（rusqlite、keyring、tokio、hyper 1 + hyper-util、rmcp 3.12、uuid v7、sha2、subtle）、React 19 + Vitest + Testing Library。

**Spec:** `docs/superpowers/specs/2026-12-01-agent-access-design.md`（实现前先通读）；需求源 GitHub Issue #76。

## Global Constraints

- 服务只 bind `127.0.0.1`；路径 `/mcp`；默认端口 `47823`；端口存应用数据目录 `agent-settings.json`。
- 本机库：应用数据目录 `agent-access.sqlite3`，自有 `user_version` 从 1 开始；不进业务库、不纳入备份、不参与交接。
- 钥匙串服务名：Agent 令牌 `com.tradequill.desktop.agents`（账户 `agent-<id>`）；卖家精灵 `com.tradequill.desktop.sources`（账户 `sellersprite`）。
- 卖家精灵端点固定 `https://mcp.sellersprite.com/v2/mcp`，授权放请求头 `secret-key`。
- 令牌格式 `tq_` + 32 字节随机数的 base64url（无填充）；数据库只存 `token_ref` 与 SHA-256 十六进制 `token_hash`。
- 环境变量：`TRADEQUILL_TOKEN_CLAUDE`、`TRADEQUILL_TOKEN_CODEX`、`TRADEQUILL_TOKEN_DSH`；配置片段里永不出现令牌明文。
- 客户端枚举 `claude-code` / `codex` / `dsh`；权限 `read` / `read-submit`；状态 `active` / `disabled`；平台 `macos` / `windows`。
- 外部请求：连接超时 10 秒、总超时 30 秒、不跟随重定向；错误文本中出现的授权或令牌替换为 `[已隐藏]`。
- 令牌、授权不进数据库明文、日志、审计、错误信息、配置片段。
- 所有面向用户的文字用中文；新依赖仅 `rmcp`、`hyper`、`hyper-util`、`uuid`（features `v7`）、`subtle`、`base64`、`getrandom`（均已在锁文件中，按现有版本锁定）。
- 不做：删除 Agent、一键写入客户端配置、`whoami` 以外的工具、用量数字（显示“未接入（#63）”）。

## Review Focus

1. 同一台机器同时运行两个 TradeQuill 实例或端口被别的程序占用——第二个实例显示“端口被占用”，不崩溃、不误报运行中（Task 3 测试 `start_reports_port_in_use`）。
2. 浏览器网页向 `http://127.0.0.1:47823/mcp` 发跨站请求（带 `Origin: https://evil.example`）或经 DNS 重绑定（`Host: evil.example:47823`）——一律 403，即使令牌正确（Task 3 测试 `rejects_foreign_origin_and_host`）。
3. 用户停用 Agent 后，客户端仍保持着旧会话继续调用——下一次请求即 401/403，不依赖会话重建（Task 3 测试 `disabled_agent_rejected_on_existing_session`）。
4. 卖家精灵返回的错误正文里回显了 `secret-key`——界面只显示分类错误，绝不出现授权（Task 5 测试 `error_text_hides_credential`）。
5. 钥匙串不可用（被拒绝访问、Windows 凭据服务异常）时创建 Agent——不留下半条记录（数据库有行但钥匙串没令牌），整体失败并提示（Task 2 测试 `create_rolls_back_when_keychain_fails`）。

---

## File Structure

| 文件                                                        | 职责                                                                |
| ----------------------------------------------------------- | ------------------------------------------------------------------- |
| `src-tauri/src/ai.rs`（改）                                 | `KeyringStore` 改为可指定服务名：新增 `NamedKeyring`                |
| `src-tauri/src/agents.rs`                                   | 模块入口、公共类型                                                  |
| `src-tauri/src/agents/store.rs`                             | `agent-access.sqlite3` 迁移、Agent 行读写、审计追加/查询            |
| `src-tauri/src/agents/registry.rs`                          | 令牌生成与哈希、创建/重置/启停、内存令牌索引                        |
| `src-tauri/src/agents/server.rs`                            | 端口设置、hyper 服务、鉴权、Host/Origin 校验、rmcp `whoami`、运行时 |
| `src-tauri/src/agents/probe.rs`                             | 用 rmcp 客户端对本机服务真实调用 `whoami`                           |
| `src-tauri/src/agents/tests.rs`                             | 上述模块的测试                                                      |
| `src-tauri/src/sources.rs` + `sources/tests.rs`             | 卖家精灵授权与测试连接                                              |
| `src-tauri/src/lib.rs`（改）                                | IPC 命令、`manage`、启动时拉起服务                                  |
| `src/lib/agents.ts`                                         | IPC 封装与类型                                                      |
| `src/lib/agent-snippets.ts` + `.test.ts`                    | 三种客户端 × 两种系统的配置片段                                     |
| `src/components/settings/AgentAccessCard.tsx` + `.test.tsx` | 卡片：服务、Agent 列表、接入配置、最近调用                          |
| `src/components/settings/AgentDialogs.tsx`                  | 新建 Agent、令牌一次性展示、重置确认                                |
| `src/components/settings/SourceSettingsSection.tsx`         | 卖家精灵小节                                                        |
| `src/App.tsx`（改）                                         | 设置页挂载卡片                                                      |
| `docs/agent-access.md` 等                                   | 文档（Task 8）                                                      |

---

### Task 1: 本机接入库与审计

**Files:**

- Modify: `src-tauri/Cargo.toml`（加依赖，见 Global Constraints）、`src-tauri/src/ai.rs`
- Create: `src-tauri/src/agents.rs`、`src-tauri/src/agents/store.rs`、`src-tauri/src/agents/tests.rs`
- Modify: `src-tauri/src/lib.rs`（`mod agents;`）

**Interfaces:**

- Produces:
  - `ai::NamedKeyring { pub service: &'static str }`，实现 `SecretStore`；`KeyringStore` 行为不变（内部可改为委托 `NamedKeyring { service: KEYRING_SERVICE }`）。
  - `agents::{Client, Permission, AgentStatus, Platform}`：serde `rename_all = "kebab-case"`，取值见 Global Constraints；`Platform::current() -> Platform`。
  - `agents::AgentRecord { id: String, name: String, client: Client, platform: Platform, permission: Permission, status: AgentStatus, last_call_at: Option<String>, created_at: String }`（serde camelCase，不含 `token_hash`）。
  - `store::open(dir: &Path) -> Result<Connection, String>`（建库/迁移，`SCHEMA_VERSION: i64 = 1`，高版本返回 `"接入记录文件来自更新版本的 TradeQuill，无法降级打开。"`）。
  - `store::insert_agent(conn: &Connection, row: &NewAgentRow) -> Result<(), String>`，`NewAgentRow { id, name, client, platform, permission, token_ref, token_hash }`。
  - `store::list_agents(conn) -> Result<Vec<AgentRecord>, String>`；`store::agent_hashes(conn) -> Result<Vec<(String /*id*/, String /*hash*/)>, String>`（只含 active）。
  - `store::set_status(conn, id: &str, status: AgentStatus) -> Result<(), String>`；`store::set_token_hash(conn, id, hash) -> Result<(), String>`（两者 `version += 1`、更新 `updated_at`）；`store::touch_last_call(conn, id) -> Result<(), String>`（不改 `version`）。
  - `store::append_audit(conn, entry: &AuditEntry) -> Result<(), String>`，`AuditEntry { agent_id: Option<String>, tool: String, result: AuditResult /* ok|denied|error */, reason: Option<&'static str>, duration_ms: u64 }`；`store::recent_audit(conn, limit: u32) -> Result<Vec<AuditRecord>, String>`，`AuditRecord { at, agent_name: Option<String>, tool, result, reason, duration_ms }`（camelCase，按时间倒序）。

- [ ] **Step 1: 写失败测试**（`agents/tests.rs`，用 `tempfile::tempdir()`）
  - `store_creates_and_reopens_keeping_rows`：`open` → `insert_agent` → 关闭再 `open` → `list_agents().len() == 1`；`PRAGMA user_version == 1`。
  - `store_refuses_newer_schema`：手工把 `user_version` 设为 2 后 `open` 返回含“无法降级”的 Err。
  - `audit_is_append_only`：`append_audit` 后执行 `UPDATE ops_audit_log SET tool='x'` 与 `DELETE FROM ops_audit_log` 均返回 Err，行数不变。
  - `touch_last_call_keeps_version`：`touch_last_call` 后 `version` 不变；`set_status` 后 `version` +1。
  - `agent_hashes_excludes_disabled`。
- [ ] **Step 2: 运行确认失败** `cargo test --manifest-path src-tauri/Cargo.toml agents::tests` → 编译失败/FAIL。
- [ ] **Step 3: 实现**表结构按设计 6.1（`ops_agents`、`ops_audit_log`，触发器 `RAISE(ABORT, 'append-only')`）；迁移在单事务内；id 用 `uuid::Uuid::now_v7()`；时间用 `chrono::Utc::now().to_rfc3339()`；`updated_by` 固定 `"local-user"`。
- [ ] **Step 4: 运行通过** 同上命令 → PASS；`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` 无警告。
- [ ] **Step 5: 提交** `feat(agents): 增加本机接入记录库与只追加审计`

### Task 2: 令牌与 Agent 登记

**Files:**

- Create: `src-tauri/src/agents/registry.rs`
- Test: `src-tauri/src/agents/tests.rs`

**Interfaces:**

- Consumes: Task 1 全部。
- Produces:
  - `registry::TOKEN_SERVICE: &str = "com.tradequill.desktop.agents"`。
  - `registry::TokenIndex`（`Default`，内部 `RwLock<HashMap<String /*hash*/, String /*agent id*/>>`）：`reload(&self, conn) -> Result<(), String>`、`lookup(&self, token: &str) -> Option<String>`（对令牌求 SHA-256 后查表；比较用 `subtle::ConstantTimeEq`）。
  - `registry::NewAgentInput { name: String, client: Client, permission: Permission }`（camelCase）。
  - `registry::CreatedAgent { agent: AgentRecord, token: String }`（camelCase；`token` 仅在此返回）。
  - `registry::create(conn, store: &dyn SecretStore, index: &TokenIndex, input) -> Result<CreatedAgent, String>`
  - `registry::reset_token(conn, store, index, id: &str) -> Result<CreatedAgent, String>`
  - `registry::set_status(conn, index, id, status) -> Result<AgentRecord, String>`
  - `registry::get_token(store, id) -> Result<Option<String>, String>`（供 Task 4 自测）。

- [ ] **Step 1: 写失败测试**（用内存 `SecretStore` 替身；另写一个 `set` 总是返回 Err 的替身）
  - `create_returns_token_once_and_stores_only_hash`：令牌以 `tq_` 开头、长度 46；数据库 `token_hash == sha256_hex(token)`；库文件字节中不含令牌字符串；替身 `get("agent-<id>") == Some(token)`。
  - `create_rolls_back_when_keychain_fails`：Err，且 `list_agents` 为空。
  - `one_active_agent_per_client`：同客户端第二次 `create` 返回 Err（含“已有启用中的”）；停用第一个后可创建；再启用第一个返回 Err。
  - `disable_and_reset_invalidate_old_token_immediately`：`index.lookup(old)` 由 `Some` 变 `None`；重置后新令牌 `Some`。
  - `name_validation`：空名或超过 40 字符 Err。
- [ ] **Step 2: 运行确认失败**。
- [ ] **Step 3: 实现**令牌用 `getrandom::fill` 32 字节 + `base64::engine::general_purpose::URL_SAFE_NO_PAD`；`create` 顺序：生成 → 开事务插行 → 写钥匙串 → 失败则回滚事务 → 提交 → `index.reload`。平台取 `Platform::current()`；名称默认值由前端填，后端只校验。
- [ ] **Step 4: 运行通过** + clippy。
- [ ] **Step 5: 提交** `feat(agents): 支持登记 Agent、一次性令牌与即时停用`

### Task 3: 本机 MCP 服务

**Files:**

- Create: `src-tauri/src/agents/server.rs`
- Test: `src-tauri/src/agents/tests.rs`

**Interfaces:**

- Consumes: Task 1、2。
- Produces:
  - `server::DEFAULT_PORT: u16 = 47823`；`server::AgentSettings { port: u16 }`（camelCase，文件 `agent-settings.json`，读写方式照抄 `search.rs` 的 `load_settings` / `save_settings`，端口须在 1024–65535）。
  - `server::ServiceState`：`Running { port: u16 }` | `Stopped` | `Failed { port: u16, reason: String }`（serde `tag = "kind"`, camelCase）。
  - `server::AgentRuntime`（`Default`，Tauri `manage`）：持有 `TokenIndex`、关停句柄、`ServiceState`。方法：
    - `async fn start(&self, dir: PathBuf) -> ServiceState`（读端口；`tokio::net::TcpListener::bind(("127.0.0.1", port))`；失败为 `Failed { reason: "端口 {port} 被占用，MCP 服务未启动。" }`；成功后 `index.reload`）
    - `async fn stop(&self) -> ServiceState`；`fn state(&self) -> ServiceState`；`fn index(&self) -> &TokenIndex`。
  - MCP 工具 `whoami`（无参数）返回 JSON 文本：`{ "name", "client", "platform", "permission", "server": "TradeQuill <CARGO_PKG_VERSION>" }`。

请求处理顺序（每条请求）：Host 校验 → Origin 校验 → Bearer 令牌 → 查 Agent 状态 → 交给 rmcp `StreamableHttpService`（会话管理用 `LocalSessionManager`）。被拒绝时写审计 `denied`，`reason` 取 `"缺少令牌"` / `"令牌无效"` / `"Agent 已停用"` / `"来源不允许"`，HTTP 401（令牌问题）或 403（来源、停用），正文为固定中文短句。`tools/call` 成功写审计 `ok` 并 `touch_last_call`；工具错误写 `error`。审计和 `touch` 在 `spawn_blocking` 中打开 `store::open(dir)` 执行。

- [ ] **Step 1: 写失败测试**（`#[tokio::test]`，端口用 `0` 让系统分配——为此 `start` 内部用可注入端口的 `start_on(dir, port)`，测试调用它；请求用 `reqwest` 直接发 JSON-RPC）
  - `whoami_end_to_end`：创建 Agent → `initialize` + `notifications/initialized` + `tools/call whoami` → 返回名称一致；审计最新一条 `tool == "whoami"`, `result == ok`。
  - `rejects_missing_wrong_and_disabled_tokens`：三种情况分别 401/401/403，审计各有一条 `denied`，响应体不含所带令牌。
  - `disabled_agent_rejected_on_existing_session`：建立会话后停用，下一次 `tools/call` 被拒。
  - `rejects_foreign_origin_and_host`：令牌正确但 `Origin: https://evil.example` → 403；`Host: evil.example:<port>` → 403。
  - `start_reports_port_in_use`：先占用一个端口，再 `start_on` 该端口 → `Failed`，含“被占用”。
  - `stop_then_start_restores_service`。
- [ ] **Step 2: 运行确认失败**。
- [ ] **Step 3: 实现**用 `hyper_util::server::conn::auto::Builder` + `TowerToHyperService` 承载；关停用 `tokio::sync::watch` 或 `CancellationToken`（rmcp 已依赖 `tokio-util`）。Cargo features：`rmcp = { version = "3.12", default-features = false, features = ["server", "macros", "transport-streamable-http-server", "client", "transport-streamable-http-client-reqwest"] }`（客户端特性供 Task 4、5 使用）。
- [ ] **Step 4: 运行通过** + clippy。
- [ ] **Step 5: 提交** `feat(agents): 本机 MCP 服务与令牌鉴权`

### Task 4: 测试连接（自测客户端）

**Files:**

- Create: `src-tauri/src/agents/probe.rs`
- Test: `src-tauri/src/agents/tests.rs`

**Interfaces:**

- Consumes: Task 2 `get_token`，Task 3 `AgentRuntime::state`。
- Produces: `probe::ProbeReport { name: String, permission: Permission, elapsed_ms: u64 }`（camelCase）；`probe::run(port: u16, token: String) -> Result<ProbeReport, String>`。错误分类文本：`"MCP 服务未启动。"`、`"令牌不匹配，请重置令牌后更新环境变量。"`、`"该 Agent 已停用。"`、`"连接超时。"`。

- [ ] **Step 1: 写失败测试** `probe_success_and_failures`：成功返回名称；停用后返回“已停用”；服务停止后返回“未启动”；错误字符串不含令牌。
- [ ] **Step 2: 运行确认失败**。
- [ ] **Step 3: 实现**用 rmcp 的 `StreamableHttpClientTransport`（reqwest）带 `Authorization` 头，`serve_client` → `call_tool("whoami")` → `cancel`；整体 `tokio::time::timeout(30s)`。按 HTTP 状态码映射分类。
- [ ] **Step 4: 运行通过** + clippy。
- [ ] **Step 5: 提交** `feat(agents): 测试连接真实调用 whoami`

### Task 5: 卖家精灵数据源

**Files:**

- Create: `src-tauri/src/sources.rs`、`src-tauri/src/sources/tests.rs`

**Interfaces:**

- Produces:
  - `sources::ENDPOINT`、`sources::SERVICE = "com.tradequill.desktop.sources"`、`sources::ACCOUNT = "sellersprite"`。
  - `sources::SourceStatus { credential_stored: bool, credential_error: Option<String>, endpoint: &'static str }`（camelCase）。
  - `sources::status(store) -> SourceStatus`；`set_credential(store, key: &str) -> Result<(), String>`（去首尾空白，非空，≤ 512 字符，不含控制字符）；`clear_credential(store) -> Result<(), String>`。
  - `sources::ToolsReport { tool_count: usize, sample: Vec<String> /* 前 8 个名称 */, elapsed_ms: u64 }`；`async fn test(store, endpoint: &str) -> Result<ToolsReport, String>`（生产代码传 `ENDPOINT`，测试传本机假服务地址）。

- [ ] **Step 1: 写失败测试**（本机起一个 rmcp 假服务，暴露两个工具，并校验 `secret-key` 头）
  - `lists_tools_without_calling_any`：返回 `tool_count == 2`；假服务记录到的 `tools/call` 次数为 0。
  - `wrong_key_is_classified`：假服务返回 401 → Err 为 `"卖家精灵授权无效或已过期，请更新授权。"`。
  - `error_text_hides_credential`：假服务 500 且正文回显授权 → Err 不含授权。
  - `no_credential_sends_nothing`：未保存授权 → Err `"尚未保存卖家精灵授权，未发送任何请求。"`，假服务零请求。
- [ ] **Step 2: 运行确认失败**。
- [ ] **Step 3: 实现**rmcp 客户端 + reqwest（`redirect(Policy::none())`、`connect_timeout(10s)`、`timeout(30s)`），只做 `initialize` + `list_all_tools`。状态码映射：401/403 授权，429 额度/限流，5xx 服务不可用，其他网络错误。
- [ ] **Step 4: 运行通过** + clippy。
- [ ] **Step 5: 提交** `feat(sources): 卖家精灵授权保存与工具清单测试`

### Task 6: IPC 与启动接线

**Files:**

- Modify: `src-tauri/src/lib.rs`

**Interfaces:**

- Consumes: Task 1–5。
- Produces（Tauri 命令，前端 Task 7 按此调用）：

| 命令                                                | 参数                              | 返回                                                                                                                                    |
| --------------------------------------------------- | --------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| `agent_overview`                                    | —                                 | `AgentOverview { service: ServiceState, port: u16, platform: Platform, agents: Vec<AgentRecord>, audit: Vec<AuditRecord> /* 20 条 */ }` |
| `start_agent_service` / `stop_agent_service`        | —                                 | `ServiceState`                                                                                                                          |
| `set_agent_port`                                    | `port: u16`                       | `ServiceState`（保存后若运行中则重启）                                                                                                  |
| `create_agent`                                      | `input: NewAgentInput`            | `CreatedAgent`                                                                                                                          |
| `set_agent_status`                                  | `id: String, status: AgentStatus` | `AgentRecord`                                                                                                                           |
| `reset_agent_token`                                 | `id: String`                      | `CreatedAgent`                                                                                                                          |
| `test_agent_connection`                             | `id: String`                      | `ProbeReport`                                                                                                                           |
| `source_status`                                     | —                                 | `SourceStatus`                                                                                                                          |
| `set_source_credential` / `clear_source_credential` | `key: String` / —                 | `()`                                                                                                                                    |
| `test_source_connection`                            | —                                 | `ToolsReport`                                                                                                                           |

- `.manage(agents::server::AgentRuntime::default())`；在 `.setup(|app| …)` 中 `tauri::async_runtime::spawn` 调用 `start(app_data_dir)`，失败只体现在 `ServiceState`。
- 阻塞操作用现有 `settings_blocking`；不使用 `storage_task`（不受业务库锁影响）。

- [ ] **Step 1: 实现并注册命令**（这些命令是薄封装，逻辑测试已在 Task 1–5）。
- [ ] **Step 2: 验证** `cargo fmt --manifest-path src-tauri/Cargo.toml --check`、`pnpm check:rust`、`cargo test --manifest-path src-tauri/Cargo.toml --locked` 全部通过。
- [ ] **Step 3: 提交** `feat(agents): 暴露 Agent 与数据源 IPC 并随应用启动服务`

### Task 7: 设置页「Agent 与数据源」卡片

**Files:**

- Create: `src/lib/agents.ts`、`src/lib/agent-snippets.ts`、`src/lib/agent-snippets.test.ts`、`src/components/settings/AgentAccessCard.tsx`、`AgentAccessCard.test.tsx`、`AgentDialogs.tsx`、`SourceSettingsSection.tsx`
- Modify: `src/App.tsx:835-839`（在 `SearchSettingsCard` 之后挂 `<AgentAccessCard />`）

**Interfaces:**

- Consumes: Task 6 命令表（TS 类型与 Rust camelCase 字段一一对应；`agents.ts` 写法照 `src/lib/search.ts`，非 Tauri 环境抛“当前为界面预览…”）。
- Produces: `agentSnippets(input: { client: Client; platform: Platform; port: number }): { envStep: string; registerStep: string; configFile?: { path: string; body: string } }`。

片段内容（端口替换为实际值，令牌一律写 `<创建时显示的令牌>` 占位）：

- envStep macOS：`echo 'export TRADEQUILL_TOKEN_CLAUDE="<创建时显示的令牌>"' >> ~/.zshrc`；Windows：`[Environment]::SetEnvironmentVariable('TRADEQUILL_TOKEN_CLAUDE', '<创建时显示的令牌>', 'User')`（变量名随客户端）。
- Claude Code：`claude mcp add --transport http --scope user tradequill http://127.0.0.1:<port>/mcp --header 'Authorization: Bearer ${TRADEQUILL_TOKEN_CLAUDE}'`（Windows 下把单引号外层改为 PowerShell 可用的写法，并保持 `${…}` 字面量不被 shell 展开）。
- Codex：`codex mcp add tradequill --url http://127.0.0.1:<port>/mcp --bearer-token-env-var TRADEQUILL_TOKEN_CODEX`；`configFile = { path: "~/.codex/config.toml", body: "[mcp_servers.tradequill]\nurl = \"http://127.0.0.1:<port>/mcp\"\nbearer_token_env_var = \"TRADEQUILL_TOKEN_CODEX\"\n" }`。
- DeepSeek Harness：`registerStep` 为说明“合并到 `$DSH_HOME/cordis.patch.yml`，不要覆盖已有内容”，`configFile.body` 为设计文档 6.4 的 Cordis 条目（`serverName: tradequill`、`transport: streamable-http`、`url`、`headers.Authorization: !!js` 读 `process.env.TRADEQUILL_TOKEN_DSH`）。

- [ ] **Step 1: 写失败测试**
  - `agent-snippets.test.ts`：`never_contains_token_like_text`（所有 3×2 组合的输出不匹配 `/tq_[A-Za-z0-9_-]{10,}/`）；`uses_per_client_env_var`；`uses_port`；`claude_uses_user_scope`。
  - `AgentAccessCard.test.tsx`（mock `@/lib/agents` 与剪贴板）：
    - `shows_running_service_and_empty_agent_list`（“运行中”、地址文本、空态“还没有登记的 Agent”）。
    - `failed_service_shows_reason_and_port_entry`。
    - `create_shows_token_once`：创建后弹窗显示令牌与“关闭后无法再次查看”；关闭后页面任何地方都不再包含该令牌。
    - `switching_client_tab_changes_snippet`。
    - `test_connection_shows_result_and_error`。
    - `source_section_never_echoes_credential`：输入授权保存后输入框清空，只显示“已保存授权”。
    - `usage_shows_not_connected`：显示“未接入（#63）”。
- [ ] **Step 2: 运行确认失败** `pnpm test -- src/lib/agent-snippets.test.ts src/components/settings/AgentAccessCard.test.tsx`。
- [ ] **Step 3: 实现**版式按设计 6.7；弹窗用 `radix-ui` 的 `Dialog`（参照 `src/components/ui/unsaved-changes.tsx`）；复制用 `@tauri-apps/plugin-clipboard-manager` 的 `writeText`；组件、配色、间距遵循 `DESIGN.md` 与 `SearchSettingsCard`。
- [ ] **Step 4: 运行通过**，再跑 `pnpm format:check`、`pnpm build`、`pnpm test`。
- [ ] **Step 5: 提交** `feat(settings): 增加 Agent 与数据源设置卡片`

### Task 8: 文档与 Issue

**Files:**

- Create: `docs/agent-access.md`（现行行为、数据流、存储、限制、未完成项，写法参照 `docs/ai-settings.md`）
- Modify: `docs/backup-restore.md` 第 2 节表格（`agent-access.sqlite3`、`agent-settings.json`：不纳入，本机接入状态）；`docs/amazon-ops/技术方案.md` 7.5 节（DeepSeek Harness、按客户端环境变量、卖家精灵设置、本机库）；五份需求文档与技术方案抬头版本号 +1、日期 2026-12-01，总览第 14 节加一行变更记录；`CHANGELOG.md`；`README.md` / `README.en.md` 的功能列表如有设置页清单则补一行。

- [ ] **Step 1: 写文档**，`pnpm format:check` 通过。
- [ ] **Step 2: Issue**：`gh issue edit 76` 把 `TRADEQUILL_TOKEN` 验收条款改为按客户端分开的三个变量并注明 2026-12-01 用户确认；在 #62 留言说明两张表已在本机文件实现及原因（用 `--body-file` 临时文件）。
- [ ] **Step 3: 提交** `docs(agents): 记录 Agent 接入与卖家精灵设置`

### Task 9: 桌面验收

- [ ] **Step 1** `pnpm desktop:dev` 启动；设置页检查浅色/深色、900×600、仅键盘完成“新建 Agent → 复制令牌 → 复制配置 → 测试连接”；加载、空列表、服务失败（先用别的进程占 47823）三种状态截图。
- [ ] **Step 2** 真实客户端：Claude Code 和 Codex 各按片段配置后调用 `whoami`，记录客户端版本与 macOS 版本；DeepSeek Harness 未安装则在 PR 中记为未验证。
- [ ] **Step 3** 卖家精灵：由用户在界面里自己粘贴授权（Agent 不代填密钥），点测试连接，记录工具数量。
- [ ] **Step 4** 关停应用后 `lsof -iTCP:47823` 无监听；重启应用后 Agent 与审计保留。
- [ ] **Step 5** 结果写入 PR 的验证与界面证据小节；Windows 未实测的项列为未验证。
