<div align="center">
  <img src="./docs/assets/tradequill-brand-mark.svg" width="132" alt="TradeQuill 图标">

  <h1>TradeQuill</h1>

  <p>
    本地优先的个人外贸桌面工作台，面向 Windows 和 macOS。<br>
    逐步整理客户资料、业务跟进和本地数据。
  </p>

  <p>
    <a href="#当前范围">当前范围</a> ·
    <a href="#开发环境">快速开始</a> ·
    <a href="#项目结构">项目结构</a> ·
    <a href="#本地数据">本地数据</a> ·
    <a href="#安全与扩展边界">安全</a> ·
    <a href="DESIGN.md">设计文档</a> ·
    <a href="CONTRIBUTING.md">参与贡献</a> ·
    <a href="CHANGELOG.md">更新日志</a> ·
    <a href="#许可证">许可证</a>
  </p>

  <p>
    <a href="LICENSE"><img src="https://img.shields.io/badge/LICENSE-APACHE%202.0-06b6d4?style=for-the-badge&amp;labelColor=525252" alt="许可证：Apache 2.0"></a>
    <img src="https://img.shields.io/badge/VERSION-0.0.1-0284c7?style=for-the-badge&amp;labelColor=525252" alt="版本：0.0.1">
    <img src="https://img.shields.io/badge/STATUS-IN%20DEVELOPMENT-16a34a?style=for-the-badge&amp;labelColor=525252" alt="状态：开发中">
  </p>
  <p>
    <img src="https://img.shields.io/badge/DESKTOP-macOS%20%7C%20Windows-a3aab8?style=for-the-badge&amp;labelColor=525252" alt="桌面平台：macOS 和 Windows">
    <img src="https://img.shields.io/badge/STACK-Tauri%20%7C%20React-06b6d4?style=for-the-badge&amp;labelColor=525252" alt="技术栈：Tauri 和 React">
    <img src="https://img.shields.io/badge/DATA-Local%20%7C%20SQLite-6366f1?style=for-the-badge&amp;labelColor=525252" alt="数据：本地 SQLite">
  </p>

  <p>
    <strong>简体中文</strong> · <a href="README.en.md"><code>English</code></a>
  </p>
</div>

## 当前范围

TradeQuill 已提供第一条本地业务主线：客户档案、询盘统一归档与四维组合筛选、报价历史、样品进度历史，以及跟进日历、今日/逾期待办和每日系统提醒。完整规则见 [客户与跟进工作流](docs/customer-workflow.md)。产品档案与轻量知识库支持维护参数、MOQ、交期，录入文本/FAQ、预览导入 TXT/Markdown/含文本 PDF，以及本地检索和版本管理，见 [产品与知识库](docs/catalog-workflow.md)。问答草稿可按所选产品本地查找资料、引用原文，或单独审阅并发送已选片段生成模型预览，再人工编辑与保存，见 [取材与草稿规则](docs/knowledge-answers.md)。竞品对比可手动整理本方产品与竞品的逐格来源、由平台判断价格是否同口径可比并本地保存报告；竞品可用公开搜索取证（只发送用户确认的语句，不打开网页，摘要作为带出处的证据）；可选让已配置的模型根据已保存的单元格起草差异总结，每条结论须引用单元格，采用后再人工编辑，见 [竞品对比规则](docs/competitor-analysis.md)。

供应商、结构化报价/PDF、订单、成本利润与期间统计见 [交易业务工作流](docs/commerce-workflow.md)。产品与知识库和交易共用产品档案。

数据管理提供完整备份的创建、校验与整体恢复；CSV / Excel 导入导出仍未实现。第一版不接入 AI、云端同步、遥测或远程字体，不需要数据库服务器；完全退出应用后不会在后台发送提醒。

