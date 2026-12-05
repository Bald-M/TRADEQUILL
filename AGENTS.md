# TradeQuill Agent 约定

## 自动开发与交付

代码项目的代码、配置或项目文档修改任务开始前，读取并遵循 `~/.codex/skills/automatic-dev-delivery/SKILL.md`，先建立任务分支，再完成实现、验证、本地审查、PR、CI、获授权合并及本地同步清理。该技能记录用户的默认交付授权；当次用户限制优先。纯问答、只读审查、技能安装和临时产物生成不触发发布。

本仓库目录由 Windows 和 Mac 通过同步软件共享。文档和配置中写仓库相对路径，个人工具写 `~/` 开头的路径，不写盘符或用户名路径。

开始时检查工作区、分支和远端；没有远端时完成本地验证与提交，明确报告远端交付不可用，不自行创建远端。保留用户已有修改和其他任务提交。

## 项目上下文

- 设计或修改界面时先阅读 `DESIGN.md`，遵循视觉、交互与状态规范，并区分当前实现和后续要求。
- 开始实现前阅读 `README.md`；涉及产品范围时阅读 `docs/bootstrap.md`；需要已有验证证据时阅读 `docs/validation.md`，区分历史结果与本次验证。
- TradeQuill 是面向 Windows/macOS 的本地优先外贸桌面应用。业务数据经 Rust IPC 访问本地 SQLite；浏览器预览不能替代桌面验收。
- 数据边界：客户、询盘、报价、样品、订单等个人业务数据只存本机；成员间交接只能在设置页手动加载数据库文件（只读复制、替换前备份），不做自动同步，应用不直接打开共享位置的数据库。亚马逊运营模块的团队数据经团队服务器同步，服务器是权威来源，本机 SQLite 做缓存和离线待发队列；同步、冲突与任务租约按 `docs/amazon-ops/技术方案.md` 第 5 节实现。
- AI 接入：模型服务由用户自行配置（Anthropic 或 OpenAI 兼容接口），外部 Agent 经本地 MCP 服务接入，两者调用同一工具注册表。成本、费率、筛选结果等关键数字由平台计算，模型只提交原始数据和文字；发给模型的内容限于用户选定的资料。
- 模型、数据源和团队账号的密钥存系统钥匙串，日志、文件和同步数据里只出现引用。保持无遥测。
- 业务占位页只有实现并验证后才能描述为可用功能。

## 修改与验证

- 依赖版本、脚本和构建配置以 `package.json`、`pnpm-lock.yaml`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock` 和 `src-tauri/tauri.conf.json` 为准；按锁文件安装依赖。
- 修改前端时运行相关类型检查、格式检查与构建；修改 Rust 时运行格式检查、Clippy 及相关测试。具体命令查阅 `package.json` 和 `.github/workflows/check.yml`。纯文档修改检查格式、引用和事实一致性。
- 修改界面时检查浅色/深色主题、最小窗口尺寸、键盘操作，以及相关加载、空状态和失败状态。
- 修改数据库时验证迁移事务、重复启动保留数据及高版本 schema 拒绝降级；保持前端只能调用明确的业务 IPC，避免暴露任意 SQL 或路径访问能力。
- 修改桌面打包时区分前端构建、原生编译和安装包生成；分别记录平台与架构。未执行的平台构建、安装和签名不能标记为已验证。

## 技能与需求记录

- 创建或改名 Issue 必须按 [Issue 格式](docs/agents/issue-tracker.md#格式必须遵守)：标题 `[类型][优先级] 领域：简述`。
- 用户调用 ask-matt 时读取 `~/.codex/skills/ask-matt/SKILL.md`，按任务选择其中的流程；修改本文件时读取 `~/.codex/skills/writing-for-agents/SKILL.md`。
- 需求来源优先使用当次用户指令及明确关联的规格。需要引入 issue tracker、`CONTEXT.md` 或 ADR 布局时，按 `setup-matt-pocock-skills` 完成配置；配置前不假定这些文件或服务存在。
- 交付说明包含变更、实际验证结果和未完成项；远端交付适用时附 PR 与合并结果。

## Agent skills

### Issue tracker

创建、拆分或更新需求时，使用 GitHub Issues，按 [Issue tracker](docs/agents/issue-tracker.md) 查重、发布并核对阻塞关系；每个 Issue 独立成单，不建父子单。

### Triage labels

判断任务分流与实施就绪状态时，使用 [分流标签](docs/agents/triage-labels.md) 的标准角色和条件。

### Domain docs

领域建模及工程流程探索使用单一上下文；读取规则与文档布局见 [领域文档](docs/agents/domain.md)。