后续版本在设置页增加可选的 AI 模型服务（DeepSeek、ChatGPT/OpenAI、Claude/Anthropic 三家厂商，分页签保存各自 API Key 并从厂商模型列表中选择模型），默认关闭，目前提供模型配置、凭据保存、连接测试与知识问答的可选模型预览，以及独立启用的 Brave Search API 搜索连接测试（固定公开查询，展示真实来源摘要，不读取网页正文）。客户管理中的「线索智搜」可按产品、国家、买家类型生成可编辑的搜索语句（条件可选由模型从一句话描述中整理，采用后才填入表单），经 Brave 搜索公开企业，按网站归组、与已有客户查重，确认企业名称后保存到本地线索池；搜索结果只在本次运行中临时显示、不写入数据库，不读取网站、不自动建客户，见 [线索智搜规则](docs/lead-search.md)。线索池中的线索可按公开规则评估（匹配度与证据充分度分开、每项附来源），记录人工优先级，确认后关联或创建客户；证据只来自用户核实后补充的来源，可选让模型根据这些来源列出待核实事项（逐字摘录、不打分、不做跟进决定），采用后与人工备注分开保存，见 [线索评估规则](docs/lead-evaluation.md)。竞品对比可另行启用网页读取（默认关闭），按用户填写的网址读取一个公开网页的文字并引用原文。竞品公开搜索只用来找企业和网页，结果不保存也不能直接引用，真实 Brave 搜索尚待验收；网页读取已在 macOS 用公开示例页面实测，真实竞品材料的系统效果与 Windows 原生界面仍待验收，见[网页读取验收](docs/validation/issue25-page-reading.md)；模型问答、竞品总结、线索核实要点与智搜条件整理的效果尚待系统验收。侧栏「AI 对话」可在已配置的 DeepSeek、ChatGPT、Claude 之间切换模型多轮提问，回复流式显示，可停止、重新生成和复制；只发送输入内容和本会话历史，会话记录只存本机，见 [AI 服务设置](docs/ai-settings.md#ai-对话的数据流)。客户管理中的「沟通分析」可粘贴一段对话，由模型整理带原文引用的客户诉求和待澄清问题，内容不写入磁盘，见 [沟通分析](docs/conversation-analysis.md)。数据流与限制见 [AI 服务设置](docs/ai-settings.md)。

亚马逊运营侧栏的「Agent 与数据源」页提供外部 Agent 接入：登记 Claude Code、Codex、DeepSeek Harness，经本机 MCP 服务（仅监听 127.0.0.1，目前只有 `whoami`）和复制式配置片段连接，并可保存卖家精灵 MCP 授权做连接测试；真实客户端连接待桌面验收，见 [Agent 接入](docs/agent-access.md)。

## 开发环境

- Node.js 22.12+（推荐 Node.js 22 LTS）、pnpm 11.19.0。
- Rust stable，包含 rustfmt 和 clippy。
- macOS：Xcode Command Line Tools (`xcode-select --install`)。
- Windows：Microsoft C++ Build Tools（Desktop development with C++）、WebView2。
- 各平台原生构建；在 Windows 上构建 Windows 安装包，在 macOS 上构建 macOS 包。
- 跨平台远端打包需要已登录的 [GitHub CLI](https://cli.github.com/) (`gh auth login`)。

详细依赖见 [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/)。

```sh
pnpm install --frozen-lockfile
pnpm desktop:dev
```

`pnpm dev` 仅用于开发时预览界面，会明确提示无法连接桌面数据库。正式产品是 Tauri 桌面应用，不部署网站。

## 常用命令

```sh
pnpm typecheck
pnpm format:check
pnpm build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
pnpm check:rust
pnpm desktop:build
pnpm desktop:build:all
```

`pnpm desktop:build` 在当前平台构建，默认将产物写入 `src-tauri/target/release/bundle/`；显式传入 `--target <目标>` 时，产物位于 `src-tauri/target/<目标>/release/bundle/`。`pnpm desktop:build:all` 会触发 [GitHub Actions 打包工作流](.github/workflows/package.yml)，并行构建 Windows x64、macOS Apple Silicon 和 macOS Intel 安装包；命令会等待工作流完成，再将全部产物下载到 `release/<run-id>/`。当前分支必须已推送到 GitHub。

远端包用于开发验证：Windows 包尚未签名，macOS 包使用临时签名但尚未公证，也未配置自动更新或在线发布。

Tauri 的 Rust 核心与前端 API 固定在 2.11 系列，间接依赖以 `Cargo.lock` 为准。升级时一并验证 Tauri core/runtime/macros/build/codegen/utils，不要单独删除锁文件或只升级其中一个包。

添加 shadcn 组件：

```sh
pnpm exec shadcn add input dialog table
```

## 项目结构

- `src/App.tsx`：桌面导航、首页、业务状态加载与设置。
- `src/components/business/`：客户卡片、询盘/报价/样品表单、跟进待办与日历界面。
- `src/components/catalog/`：产品档案、知识录入预览、版本、本地检索、人工问答草稿与竞品对比界面。
- `src-tauri/src/catalog.rs`：产品和资料校验、受控 PDF 解析、原件副本与版本管理。
- `src/components/ui/`：shadcn 组件源代码，可以按项目需要维护。
- `src/hooks/`：界面状态逻辑。
- `src/lib/workspace.ts` 与 `src/lib/business.ts`：类型明确的 Tauri IPC 边界，浏览器预览不伪造数据库状态。
- `src-tauri/src/storage.rs`：应用目录、SQLite 事务迁移、业务校验和持久化。
- `src-tauri/src/storage/commerce/`：产品、报价、订单、定点计算与统计。
- `src-tauri/src/quote_pdf.rs`：从交易快照生成离线中文/英文 PDF。
- `src-tauri/amazon-ops/`：亚马逊运营的本机存储与审计。
- `src-tauri/src/lib.rs`：异步桌面命令，磁盘操作在阻塞任务池执行。
- `.github/workflows/package.yml`：Windows/macOS 安装包矩阵构建与产物上传。
- `scripts/build-desktop-all.mjs`：触发远端打包、等待结果并下载全部产物。
- `docs/bootstrap.md`：本次框架范围与验收方式。

## 本地数据

Tauri 按 `com.tradequill.desktop` 标识确定应用数据目录，设置页显示实际路径：

- macOS：`~/Library/Application Support/com.tradequill.desktop/`。
- Windows：`%APPDATA%/com.tradequill.desktop/`。

目录内包含 `tradequill.sqlite3`、`attachments/`，以及加载数据库时生成的 `safety-backups/`（恢复前安全备份，`.tqbackup` 格式的未加密完整副本，保留最近 3 份）。schema 15 保留客户、询盘、报价、样品进度、跟进任务和每日提醒去重记录，包含产品档案、轻量知识库、供应商、报价版本、订单及成本历史，并追加独立保存的问答与引用快照、竞品对比报告，以及线索池、线索评估、人工复核、模型核实要点与客户关联；读取的网页正文快照也保存在本机；线索和竞品的公开搜索结果不保存（schema 14 删除了之前保存的搜索结果并覆写其占用的空间；升级前已有的备份文件仍含旧结果，需要时自行删除）。AI 对话的会话与消息（schema 15 新增）也保存在本机。亚马逊运营的任务、证据、指标、参数、计算记录与审计表已建立但尚无界面使用，见 [运营本机存储](docs/amazon-ops-storage.md)。知识资料原件、解析文本与版本保存在 SQLite 中，未改变的内容由版本共享引用，元数据修订不重复占用内容容量；资料删除只清除无引用内容。存储、迁移与回退规则见 [内容复用方案](docs/knowledge-content-storage.md)。迁移通过事务和 `PRAGMA user_version` 控制；高于当前支持版本的数据会被拒绝，不做降级覆盖。再次启动不会清空数据。当前数据库没有应用层加密。

主题偏好存于本机 WebView localStorage，不纳入备份；业务数据只经 Rust 访问 SQLite。完整备份使用 `.tqbackup`，包含数据库和 `attachments/`，覆盖客户、交易、资料原件、版本与提醒去重记录，不包含系统钥匙串中的密钥。CSV / Excel 导出不能替代完整备份。

在「数据管理」中：

- **创建备份**：通过系统保存对话框选择应用数据目录之外的位置，完成写入和校验后显示文件名、大小、schema 与创建时间。备份不加密，包含全部客户与业务资料，请存放在可信位置。
- **校验备份文件**：选择 `.tqbackup`，检查完整性、清单与数据库版本；只读校验，不替换本机数据。
- **从备份恢复**：先查看创建时间、来源平台、版本及备份与当前数据数量。确认「替换为此备份」后，先生成并校验安全备份，再整体替换本机数据库与附件；不合并数据。低版本在暂存副本升级，高版本拒绝并提示升级应用。取消选择或确认不会替换数据。

备份操作期间暂停业务导航与编辑入口；恢复成功后重新连接并刷新各工作区，无需重启。若恢复成功但读取失败，只重试连接，无需再次恢复。失败原因与 Rust 返回的安全备份文件名会保留在界面。设置页显示实际安全备份目录、上次中断提示与 `.restore-previous/` 遗留副本；遗留副本只在明确确认后清理。安全备份保留最近 3 份，不提供定时备份或加密。操作边界见 [实施规格](docs/backup-restore.md)，实际平台证据与未完成项见 [验收记录](docs/validation.md)。

交出数据的一方先完全退出 TradeQuill，再把 `tradequill.sqlite3` 复制到项目根目录或 NAS，避免复制到写了一半的文件。接收方在设置页「加载数据库文件」选择这个文件。应用先把所选文件按字节复制到本机暂存目录（旁边有未完成的 `-journal`/`-wal` 写入记录时拒绝），只在本机副本上校验完整性、TradeQuill 标识和 schema 版本并迁移，然后先为本机数据生成并校验安全备份，再用带恢复日志的改名替换本机数据库和附件目录；替换失败时回滚到原数据；若回滚未完成，会停止数据访问并提示重启恢复。替换中途退出的话下次启动自动回滚并提示。加载和重新连接期间暂停业务导航，并发业务命令会提示稍后重试。请选择应用数据目录之外的数据库副本。所选文件不会被修改，也不会自动同步；对方之后的改动需要重新加载。

## 安全与扩展边界

生产 CSP 只允许本地资源和 Tauri IPC，未授予前端任意文件访问或 SQL 执行权限。后续增加业务模块时，用明确的 Rust 命令暴露能力，不向界面暴露任意 SQL 或任意路径读写。

项目托管于 [Bald-M/TRADEQUILL](https://github.com/Bald-M/TRADEQUILL)，配置了双平台检查与安装包构建工作流。发布签名、Windows 实机验收和正式分发仍需后续完成。

## 参与贡献

开发流程、检查要求和问题反馈方式见 [贡献指南](CONTRIBUTING.md)。

## 许可证

本项目基于 [Apache License 2.0](LICENSE) 许可。
