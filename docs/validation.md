# 框架验收记录

环境：macOS Apple Silicon；Node 22.22.2、pnpm 11.19.0、Rust 1.98.0。

本页按阶段保留历史证据。开头的框架结果与待办对应最初框架版本；后续功能以各 Issue 节注明的候选版本和实际平台为准。完整备份恢复的最终候选及安装包结果见下方 #40 节。

增量记录：[Issue #17 当前关闭证据与线索输入保护](validation/issue17.md)及 [2026-12-06 真实模型固定案例](validation/issue17-model.md)（包含竞品模型总结误判修复与复测；Brave 与 Windows 原生验收仍缺）；[Issue #24 本地取材与人工问答草稿](validation/issue24.md)；后续 [可选模型预览](validation/issue24-model.md) 单独记录回环、桌面与真实服务边界。[Issue #25 竞品对比本地人工阶段](validation/issue25.md)与[网页读取整合验收](validation/issue25-page-reading.md)分开记录（不代表真实搜索取证或模型总结的整体验收已完成）。[Issue #21 线索智搜](validation/issue21.md)（未做真实 Brave 搜索；桌面与真实模型只做了部分检查）。[Issue #22 线索评估与转为客户](validation/issue22.md)包含 macOS 合成案例的输入保护、目标筛选与损坏评估恢复；真实搜索和 Windows 桌面仍未验收。[Issue #30 切换页面时保护未保存输入](validation/issue30.md)。[Issue #65 运营界面骨架](validation/issue65.md)（macOS 与 Windows 桌面已验收）。[Issue #19 沟通分析](validation/issue19.md)（Windows 桌面与 DeepSeek 真实模型验收；英文月份日期被拒见 #156）。[Issue #66 选品任务看板](validation/issue66.md)（macOS 桌面已验收，含 2026-12-11 补测；Windows 实机未做）。[Issue #138 AI 对话](validation/issue138.md)（macOS 桌面与 DeepSeek、OpenAI 真实对话已验收，Claude 由用户实测通过；Windows 实机用 DeepSeek 验收）。

## 已通过

- `pnpm install --frozen-lockfile`：锁定依赖安装。
- `pnpm build`：TypeScript（应用及 Vite 配置）检查和 Vite 生产构建。
- `pnpm format:check`、`cargo fmt --manifest-path src-tauri/Cargo.toml --check`。
- `pnpm check:rust`：Clippy 全目标，警告视为错误。
- `pnpm tauri build --debug --bundles app`：生成本机可启动的 macOS `.app` 调试包。
- 实际 `.app` 启动，SQLite 初始化成功；设置页显示真实数据目录、附件目录和 schema 版本 1。
- SQLite `integrity_check` 为 `ok`；退出并重新启动应用后，数据库 SHA-256 未变，主题偏好保留。
- 界面预览在 1280 和 900×600 尺寸检查；导航、业务占位说明、浅/深主题、浏览器环境提示及重试正常，控制台无 error/warn。
- 键盘 Tab 可到达主题按钮；提供跳到主要内容链接和减弱动态效果样式。
- Standards 与 Spec 两项独立静态审查：初始候选均无发现，依赖修正后做增量复审。
- [GitHub Actions 桌面检查](https://github.com/Bald-M/TRADEQUILL/actions/runs/36310571742)：Windows 与 macOS 的格式、前端构建、Rust 格式、Clippy 及 Tauri 无安装包构建全部通过。
- `pnpm desktop:build:all --ref main`：[首次远端安装包构建](https://github.com/Bald-M/TRADEQUILL/actions/runs/36310990140)成功生成并下载 Windows x64 的 MSI/NSIS、macOS Apple Silicon DMG 和 macOS Intel DMG。

## 依赖修正

初始模板解析出了 Tauri 2.12 Rust 核心，但 npm API 仍为 2.11，打包器拒绝这一组合。只降级核心仍会混入不兼容的 2.12 runtime，编译失败。最终使用 2.11 系列 core/runtime，配套 2.6.3 build/macros/codegen 和 2.9.3 utils，已记录在 Cargo.lock。

## 尚未验证或未实现

- Windows 与 macOS 安装包的实机安装和启动验收；当前仅记录 macOS Apple Silicon 调试 `.app` 的实机运行结果。
- Windows 签名、macOS 正式签名与公证、正式分发、自动更新。
- 业务数据导入导出及完整备份恢复。
- 框架验收时 ask-matt 尚未配置；2026-10-04 已补齐 [Issue tracker](agents/issue-tracker.md)、[分流标签](agents/triage-labels.md) 和 [领域文档读取规则](agents/domain.md)。这不代表相关功能需求已实现。

## 客户业务闭环验收（Issue #3）

环境：macOS Apple Silicon；2026-09-27，在隔离的应用标识和数据目录中执行，验收后将临时数据与应用包移入废纸篓。

### 自动验证

- `pnpm test`：Vitest 通过 6 个测试文件、19 个测试，覆盖产品名归一化、询盘组合筛选、筛选后的详情一致性、筛选与编辑记录切换、表单及任务状态写入成功但刷新失败时的集成恢复和重复提交防护、跨日任务重分组、并发提醒检查合并、通知投递成功/失败时的去重语义、待办日期分组，以及客户表单校验和成功提交。
- `pnpm typecheck`、`pnpm build`：TypeScript 检查与 Vite 生产构建通过。
- `cargo test --manifest-path src-tauri/Cargo.toml`：6 个存储层测试通过，覆盖完整业务闭环与重复启动、跨客户引用拒绝、样品状态与日期约束、每日提醒去重、高版本 schema 拒绝降级。
- `cargo fmt --manifest-path src-tauri/Cargo.toml --check`、`pnpm check:rust`：Rust 格式和 Clippy 全目标检查通过。
- `pnpm tauri build --debug --bundles app`（使用隔离的验收应用配置）：macOS Apple Silicon 调试 `.app` 构建通过。

### 实际桌面验收

- 创建客户、询盘（两个产品）、USD 报价、样品和当日跟进；客户详情的询盘、报价、样品与待办页签均同步展示。
- 全局业务页显示当日任务和日历日期；完成任务后“今日”从 1 变为 0，“已完成”变为 1，日历条目同步为完成状态。
- 关闭并重新打开 `.app` 后，客户、询盘、报价、样品和已完成任务均保留；设置页显示隔离数据目录和 schema 版本 2。
- 在浅色和深色主题、1280×820 和最小窗口 900×600 下检查客户与全局业务界面，无横向溢出；键盘 Tab 焦点可见。

### 本次未验证

- Windows 实机运行与安装包安装。
- macOS 系统通知权限提示和通知投递未在人工验收中触发；提醒的到期判定、每日一次去重和 IPC 已由自动测试及本机构建覆盖。

## 产品、报价、订单与经营统计验收（Issue #10，子任务 #11–#16）

日期：2026-10-03 至 2026-10-04；macOS Apple Silicon。使用独立验收应用标识和 SQLite 目录，仅录入虚构的 QA 客户、产品及供应商。实现候选 `a62c155`，随后补充最小窗口滚动条修复和验收测试。以下是整合主分支前的历史结果；最终 schema 4 及共用产品、控件的验证见文末「Issue #10 主分支整合验收」。

### 自动验证

- `pnpm test`：7 个测试文件、32 项通过。新增覆盖精确小数字符串、内部备注隔离、保存失败保留输入、保存成功后只重试刷新、供货编辑双向档案切换保护、订单版本冲突的显式核对与重试，以及统计加载/失败/重试。
- `pnpm format:check`、`pnpm build`、`cargo fmt --manifest-path src-tauri/Cargo.toml --check`、`pnpm check:rust` 通过。
- `cargo test --manifest-path src-tauri/Cargo.toml --locked`：18 项通过，覆盖 schema 2 兼容、schema 3 事务回滚、重复启动及高版本拒绝；目录唯一性和归档；旧报价显式补全与不可变修订；并发转单去重、取消重开与审计快照；参考价格变更隔离；金额舍入、JPY、外币汇率、缺失成本、零收入、负利润及分币种日期边界统计。
- `pnpm tauri build --debug --bundles app --config <隔离验收配置>`：生成并启动本机 macOS Apple Silicon 调试 `.app`。分别使用 1280×820、900×600 配置，不修改正式应用标识。
- PDF 自动回归生成单页与四页中文长资料样例，逐页渲染检查未见重叠、截断或乱码；提取文本核对中文、金额与内部信息排除。包含不支持字符、非 PDF 后缀、目标目录不存在及原文件保留检查。

### 实际桌面链路

1. 创建客户 QA Demo Buyer、产品 QA-001（中文名、容量 300 ml、MOQ 100、确认后 7–14 天）和供应商 QA Supply。供应商关联产品，保存 USD 2.5000 参考单价与 2026-10-03 日期；失败后输入保留，补齐后成功重试。
2. 从产品档案选品，输入数量 100、单价 5.1250、客户运费 10、有效期和双语抬头/条款。Rust 保存 `QT-000001-R1`，行金额 512.50、总额 USD 522.50。
3. 通过原生保存对话框取消 PDF 导出，显示取消反馈；重试成功导出 PDF。文本核对中文、数量、单价及总额，与页面一致，不包含产品内部备注、供应商或订单成本。
4. 从报价版本创建 `SO-000001`，确认订单后销售信息冻结。未录入成本时显示待补全、待计算，没有把未知成本视作零。
5. 调用供货参考价生成 USD 250.00 的待确认采购草稿，核实金额后确认，并录入 USD 20.00 实际运费。明确其余费用为零、成本完整后保存：总费用 270.00、利润 252.50、利润率 48.33%。
6. 统计 2026-10-01 至 2026-10-04，纳入 1 单，USD 收入 522.50、利润 252.50；点击成本完整分组下钻，再打开构成订单，金额完全一致。
7. 多次退出并重新打开 `.app`，客户、目录、供货关联、报价、订单状态与成本保留。SQLite schema 为 3，`integrity_check` 为 `ok`，订单审计包含创建、确认与成本更正三次快照。
8. 浅色/深色及 900×600 最小窗口检查通过；修复页面最小宽度与系统滚动条叠加造成的横向滚动。Tab 可到达归档复选框，Space 可切换，Tab/Enter 可打开产品表单，焦点可见。重复编号的错误提示清晰且输入保留。统计加载状态由延迟 IPC 的前端测试覆盖。

### 截图与审查

仅含虚构验收数据，原生 WebView 截图使用 Retina 像素尺寸（像素宽高均为逻辑窗口尺寸的 2 倍）。

- [浅色空状态](validation/issue10/empty-light.png)
- [深色订单利润](validation/issue10/order-dark.png)
- [统计和下钻](validation/issue10/report-dark.png)
- [900×600 深色与键盘焦点](validation/issue10/minimum-dark-keyboard.png)
- [900×600 浅色失败输入保留](validation/issue10/minimum-light-failure.png)

Standards 与 Spec 两项独立审查及修复复审通过：修复供货表单跨档案保留旧上下文、订单版本冲突缺少恢复入口，以及确认状态恢复边界。仓库自动审查指出的旧报价重复转换已通过前端入口约束与后端并发事务保护修复，新增并发转换测试。macOS 调试包内核对字体许可证及来源说明随包分发。最小窗口样式与本节记录另作增量审查。

### 本次未验证与边界

- Windows 实机操作、原生保存对话框和安装包安装；macOS Intel 实机运行。跨平台 CI 编译/测试结果以 PR 当前 head 的检查记录为准。
- 正式签名、公证、发行安装包及自动更新。
- 本次利润是经营测算，未实现退款退货、现金流、完整会计、库存或采购单；无在线汇率、云同步、AI 或自动对外发送。
- schema 3 不支持原地降级。升级前备份完整应用数据目录；需要回退旧版本时恢复升级前备份，不修改 `user_version` 绕过保护。

## 统一 Select 阶段验收（Issue #26，客户与跟进部分）

环境：macOS Apple Silicon，2026-10-04；候选提交 `10a6580`。使用独立应用标识和数据库目录的调试 `.app`，只使用合成记录。产品知识库四个下拉等待 #11/#23 合入目标分支后继续迁移，本节不代表整个 #26 已完成。

### 自动验证

- `pnpm typecheck`、`pnpm format:check`、`pnpm build`：通过。
- `pnpm test`：7 个文件、37 个测试通过；长文本包装调整后，共享 Select 的 4 项测试及构建再次通过。新增真实 Radix 交互覆盖空值往返、数字 ID 和前缀文本值、动态选项回填与删除、disabled 与错误描述、方向键/Enter/Escape/Tab 和焦点恢复、四维组合筛选/无结果/清除、旧记录回填、失败保留及合法样品下一阶段。
- `cargo fmt --manifest-path src-tauri/Cargo.toml --check`、`pnpm check:rust`：通过；`cargo test --manifest-path src-tauri/Cargo.toml --locked`：6 项通过。本次未修改 Rust、IPC 或数据库 schema。
- `pnpm tauri build --debug --bundles app --config <独立验收配置>`：本机调试 `.app` 构建与启动通过；`pnpm tauri build --no-bundle`：正式配置的 macOS Apple Silicon release 原生编译通过。未验证安装包或正式签名。
- Standards 与 Spec 两项独立审查：客户/跟进范围无有效发现；产品部分完成后需要增量复审。

### 实际桌面验收

- 浅/深主题与 1280 × 820、900 × 600 窗口下检查统一弹层。45 个产品选项可滚动，长名称与连续英文可完整折行；最小窗口弹层可翻转至触发器上方，页面滚动后的样品选择也可到达。
- 键盘定位并确认长选项后，询盘历史只显示匹配记录；Escape 返回选择触发器，Tab 到达下一个筛选，恢复空项后清除筛选按钮禁用。
- 样品未选下一阶段时显示关联字段错误。选“准备中”后错误清除，经真实 IPC 保存后历史更新，下一组选项变为“已寄出/已取消”。
- 将独立验收数据库临时设为只读，报价保存失败时仍保留 `EUR`、不关联询盘、金额和内容；恢复写权限后重试成功。只读核对数据库为 `EUR`、4200 分、`inquiry_id = NULL`，样品为 `preparing`，`integrity_check` 为 `ok`。
- 当前旧基线最小窗口仍有页面横向滚动条；待产品基础合入后的最终窗口验收另行复核，不能把中间候选描述为没有溢出。

界面证据：[长选项浅色](assets/validation/issue26/select-long-light.png)、[长选项深色](assets/validation/issue26/select-long-dark.png)、[最小窗口浅色](assets/validation/issue26/select-min-light.png)、[最小窗口深色](assets/validation/issue26/select-min-dark.png)、[样品字段错误](assets/validation/issue26/select-stage-error.png)、[报价保存失败](assets/validation/issue26/select-save-failure.png)。

### 待完成

- #11/#23 合入后迁移并验证产品关联、资料类型、确认状态和使用范围。
- 最终提交的完整检查、两项本地复审与远端 CI。
- Windows 实机 WebView、安装和正式签名尚未验证。

## 产品档案与离线知识库验收（Issue #11 / #23，Epic #17 基础）

环境：macOS Apple Silicon；2026-10-03 至 2026-10-04，分支 `codex/issue-17-ai-workflows`。使用独立应用标识的调试 `.app` 和合成产品/PDF，未读取真实客户资料。这里记录产品档案和离线资料管理，不能作为整个 Epic #17 的完成证据。

### 自动验证

- `pnpm install --frozen-lockfile --offline`、`pnpm build`、`pnpm format:check`：通过。
- `pnpm test`：10 个文件、39 个测试通过。新增覆盖产品表单校验，资料预览确认、版本编辑、筛选范围、加载/失败恢复、取消与迟到响应、写入成功后刷新失败的重复提交防护，以及主导航在产品/资料编辑、保存中和保存失败时的输入保护。103 个产品和资料缓存未刷新时的全部/手选范围检索有回归用例。产品归档由 Rust 测试覆盖，资料复制由实际桌面验收覆盖。
- `cargo test --manifest-path src-tauri/Cargo.toml --locked`：20 个测试通过。新增覆盖产品数值与编号约束、资料版本与文件去重、空库/超限/无效文本、预览过期、并发版本冲突、删除后的检索与引用失效、总容量拒绝写入且保留旧版本，以及 schema 2 历史业务保留和迁移失败回滚；原有业务闭环与高版本 schema 拒绝降级测试继续通过。全部产品范围检索覆盖 103/104 个产品、新建/更正资料和归档过滤；缺省范围标志及空 ID 不隐式扩大检索范围。
- `cargo fmt --manifest-path src-tauri/Cargo.toml --check`、`pnpm check:rust`：通过。
- `pnpm tauri build --debug --bundles app --config <隔离验收配置>`：生成并实际启动 macOS Apple Silicon 调试 `.app`。这不是 Windows 构建、签名或安装包验收。
- `pnpm tauri build --no-bundle`：正式配置的 macOS Apple Silicon release 原生可执行文件构建通过，初始候选 `81b420f`、导航保护及检索范围修复后均已执行。无安装包生成或签名。
- Standards 与 Spec 两项独立本地审查：修复主导航丢弃未保存输入与测试覆盖文案后，离线 #11/#23 无未解决发现。完整 Epic 的 AI 部分仍未交付。

### 实际桌面验收

- 创建 `WIDGET-A` 合成产品，设置名称/值参数、MOQ `100 pcs` 和交期 `14 天（确认订单后至发货）`；详情与复制资料一致。
- 通过本机文件选择器导入一页含文本的 PDF，真实 Rust 子进程提取原文；检查来源、产品关联、标签、确认状态和公开范围后显式确认保存。
- 搜索 `MOQ` 返回当前版本的匹配片段与页码；点击结果打开 PDF 第 1 页提取文字。无匹配词返回明确空状态。
- 退出并重新启动 `.app` 后，产品、已导入 PDF、提取文字及主题偏好保留，数据库为 schema 3。
- 损坏 PDF 的实际导入被拒绝，显示失败原因并保留已输入标题/来源；取消导入后原有资料仍在。
- 浅/深主题及 900 × 600 最小窗口下检查产品、检索与失败界面，无横向滚动条；导航区可独立滚动。键盘 Tab 焦点可见，并可用键盘打开文件选择器。
- 导航保护修复后的实际 `.app` 中，填写新产品后尝试点击客户管理，表单和输入仍保留；点击取消后主导航恢复，能够进入客户管理。
- 检索范围修复后的实际 `.app` 中，全部产品检索 `MOQ` 返回原有 PDF 片段；取消全部产品、手选 `WIDGET-A` 并排除通用资料后仍返回该产品的真实来源片段。超过 100 产品及陈旧缓存边界由上述回归测试覆盖。

界面证据：[知识库浅色](assets/validation/issue17/knowledge-light.png)、[知识库深色](assets/validation/issue17/knowledge-dark.png)、[最小窗口浅色](assets/validation/issue17/product-min-light.png)、[最小窗口深色](assets/validation/issue17/product-min-dark.png)、[PDF 失败](assets/validation/issue17/pdf-failure-min.png)、[检索空状态](assets/validation/issue17/search-empty-min.png)、[编辑导航保护](assets/validation/issue17/edit-navigation-min.png)。失败截图记录实际流程，之后仅修正了错误提示的重复句号。

### 尚未完成的验收与范围

- Windows 实机运行与安装；远端 CI 结果以本次 PR 最新提交的检查为准。本节记录本地验证，历史 CI 结果不能替代本次结果。
- #18 服务配置、#21 公开线索搜索、#22 评估与转客户、#24 有据问答、#25 竞品报告尚未实现，等待首个模型/搜索服务及业务规则选择。没有执行真实模型或搜索服务验收。
- #19/#20 仍为后续可选沟通需求。扫描 PDF 的 OCR、音视频、向量数据库和自动营销不在本阶段范围。

## 共用日期与本地时间入口（Issue #27）

环境：2026-10-04，macOS Apple Silicon，独立验收应用标识 `com.tradequill.validation.issue27`；只使用 Date QA 等测试资料。基点为 `24a5ebe`，本节记录 #27 分支中含同步日历焦点和错误文案去重修复的代码，未使用其他任务的未提交内容。

### 自动验证

- `pnpm install --frozen-lockfile`、`pnpm typecheck`、`pnpm build`、`pnpm format:check` 通过。
- `pnpm test`：9 个文件、35 项测试通过。覆盖五个表单的回填、清空必填、非法日期拦截、失败保留与重试；日历精确筛选、原有跨日分组；日期键盘编辑、跨年选取、立即 Enter 焦点回归、Escape/取消/遮罩、小时分钟、禁用和外部值更新。
- 以 `TZ=America/Los_Angeles`、`TZ=Pacific/Kiritimati`、`TZ=Pacific/Apia` 分别执行 `pnpm exec vitest run src/lib/date-input.test.ts src/components/ui/date-time-field.test.tsx src/components/business/BusinessDates.test.tsx`：各 15 项通过。覆盖午夜、UTC 两侧日期和夏令时缺失/重复墙上时间，不作 UTC 转换。星期计算采用纯 Gregorian 日历天数，另覆盖 Apia 曾跳过的 `2011-12-30`。这是自动行为测试，不是这些地区的实机验收。
- `cargo fmt --manifest-path src-tauri/Cargo.toml --check`、`pnpm check:rust`、`cargo test --manifest-path src-tauri/Cargo.toml --locked` 通过（6 个存储测试）。Rust 源码、IPC 和 SQLite schema 未修改。
- `pnpm tauri build --debug --bundles app --config <临时验收配置>` 通过，使用独立构建目录。配置仅覆盖产品名、应用标识与窗口初始尺寸，生成 macOS Apple Silicon 调试 `.app`；不代表签名、公证或安装包分发验收。

### macOS 真实 WebView 验收

- 询盘日期 `2026-12-31` 打开后方向键跨年、Enter 选取，Escape 保留原值，焦点回到打开按钮；保存询盘并重启后日期不变。
- 跟进时间从 `2026-12-31T23:59` 跨年选至 `2027-01-01`，设置小时/分钟为 `00:05` 后回填、保存，业务页和日历均显示 `2027-01-01 00:05`；再次启动并编辑时回填一致。
- 发现并修复连续方向键/Enter 可能赶在异步焦点更新前选择错误日期的问题；最终同步焦点实现经实机复验和自动回归测试通过。
- 1280×820 和 900×600 均检查浅/深主题。日历与时间弹层完整处于窗口内，六周月份及时间错误导致内容增高时可以内部滚动，取消/应用可达；Tab 焦点可见，Escape 退出。
- 小时 `24` 显示范围错误并禁用应用；非法日期文本提交被拦截、草稿保留，错误提示不重复。清空日历日期显示“请选择有效日期查看安排”，不混入全部任务。
- 短暂对独立验收数据库持有排他锁，真实 IPC 保存返回 `database is locked`；日期草稿 `2027-01-03T00:05` 保留，保存中入口禁用，释放锁后重试成功并显示正确日期。锁已释放，无测试数据写入正式应用目录。
- 最小窗口页面沿用已有 `body` 的 900px 最小宽度，出现系统纵向滚动条时仍可能有页面级横向滚动条；日期弹层本身未超出窗口。本票未更改全局布局约束。

截图：[浅色 1280](assets/validation/issue27/light-1280.png)、[深色 1280](assets/validation/issue27/dark-1280.png)、[浅色 900](assets/validation/issue27/light-900.png)、[深色 900](assets/validation/issue27/dark-900.png)、[时间错误与禁用](assets/validation/issue27/error-900.png)、[真实保存失败保留输入](assets/validation/issue27/save-failure-900.png)、[清空日期](assets/validation/issue27/empty-900.png)。

### 本次未验证

- Windows 实际 WebView 交互、字体与系统窗口表现；双平台 CI 编译成功不能替代 Windows 人工验收。
- Windows/macOS 正式安装包安装、签名与公证。本次未触发额外发布或部署。

## PR #41 离线功能交付复核

2026-10-04，macOS Apple Silicon。将 `main` 的日期控件和需求流程文档（`464aaf1`）集成到产品知识库分支，保留两边的更新日志与历史验收记录。受测代码为 `3fe3356`，本节补充本次复核，不将前面的历史结果当作本次检查。

- `pnpm format:check`、`pnpm build`、`pnpm test`：通过，13 个文件、55 项前端测试；前端代码随后未改动。
- `cargo fmt --manifest-path src-tauri/Cargo.toml --check`、`cargo test --manifest-path src-tauri/Cargo.toml --locked`、`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings`：通过，21 项 Rust 测试。共享构建目录曾因缺失依赖产物导致文档测试失败，改用独立 `CARGO_TARGET_DIR` 后完整测试与 Clippy 均通过。
- Standards 全量审查通过；Spec 全量审查发现多个关键词分散命中标题、标签和正文时，片段可能缺少正文命中位置。修复后两项增量复审均通过。新增保存→检索回归在原实现失败、修复后通过，覆盖千字后命中、大小写、中文和 `İ` 小写扩展字符的原文定位。
- 修复后的隔离 macOS 调试 `.app` 构建并实际运行；正式配置的 `pnpm tauri build --no-bundle` release 原生编译通过。
- 真实桌面中原有合成产品参数、MOQ、交期和 PDF 保留；检索 `MOQ` 仍能打开第 1 页原文。通过界面保存一份长文本，退出后用修复包重新打开，检索 `specification sample-tag STEEL` 返回正文后段的 `Steel 本地资料`，保留原文大小写和上下文。Tab 到达结果，Enter 打开资料并将焦点定位到对应页。
- 900 × 600 浅/深主题下，长片段换行且可随页面滚动，无页面横向溢出。业务页的新日历弹层仍在窗口内，Escape 保留日期并恢复触发按钮焦点。

本次新增截图：[匹配片段浅色](assets/validation/issue17/snippet-light-min.png)、[匹配片段深色](assets/validation/issue17/snippet-dark-min.png)、[日历集成](assets/validation/issue17/date-integration-min.png)。截图仅含隔离验收库中的合成资料。

Windows 实际 WebView、安装包安装、签名和公证仍未执行；远端 CI 以最终 PR head 为准。此 PR 仅交付 #11/#23，#17 的在线 AI 需求保持未完成。

## 统一 Select 完整验收（Issue #26）

2026-10-04，macOS Apple Silicon；受测代码 `05fb8e1`，已集成 PR #41 的合并提交 `525e502`。本节补齐此前阶段验收中等待依赖的知识库四个下拉，并记录最终集成后的复核。全部 12 处定义（14 处使用）已迁移，原有日期组件、业务 IPC 与 schema 保持不变。

### 自动验证与审查

- `pnpm test`：14 个文件、78 项通过。新增知识库真实 Radix 交互覆盖通用资料/数字 ID、归档回填、四项选择失败保留、保存期间及已提交状态禁用、编辑时类型锁定、切换类型清理已确认预览，以及迟到提取响应隔离。合入的日期表单测试通过真实 Select 操作选择下一阶段。
- `pnpm format:check`、`pnpm build`（含 TypeScript 检查）、`git diff --check`：通过。
- `cargo fmt --manifest-path src-tauri/Cargo.toml --check`、`cargo test --manifest-path src-tauri/Cargo.toml --locked`、`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings`：通过，21 项 Rust 测试。使用独立构建目录，未修改 Rust 代码。
- `pnpm tauri build --debug --bundles app --config <独立验收配置>`：macOS Apple Silicon 调试 `.app` 构建并实际启动。正式配置 `pnpm tauri build --no-bundle` release 原生编译通过。
- 以 `525e502...05fb8e1` 的完整任务差异进行 Standards 与 Spec 两项独立审查，均 PASS，无未解决的有效发现。

### 最终 macOS WebView 验收

独立标识 `com.tradequill.issue26.validation` 的验收库从 schema 2 正常启动至 schema 3，保留原有 1 位合成客户、45 条询盘、报价与样品。补充 45 个合成产品，未使用正式应用数据。

- 知识资料新建时，Tab 到达关联产品，方向键、Home/End 和 Enter 可选通用资料或产品；Escape 关闭弹层并恢复触发器焦点。45 个产品可滚动，归档产品仍有说明，长中文及连续英文折行显示。
- 在 1280 × 820 和 900 × 600 浅/深主题下检查知识库下拉，并在最小窗口复验客户下拉。弹层随可用空间定位并在窗口内滚动；超高的客户产品选项可继续滚动至末尾。集成后的页面未见横向溢出，旧阶段记录中的横向滚动问题不再复现。页面滚动后仍能操作表单与保存按钮。
- 通过键盘设置 FAQ、已确认、对外可用，选择归档产品 SELECT-45。将独立验收库临时改为只读后，真实 IPC 保存显示 `attempt to write a readonly database`，四项选择和正文均保留；立即恢复原权限后重试成功。只读数据库核对 `product_id = 45` 且类型为 `integer`，`kind = faq`、`status = confirmed`、`visibility = public`。
- 编辑已保存资料时，归档关联、FAQ、确认状态与使用范围准确回填，资料类型入口禁用。改选通用资料保存新版本后，数据库 `product_id` 为 `NULL`，其他选择保留。
- 使用系统文件选择器导入合成 TXT，真实 Rust 提取并显示预览。显式确认后切换文本类型，再切回文件类型，旧预览和确认状态均清除、文件输入恢复为空；提交被“请选择文件并查看提取预览”拦截，不能复用旧预览。
- 客户长产品筛选后仅显示对应询盘；清除后恢复 45 条，清除按钮禁用。浅/深主题下复验弹层及 Escape 焦点返回，原有客户与业务流程的阶段性桌面证据见前节。

截图：[知识库浅色标准窗口](assets/validation/issue26/catalog-select-light-1280.png)、[知识库深色标准窗口](assets/validation/issue26/catalog-select-dark-1280.png)、[知识库浅色最小窗口](assets/validation/issue26/catalog-select-light-min.png)、[知识库深色最小窗口](assets/validation/issue26/catalog-select-dark-min.png)、[真实保存失败](assets/validation/issue26/catalog-select-save-failure.png)、[类型切换清理预览](assets/validation/issue26/catalog-select-preview-cleared.png)、[客户浅色最小窗口](assets/validation/issue26/customer-select-light-min.png)、[客户深色最小窗口](assets/validation/issue26/customer-select-dark-min.png)。全部仅含合成验收资料。

### 平台限制

Windows 实际 WebView 交互、字体、安装及系统窗口行为仍未执行；双平台远端 CI 以最终 PR head 检查为准，不能替代 Windows 人工验收。未生成或安装正式分发包，未执行签名、公证或额外部署。

## Issue #10 主分支整合验收

环境：2026-10-04，macOS Apple Silicon；整合主分支 `e5ba26a`，受测实现 `67c34c6`，类型兼容性修正后的候选 `6c6e132`。使用独立应用标识 `com.tradequill.issue10integration` 和合成资料。上文的 schema 3 交易验收属于旧候选，不能替代本节结果。

### 本地检查与审查

- `pnpm install --frozen-lockfile`、`pnpm format:check`、`pnpm build` 通过。`pnpm test` 在 `67c34c6` 通过 15 个文件、94 项；`6c6e132` 仅移除测试查询不支持的 `exact` 选项，随后主导航 4 项测试与完整类型检查/生产构建再次通过。
- `cargo fmt --manifest-path src-tauri/Cargo.toml --check`、`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings` 通过；`cargo test --manifest-path src-tauri/Cargo.toml --locked` 通过 37 项。
- 新增回归使用冻结的真实 schema 3 产品/知识库结构，验证迁移至 schema 4、共享产品 ID 与资料保留、报价快照隔离、从 schema 2/3 失败时事务回滚，以及高版本拒绝降级。草稿订单切换报价修订时，失去产品关联的费用会阻止保存且不改变订单/审计；明确解除关联后可重试并保留金额。
- 前端新增共享 Select/日期控件、写入成功但刷新失败的恢复、交易编辑中主导航/模块导航的输入保护，以及产品交期范围和统一 MOQ 边界回归。
- `pnpm tauri build --debug --bundles app --config <隔离验收配置>` 在 900×600、1280×820 配置下均生成并启动调试 `.app`；正式配置 `pnpm tauri build --no-bundle` 的 macOS Apple Silicon release 原生编译通过。
- Standards 与 Spec 两项独立审查均完成修复复审：处理编辑中切换导航丢失输入、MOQ 校验分歧和订单修订留下无效费用产品关联。CI 保留主分支原有测试步骤，移除整合产生的重复执行。

### 真实桌面、PDF 与持久化

1. 从已发布的 schema 3 结构和合成旧客户/简单报价启动应用，迁移为 schema 4。产品与知识库入口将同一产品 `SHARED-QA` 的交期从 14 天改为 14–21 天；交易入口立即显示相同记录及原有含义「收到订金后」，供应商关联保留同一产品 ID。
2. 真实 UI 创建供应商及 USD 2.5000 供货参考价，选品生成 `QT-000001-R1`：100 × 5.1250 = 512.50，加客户运费 10，合计 USD 522.50。短暂持有隔离数据库排他锁时，真实 IPC 保存失败保留客户、日期和明细；编辑中的主导航和模块导航保持禁用，释放锁后成功重试，导航恢复。
3. 通过原生保存对话框导出双语 PDF，使用 Poppler 渲染并逐页目视检查，使用 pypdf 核对一页文本。中文参数、交期含义、数量、单价、条款及 USD 522.50 合计一致；未包含供应商、内部备注或成本。旧候选的多页回归记录见上文，当前 Rust PDF 测试继续通过。
4. 报价转 `SO-000001`，草稿补充交付日期 `2026-10-25`，确认后销售冻结；未知成本仍显示待计算。调用参考价生成待确认采购 250.00，核实后确认并录入实际运费 20.00；明确其余费用为零后，总费用 270.00、利润 252.50、利润率 48.33%。
5. 统计起止均设为 `2026-10-04`，纳入 1 个已确认订单。成本完整分组下钻并打开订单后，收入、费用、利润一致。
6. 退出并重启调试应用后，共享产品、供货关联、报价、已确认订单、交付日期及成本均保留。只读核对 schema 为 4，`integrity_check=ok`，旧客户/询盘/简单报价保留，订单有创建、交付日期修改、确认及成本更正 4 条审计快照。
7. 900×600 和 1280×820 均核对浅/深主题，无页面横向滚动条。最小窗口日期弹层可达，方向键后 Escape 保留原日期并返回触发器；Select 方向键和 Enter 可选运费分类，Escape 保留旧选项，Tab 到达下一日期字段且焦点可见。加载、刷新失败及重试状态由本次真实控件集成测试覆盖。

截图均为原生 WebView 和合成资料，Retina 像素尺寸为逻辑窗口的 2 倍：[标准窗口浅色](validation/issue10/integration-product-light-1280.png)、[标准窗口深色](validation/issue10/integration-product-dark-1280.png)、[最小窗口空状态](validation/issue10/integration-empty-light.png)、[最小窗口真实保存失败](validation/issue10/integration-save-failure-light.png)、[日期弹层](validation/issue10/integration-calendar-light.png)、[订单利润](validation/issue10/integration-profit-light.png)、[深色统计](validation/issue10/integration-report-dark.png)、[深色键盘焦点](validation/issue10/integration-keyboard-dark.png)。

### 未验证与升级边界

- Windows 实机 UI、原生保存对话框、安装包安装和 macOS Intel 实机未执行；远端跨平台编译/测试以关联 PR 最新 head 的 Checks 为准，历史成功不算本次结果。
- 未执行正式签名、公证、发行安装包、自动更新或额外部署。
- schema 4 复用已发布产品表并追加交易结构，保留知识库数据；不支持原地降级。升级前完整备份应用数据目录，回退时恢复升级前备份，不修改 `user_version` 绕过保护。

## AI 服务设置验收（Issue #18，部分）

环境：macOS Apple Silicon；2026-11-30。范围仅模型服务配置、凭据与连接测试，公开搜索未实现。

### 自动验证

- `cargo test --manifest-path src-tauri/Cargo.toml --locked`：51 个测试通过（另 1 个需手动运行的钥匙串测试），其中 AI 模块 14 个，覆盖默认关闭与设置持久化、接口地址校验（远端强制 https、http 仅限本机、拒绝凭据/查询参数/非 http 协议）、凭据校验与不出现在状态中、未启用或缺凭据时不发请求、错误分类且不回显密钥，以及经本机回环服务验证的请求内容只含固定测试句、64 token 上限、不跟随重定向、响应 64 KB 上限、单一在途测试与取消、取消后立即重新测试不被误取消，以及 Anthropic 请求使用 `/v1/messages`、`x-api-key` 与 `anthropic-version` 头；错误文本先隐藏密钥再截断，调试输出不含密钥，设置文件损坏时状态中返回错误。
- `cargo test ... system_keychain -- --ignored`：在 macOS 钥匙串完成写入、读取、删除往返。
- `pnpm test`：16 个测试文件、101 个测试通过，含 AI 设置卡片的默认关闭、保存 Key 后不回显、测试失败/成功与重试、取消测试、离开页面后回来仍可看到并取消进行中的测试、修改凭据后清除旧测试结果、设置文件损坏提示、浏览器预览提示。
- `pnpm build`、`pnpm format:check`、`cargo fmt --check`、`pnpm check:rust` 通过。

### 桌面验证

在独立应用标识 `com.tradequill.aitest` 的调试 `.app` 中执行，验收后将其数据目录移入废纸篓。桌面验收基于代码审查修正前的版本；修正涉及的请求流程由上面的回环测试覆盖，修正后未重新做桌面操作：

- 设置页默认显示“未启用”；勾选启用、切换到 OpenAI 兼容接口、填写本机回环模拟服务地址并保存后，显示实际请求地址和“本机处理（本地模型）”。服务类型下拉框可用键盘打开和选择。
- 连接测试成功，显示服务返回的模型、耗时和 token 用量；模拟服务记录到的请求体只含固定测试句、`max_tokens` 64，未携带凭据；`ai-settings.json` 不含密钥。
- 停止模拟服务后重新测试，显示“无法连接到服务…”并可再次重试。
- 深色主题下设置卡片、输入框与状态徽标显示正常。

### 未验证

- 未用真实 Anthropic 或远端 OpenAI 兼容服务实测（需用户自备 Key）；限流、额度不足等状态仅有单元测试覆盖。
- 未在桌面界面中保存/清除真实 Key（钥匙串读写由上面的 ignored 测试验证）；900 × 600 窗口未单独检查。
- Windows 编译、运行和凭据管理器读写未在 Windows 环境验证。

## 资料限定本地检索（Issue #39）

2026-11-30，macOS Apple Silicon。基点 `c18dea7`，首轮受测实现 `b99a7d7`；独立应用标识 `com.tradequill.validation.issue39`，隔离库仅含 2 个合成产品和 4 份合成资料，未使用正式业务数据。最终调试应用已核对嵌入本次前端构建资源。

### 自动检查与审查

- `pnpm install --frozen-lockfile`、`pnpm build`（含 TypeScript）、`pnpm format:check`、`git diff --check` 通过。构建仍提示既有主 JS chunk 超过 500 kB，此项为提示而非失败，本票未扩大为打包拆分。
- `pnpm test --testTimeout=15000 --maxWorkers=1`：16 个文件、108 项通过。随后增加停用范围参数规范化断言并修正请求，再以 `pnpm exec vitest run src/components/catalog/KnowledgeWorkspace.test.tsx --testTimeout=15000 --maxWorkers=1` 运行最终 15 项定向回归通过。本机同时有其他任务编译，首轮默认并行有旧用例超时；单进程复跑保留全部断言，未修改仓库默认测试超时。
- 前端覆盖单份/多份/清除范围、无结果、加载、失败保留与重试、键盘打开来源，以及选择变化和资料更新/归档/删除期间的迟到响应隔离。IPC 在自动前端测试中模拟，不能替代下述真实桌面检查。
- `cargo fmt --manifest-path src-tauri/Cargo.toml --check`、`cargo test --manifest-path src-tauri/Cargo.toml --locked`、`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings` 通过（本机设置 `CARGO_BUILD_JOBS=2`）。Rust 共 53 项通过，1 项既有系统钥匙串实测按原设置忽略；本票未修改 AI 服务。新增 2 项资料范围测试通过，覆盖当前版本、元数据过滤、归档/删除拒绝和停用产品 ID 校验。
- 回归先复现“具体资料模式仍校验已停用的产品 ID，错误返回产品不存在”，修正后通过。独立 Spec 审查又发现超过 100 个残留产品 ID 会触发无效上限；现已同时规范化前端请求及后端长度/存在性校验，回归含 101 个残留 ID。Standards 与 Spec 两项独立审查在修复后均 PASS。
- `pnpm tauri build --debug --bundles app --config <临时隔离配置>` 通过并实际启动最终 macOS Apple Silicon 调试 `.app`；配置仅覆盖应用名称、标识和初始 900 × 600 窗口。不代表正式发行包、安装、签名或公证验收。

### macOS 真实 WebView 与 Rust IPC

- 通过界面搜索“容量”：仅选手册 A 返回 1 条；再选通用保养返回 2 条，范围外手册和已归档资料不进入结果。选择后产品/通用条件禁用并显示原因，实际范围与两份标题可见。
- Tab 到达资料复选框，空格取消/勾选会立即清除旧结果；可继续 Tab 到搜索按钮并按 Enter 搜索。结果可用 Tab/Enter 打开，焦点进入原文页标题，资料 ID、版本和正文一致，键盘焦点可见。
- 在真实界面将手册 A 的容量从 250 ml 更正为 300 ml，保存 v2 后旧结果立即清除；重新检索返回 v2，打开显示当前原文与 v1/v2 历史。归档 A 后旧结果清除、选择自动收窄至通用资料，新检索仅返回通用资料；恢复 A 后不会自动重新勾选。
- 临时对隔离 SQLite 持有排他锁，真实搜索显示“搜索中…”并禁用重复提交，随后显示 `database is locked`；关键词和已选通用资料保留。释放锁后重试成功，旧错误消失并返回 1 条。锁已释放。
- 添加不存在的标签后已有结果立即清除，重新搜索显示无匹配状态和范围条件。清除资料范围恢复原产品/通用条件；清空标签后搜索返回 3 份未归档资料。
- 900 × 600 浅/深主题以及系统放大窗口（1710 × 1068）检查了范围摘要、选择、结果、空状态和失败反馈；长范围摘要换行后清除按钮可达，页面无横向溢出。只读检查 schema 为 4、`integrity_check=ok`，手册 A 保留 v2 且已恢复。

截图仅含合成资料（Retina 像素尺寸为逻辑窗口的两倍）：[单份浅色](assets/validation/issue39/single-light-min.jpg)、[键盘焦点](assets/validation/issue39/keyboard-light-min.jpg)、[多份深色](assets/validation/issue39/multiple-dark-min.jpg)、[归档后的结果](assets/validation/issue39/archived-dark-min.jpg)、[真实 IPC 失败](assets/validation/issue39/ipc-failure-dark-min.jpg)、[组合筛选空状态](assets/validation/issue39/empty-dark-min.jpg)、[放大窗口与 v2](assets/validation/issue39/expanded-dark.jpg)。

### 主分支统一控件整合复验

整合 `9851124`（PR #79）后的受测实现为 `23b95eb`。保留双方验收记录，知识检索的输入框与全部资料复选框沿用主分支共用 Input/Checkbox；业务检索逻辑未变。Rust 文件与首轮受测内容完全相同，沿用上述 Rust 测试、格式与 Clippy 结果。

- `pnpm build`、`pnpm test --testTimeout=15000 --maxWorkers=1`、`pnpm format:check`、`git diff --check` 再次通过：17 个文件、115 项测试。
- 使用相同隔离配置重新构建并启动 macOS 调试 `.app`，核对嵌入本次前端资源。重启后仍显示已保存的 v2 和 300 ml 正文。
- 900 × 600 浅/深主题复验单份返回 1 条、多份返回 2 条；共用复选框的标签点击、Tab/空格切换、停用产品条件及结果即时清除正常。搜索后可用 Tab/Enter 打开原文，焦点进入“第 1 页 · v2”。合成的连续英文长标题在资料选择区换行，无横向溢出。
- Standards 与 Spec 增量静态审查均 PASS；本轮截图：[整合浅色](assets/validation/issue39/integrated-light-min.jpg)、[整合深色与长标题](assets/validation/issue39/integrated-dark-min.jpg)。前述七张截图保留首轮实际业务行为证据。

### 未验证平台与边界

Windows 实机 UI、macOS Intel 实机、正式安装包安装、签名与公证未执行；双平台 release 原生编译以 PR 最新 head 的 CI 为准。未主动发布或部署。schema 和持久化结构未改变，删除与迟到响应的边界另由本次自动回归覆盖；撤回本票可回滚检索行为，无需数据降级。

## 共用输入框、多行文本、复选框与文件入口（Issue #28）

环境：macOS Apple Silicon；2026-11-30。`pnpm tauri build --debug --bundles app` 生成调试 `.app`，以临时 `HOME` 启动，数据目录指向隔离的空数据库，未读写真实工作区数据。

### 自动验证

- `pnpm build`（含类型检查）通过；`pnpm test` 通过 16 个文件、100 项，新增 `form-controls.test.tsx` 覆盖标签与错误描述、`inputMode`、数字 spinbutton、复选框标签点击/空格切换/禁用、文件名显示、取消选择不回调和同一文件重选。
- 改动文件 Prettier 检查通过；未改 Rust，Rust 检查以 PR Checks 为准。

### 真实桌面（macOS WKWebView）

1. 深色 1280×820：客户表单空提交后，姓名与无效邮箱字段显示错误边框和描述，已填内容保留；知识资料文件入口在缺文件时同样显示错误边框。
2. 编辑资料时检索区 fieldset 禁用，复选框与输入框显示禁用态；选中复选框为主题填充加勾选图标。
3. 标签点击切换「全部产品」并即时显示单产品列表提示；Tab 到达复选框后空格切换。初版焦点环在深色主题几乎不可见，已改为带偏移的实色焦点环并复验。窗口处于后台时 WebKit 不绘制焦点样式，复验在前台窗口进行。
4. 浅色 900×600：多行正文错误态、文件入口按钮与「未选择文件」显示正常，无横向滚动。
5. 通过系统打开面板选择长文件名 TXT：文件名完整换行显示，错误清除并出现提取预览；再次打开面板后取消，文件名与预览保留。

截图使用隔离空数据库与合成资料：[深色客户错误态](validation/issue28/customer-errors-dark-1280.jpg)、[深色文件入口错误态](validation/issue28/file-entry-error-dark-1280.jpg)、[复选框键盘焦点](validation/issue28/checkbox-focus-dark.jpg)、[空格切换](validation/issue28/checkbox-space-toggle-dark.jpg)、[浅色多行错误态](validation/issue28/textarea-error-light-900x600.jpg)、[浅色文件入口](validation/issue28/file-entry-light-900x600.jpg)、[取消选择保留预览](validation/issue28/file-cancel-keeps-preview-light.jpg)。

### 未验证

- Windows WebView2 实机界面未执行。
- 未保存任何业务记录，交易表单复选框与样品数量字段仅由组件测试和构建覆盖，未逐页桌面点测。

## Issue #29 样品历史折叠与编辑上下文

环境：2026-11-30，macOS Apple Silicon；基线 `c18dea7`，桌面受测代码 `87e020c`（整合主分支 #28 前）。使用独立应用标识 `com.tradequill.issue29.validation` 和合成资料：2 位客户、1 条询盘、4 份样品，包含连续英文长产品名、长中文说明与连续编号。未访问正式业务数据库。

### 本地检查与审查

- `pnpm install --frozen-lockfile`、`pnpm format:check`、`pnpm build` 通过；构建保留既有的单个 JS chunk 超过 500 kB 提示。
- `pnpm test --maxWorkers 1 --testTimeout 30000` 在候选 `d3423a9` 通过 16 个文件、108 项测试。本机并发负载下出现过默认 5 秒超时，未修改测试门禁；最终换行修正后，`pnpm test src/components/business/CustomerWorkspace.test.tsx --maxWorkers 1` 按默认超时通过全部 13 项，类型检查与生产构建再次通过。
- 新增 7 项样品集成用例覆盖鼠标、Enter/Space、多条展开、隐藏区 Tab 顺序、草稿保留、真实记录对象更新后的展开上下文、独立编辑及保存/取消焦点恢复，以及进度和物流保存失败后的同记录重试。
- `CARGO_TARGET_DIR=<隔离构建目录> pnpm tauri build --debug --bundles app --config <隔离验收配置>` 在 1280×820 和 900×600 配置下均生成并启动原生 `.app`。没有修改 Rust、SQLite schema 或业务 IPC；本地未额外运行 Clippy/Rust 测试，双平台完整门禁以关联 PR 最新 head 的 CI 为准。
- Standards 与 Spec 两项独立审查均通过；后续换行与证据补充纳入交付前增量复审。
- 交付前同步主分支 `9851124`（#28 共用表单控件），保留双方验收记录；整合后的 `pnpm build`、`pnpm test --maxWorkers 1 --testTimeout 30000`（17 个文件、115 项）与格式检查通过。同步后未再次执行桌面操作，本节截图对应 `87e020c`；上游控件的桌面证据见前一节 #28。

### 真实 macOS WebView

1. 无样品客户显示原有空状态和创建入口。4 份样品均有箭头、展开/收起文字与对应的可访问状态；长产品名、阶段、日期、数量、询盘关联和独立编辑入口保持完整可见。
2. 浅/深主题的 1280×820、900×600 窗口均检查。连续英文产品名和历史编号完整折行，长历史纵向滚动可达追加进度及物流表单，没有内容横向裁切。最小窗口通过 Tab 到达物流保存按钮，自动滚动保持操作可见。
3. 聚焦展开触发器后，Space 收起、Enter 展开，承运方草稿 `DHL` 保留。收起后的历史与表单从可访问树消失；最小窗口 Tab 从触发器到独立编辑入口，再到 WebView，未进入隐藏表单。深色最小窗口记录了触发器键盘焦点。
4. 多条样品可同时展开。打开编辑聚焦样品产品，取消和保存均回到原编辑按钮，展开状态不变；保存刷新后，其他已展开记录与物流草稿保留。通过键盘选择“已寄出”并追加备注，真实 IPC 为样品 2 新增进度，其他展开记录不被收起。
5. 临时将隔离数据库设为只读，物流保存真实返回 `attempt to write a readonly database`，字段保留；收起再展开仍保留输入。立即恢复原权限后重试成功，按钮显示禁用的“已保存”。最终 900×600 窗口再次用键盘完成只读失败、保留 `DHL-MIN` / `QA-29-MIN` 并成功重试。
6. 只读数据库核对 schema 4、`integrity_check=ok`；样品 1 保持 `customer_id=1`、`inquiry_id=1`，物流值为 `DHL-MIN` / `QA-29-MIN`；样品 2 的追加事件关联 `sample_id=2`、阶段 `sent`、备注 `QA-29 键盘选择后追加进度`；样品 3 的物流为 `DHL` / `QA-29-TRACKING`，没有写到其他样品。

截图仅含合成资料，Retina 像素尺寸为逻辑窗口的 2 倍：[空状态](validation/issue29/empty-light-1280.jpg)、[浅色标准窗口](validation/issue29/samples-light-1280.jpg)、[深色标准窗口](validation/issue29/samples-dark-1280.jpg)、[浅色最小窗口](validation/issue29/samples-light-min.jpg)、[深色最小窗口键盘焦点](validation/issue29/samples-dark-min.jpg)、[最小窗口真实保存失败](validation/issue29/shipment-save-failure-min.jpg)、[最小窗口重试成功](validation/issue29/shipment-saved-min.jpg)。

### 验证边界

Windows 实际 WebView 交互、Windows/macOS Intel 实机、发行安装包安装、签名和公证未执行；远端构建与测试不能替代 Windows 实机验收。加载与前端错误状态由现有完整测试覆盖，本次不改变加载流程。未执行额外部署。

## 2026-11-30：#75 手动加载数据库文件

受测运行代码：`ea5039a`；macOS 15.2、Apple Silicon arm64。使用独立应用标识 `com.tradequill.importtest75` 的调试 `.app`，窗口配置为 900 × 600；全部样本为临时目录中的合成数据，未访问正式业务数据。

### 自动化与原生编译

- `pnpm format:check`、`pnpm build`（含 typecheck）、`cargo fmt --manifest-path src-tauri/Cargo.toml --check`、`pnpm check:rust` 通过。
- `pnpm exec vitest run --maxWorkers=2 --testTimeout=30000`：16 文件、108 个测试通过。首次默认并发运行遇到机器负载导致的 5 秒超时；本地降低并发并延长单测超时后通过，仓库及 CI 的默认设置未修改。
- `cargo test --manifest-path src-tauri/Cargo.toml --locked`：63 passed、1 ignored（既有系统钥匙串测试）。覆盖旧库迁移、源文件字节与修改时间、备份内容及保留 3 份、非法文件与迁移失败、三处替换故障回滚、启动中断恢复，以及回滚失败后等待中的替换被拒绝。
- `pnpm tauri build --debug --bundles app --config <临时验收配置>` 通过，生成并运行 macOS arm64 调试应用。配置只覆盖应用标识、名称与窗口尺寸；不是发布安装包、签名或公证验收。
- Standards 与 Spec 两项本地代码审查的有效发现均已修复并复审通过。

### macOS 真实桌面流程

- 本机预置客户 `Local safety contact`。取消系统文件选择、取消原生覆盖确认后，本机仍保留原数据，未生成安全备份。
- 选择带客户 `Import test contact` 的 schema 2 数据库，确认后显示带 `.tqbackup` 文件名的成功提示；客户页显示导入的客户，本机 schema 为 4。
- 回读首次安全备份，清单中的大小和 SHA-256 均匹配；包内数据库完整性检查通过，仍含加载前的 `Local safety contact`。加载后源文件的 SHA-256 和修改时间与加载前一致。
- 分别选择损坏文件、普通 SQLite 数据库、schema 99 的 TradeQuill 数据库，显示对应拒绝原因与“本机数据未改动”。后两项实测前后，本机数据库字节、修改时间与备份数量完全相同；三类拒绝的统一不变性另有 Rust 测试覆盖。
- 失败后选择入口仍可用；Tab/Shift+Tab 可聚焦选择按钮，Enter 打开系统文件选择，Escape 取消。
- 900 × 600 窗口下，浅色/深色的加载说明、选择按钮、成功/失败文案均无横向溢出，长备份文件名可换行；设置内容可滚动。加载和重新连接期间的导航禁用、完成后恢复由前端回归测试覆盖。

截图已滚动避开个人路径，仅显示合成验收数据：

- [浅色成功状态](assets/import-database/light-success.png)
- [深色成功状态](assets/import-database/dark-success.png)
- [深色失败状态](assets/import-database/dark-error.png)

### 集成复验与延迟响应回归

`9f04093`（合入 main #39 前）包含 main #79 的表单控件更新、本机暂存副本隔离和快照代次保护。`pnpm format:check`、`pnpm build` 与前端完整测试通过（17 文件、119 passed）；本票涉及的存储核心与 `be9becf` 一致，格式、Clippy 和完整测试通过（65 passed、1 ignored），新增覆盖 WAL 源目录不生成旁路文件以及未退出写入的源文件被拒绝。

用延迟 Promise 模拟旧数据库 IPC 响应最后到达：旧客户快照、旧交易快照成功、旧交易快照失败，以及旧请求收尾时新交易快照仍在加载，共 4 个场景在修正前稳定失败，增加工作区代次检查后全部通过。导入成功即让旧代次失效，其响应不再覆盖新数据、错误或加载状态。

`d227615` 合入 main #39 后再次执行格式、前端构建、Clippy 与完整测试：前端 17 文件、126 passed；Rust 67 passed、1 ignored。

后续两项保护由 Rust/前端回归测试验证，未重复原生桌面操作；上述桌面流程和截图仍对应 `ea5039a`，加载入口与视觉布局未改变。

### 未验证

Windows 原生界面、文件对话框和运行流程未在 Windows 实机执行；跨平台编译与测试以本 PR 最新提交的 GitHub Actions 结果为准。未做 NAS 实际传输、真实业务库导入、发布包签名或公证。空间预检、附件文件名 NFC 规范化、完整备份/恢复界面仍按 `backup-restore.md` 与 #81–#83 后续范围处理。

## 2026-11-30：#40 完整本地备份与恢复（实施与验收跟踪）

本节分别记录较早候选的自动化检查、最终候选的完整检查和真实安装包验收。备份与恢复核心、受控桌面 IPC 和数据管理界面已整合。#84 的场景按平台记录在本节末表：macOS 全部实测；Windows 的回滚、中断重启和备份期间拒绝以 Windows CI 的 Rust 测试为依据，Windows 低空间卷未验证。

### 较早集成候选的核心检查

环境：macOS 15.2、Apple Silicon arm64。集成候选 `2ab5ea9`；其 Rust 目录与受测 `7a60205` 完全一致，前端与受测 `add6cfb` 完全一致；关联草稿 PR [#87](https://github.com/Bald-M/TRADEQUILL/pull/87)。所有数据均为隔离临时目录中的合成客户、订单、成本、两版 PDF 原件和嵌套附件。

- `cargo test --lib --manifest-path src-tauri/Cargo.toml --locked -j1 -- --test-threads=1`：107 passed、1 ignored（既有系统钥匙串实测）。本机因其他任务占用内存而串行执行，未修改仓库或 CI 的检查设置。
- 完整测试包含备份核心 11 项、恢复核心 23 项，以及既有加载数据库与业务回归：覆盖完整业务/原件/版本/附件往返、预览和删除残留排除、真实 schema 2/3/4 迁移到 5、数据库与 ZIP 异常拒绝、NFC、路径冲突、符号链接根目录和只清理本次 `.partial`。
- 恢复测试逐表比较全部业务行、BLOB 与历史版本（仅排除待确认预览），比对附件哈希，并验证安全备份捕获实际确认时的数据；覆盖令牌取消/过期/重用、来源移走、托管安全备份轮换、各替换故障、日志状态与显式遗留清理。实际权限故障的红绿验证覆盖旧副本读取失败和恢复控制日志删除失败，均会阻止后续业务访问；共享资料原件与页面引用在备份恢复后保持一致。
- Windows 文件同步句柄按 `FlushFileBuffers` 的写权限要求处理；本地结果仍仅为 macOS 运行证据，Windows 运行与文件对话框不能据此记为通过。
- `cargo fmt --manifest-path src-tauri/Cargo.toml --check`、`cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings`、`git diff --check` 通过。
- 读写门测试验证备份先等待已在执行的命令完成，后来到达的命令立即被拒绝；失败回滚要求重启后，排队中的替换也被拒绝。
- 当时前端候选 `add6cfb` 的 `pnpm typecheck`、`pnpm format:check` 与相关组件/App 窄回归通过；完整前端测试和最终构建在该阶段尚待标准 CI。本机多文件无隔离诊断发生过 mock 相互影响，恢复默认隔离后相关用例通过；worker 启动超时未通过修改测试或门禁绕过。

### 最终候选检查

受测应用代码固定为 [`55e95e5`](https://github.com/Bald-M/TRADEQUILL/commit/55e95e552800b08cc424c5b4e39b0f34ac1169b3)，已整合 schema 5、搜索设置和 PDF 子进程修正。

- 本地 `pnpm build`（含类型检查）、`pnpm format:check`、Rust 格式、Clippy 全目标 `-D warnings`、`git diff --check` 和文档链接检查通过；受影响的前端回归为 6 文件、49 项通过。
- 完整 `cargo test --manifest-path src-tauri/Cargo.toml --locked -j 1 -- --test-threads=1`：117 项库测试通过、0 失败、1 项既有系统钥匙串实测忽略；binary/doc 目标通过。真实 PDF 子进程集成测试覆盖生产入口、页码、拒绝输入、六类进程故障、超时清理及重试。
- 取消恢复时暂存目录真实权限故障的 RED→GREEN 回归通过：清理错误会报告原因，令牌仍失效，现有业务数据保持可读；同一候选的 Standards 与 Spec 独立复核无未解决缺陷，保留一项非阻断的重复查询维护建议。
- [最终候选标准 CI](https://github.com/Bald-M/TRADEQUILL/actions/runs/46386434905)：macOS 和 Windows 的完整前端测试、构建、Rust 检查/测试与无安装包原生构建均通过。
- [最终候选安装包构建](https://github.com/Bald-M/TRADEQUILL/actions/runs/46386512980)：Windows x64 MSI/NSIS、macOS arm64 DMG 与 macOS Intel DMG 均成功。下列运行证据仅属于实际执行的平台。

### macOS arm64 最终安装包实测

环境：macOS 15.2、Apple Silicon arm64，TradeQuill 0.1.0，应用标识 `com.tradequill.desktop`。从上述工作流的 `TradeQuill_0.1.0_aarch64.dmg` 安装到隔离测试目录；DMG SHA-256 为 `80c9b50bd5d93c81696d1dd9aa93be2d66d56309867a32e3b839e8cfd311d418`。仅给测试子进程设置隔离 `HOME`，先在设置页核对实际数据库路径，再使用合成客户、交易、PDF 和附件；未读取真实业务数据。

- **创建与校验：**通过原生保存对话框创建 `mac-native-55e.tqbackup`（9,054 字节，SHA-256 `3d39dc81ec94ca69677b0654186977499b2a46f3ba4cfb0636bc1593e6c401a8`），再通过原生选择对话框执行校验，界面显示通过。独立检查全部条目、大小、哈希、SQLite 完整性和外键；24 张表的业务行、BLOB 和附件与备份前一致，待确认预览被清空，预览及已删除内容的探针字节未进入压实后的数据库。样本包含 2 位客户、1 份订单、1 份资料、3 个版本引用 2 份内容，以及 2 个附件。
- **完整恢复与刷新：**退出测试进程后修改合成客户（新增第 3 位）、资料标题、PDF 字节和附件，再启动同一安装包。确认页正确显示客户 3→2；回车默认取消，随后 Tab 到替换按钮并回车。实际替换期间显示进度且确认、取消与关闭按钮禁用；成功后显示安全备份文件名，工作空间重新连接，键盘焦点回到恢复入口。恢复后的全部 24 张表、PDF 原件、版本及附件与原生创建的备份一致；安全备份与替换前业务数据一致（清除待确认预览）。重新进入客户和同 ID 资料详情，旧修改内容消失，无需重启。
- **旧版本迁移：**分别通过最终包的真实 GUI 恢复 schema 2、3、4 归档到 schema 5，确认页显示升级目标且默认聚焦取消，恢复后重新连接并返回入口焦点。样本来自冻结的历史表结构，分别逐表核对 8、10、19 张原有表的原列和行；schema 4 另核对每版 PDF 字节、版本元数据、历史页联结和附件。全部完整性与外键检查通过，原归档 SHA-256 均未改变。
- **无效备份拒绝：**通过原生选择对话框逐一提交版本 99、截断、数据库字节篡改（保留原清单哈希并重算 ZIP CRC）、错误清单哈希、清单外条目和 `../outside.txt` 路径穿越归档，均拒绝并给出升级或重选可信备份的提示。普通 ZIP、改成备份后缀的无关 SQLite 和其他产品标识归档也分别被拒绝。整批前后的 24 张表、BLOB、附件指纹及安全备份列表不变，无暂存、恢复日志、旧副本或越界文件残留，全部原归档 SHA-256 未变。
- **真实空间不足：**将原生保存目标选为测试专用的 32 MiB HFS+ 卷（可用 225,280 字节），收到空间不足及检查保存位置的提示。现有全部业务数据不变，未产生最终备份、`.partial`、暂存或恢复日志残留。
- **实际替换失败回滚：**校验另一份有效备份后，仅移除该测试准备对象的暂存附件目录，再确认恢复。文件监测捕获真实 `swapping` 日志、原数据库已移入旧副本且原位置暂时不存在；附件移入失败后，界面报告原数据已保留及安全备份文件名。原数据库 inode、全部表、PDF 和附件回到原位，日志、暂存和旧副本清理完成，业务可继续访问。监测未捕获新数据库短暂移入的瞬间，不将该瞬间记为已观察。
- **实际进程中断与启动恢复：**下一次恢复中，监测到真实 `swapping` 日志及原数据库已在旧副本后，仅暂停并强杀隔离测试 PID（`SIGSTOP`→现场记录→`SIGKILL`）。重新启动同一安装包，原来的 24 张表、PDF 和附件完整恢复，日志与暂存清理，首页显示“上次恢复或加载数据库未完成，已保留恢复前数据。”及恢复前的 2 位客户。此项未覆盖 `committed` 阶段的清理。
- **重复恢复与保留策略：**连续两次恢复同一份 macOS GUI 创建的备份，均成功、重新连接并返回入口焦点；每次恢复后的完整 24 表、BLOB 和 2 个附件指纹都与来源归档一致。累计执行超过 4 次实际恢复后，安全备份仅保留最新 3 份，每份均独立通过归档条目、哈希、计数、schema 和 SQLite 健康检查。源归档 SHA-256 未变，日志、暂存和旧副本无残留。
- **窗口与键盘：**浅色 1280 × 820，浅色和深色 900 × 600 均检查；最小窗口截图为 1800 × 1200 像素（2×）。确认摘要和按钮可达，错误原因和下一步可滚动查看。原生创建、校验和恢复选择对话框分别以 Escape 取消；确认页默认取消、回车取消、Tab 后回车替换及恢复后焦点返回均通过。真实界面已观察进行中、成功、失败和拒绝四类状态；这不等于已在安装包中验证备份期间的同进程业务写命令拒绝。

原始应用窗口截图：

- [浅色：创建后校验通过](validation/issue40-backup/mac-light-verified.jpg)。
- [深色最小窗口：恢复确认](validation/issue40-backup/mac-dark-confirm-min.jpg)、[恢复成功与焦点返回](validation/issue40-backup/mac-dark-restored-min.jpg)、[损坏备份拒绝](validation/issue40-backup/mac-dark-corrupt-rejected-min.jpg)。
- [浅色最小窗口：真实空间不足](validation/issue40-backup/mac-light-lowspace-min.jpg)、[实际替换失败与回滚](validation/issue40-backup/mac-light-rollback-min.jpg)。

### Windows x64 安装包实测

环境：Windows Server 2025 Datacenter，10.0.26100（build 26100）、x64、交互桌面及 WebView2。安装最终候选工作流生成的 `TradeQuill_0.1.0_x64_en-US.msi`，SHA-256 为 `8fd40e38dedc8709dedc76bf3f60ec2b605bc78c72bbf7fdb57bdc46c777ac2c`；运行真实安装后的 TradeQuill 0.1.0。下列子项来自[安装包 GUI 验收运行](https://github.com/Bald-M/TRADEQUILL/actions/runs/46392191280)，原始日志与指纹的[工作流产物](https://github.com/Bald-M/TRADEQUILL/actions/runs/46392191280/artifacts/15364451311)保留 14 天。

- **schema 4→5：**通过原生文件对话框、确认和实际替换完成升级。独立核对 19 张原有表及资料内容，失败列表为空，目标数据库完整性和外键检查通过；产生安全备份且无暂存或日志残留。已人工复核真实成功界面、工作空间重连、安全备份文件名和入口焦点。
- **macOS→Windows：**实际选择上面 macOS GUI 创建、SHA-256 为 `3d39dc81ec94ca69677b0654186977499b2a46f3ba4cfb0636bc1593e6c401a8` 的归档，确认后整体恢复。独立比较来源归档与恢复后的指纹：24 张表、BLOB 和 2 个附件完全一致，数据库健康；安全备份存在，暂存及日志清理。已人工复核[真实跨平台恢复结果截图](validation/issue40-backup/windows-mac-cross-restore.png)，显示成功、重连、安全备份文件名及焦点返回。

后续 Windows 安装包 GUI 运行（交互桌面、原生文件对话框、真实安装的 TradeQuill 0.1.0；测试编排在临时分支，不进入产品代码）：

- [运行 46394518008](https://github.com/Bald-M/TRADEQUILL/actions/runs/46394518008)，安装包同上（候选 `55e95e5`，schema 5）。21 个场景依次执行：Windows 原生创建并校验备份（`sourcePlatform=windows`，待确认预览与删除内容探针未进入归档）、修改后完整恢复并无需重启刷新、连续 4 次以上恢复后仅保留 3 份安全备份、schema 2/3→5、高版本/截断/数据库字节篡改/错误哈希/清单外条目/路径穿越/schema 不一致/其他产品/无关数据库/普通 ZIP/改后缀 SQLite 共 11 类拒绝、确认页默认取消与 Escape、浅/深色 900 × 600 最小窗口。脚本对每个场景比对全部表、BLOB、附件指纹和暂存/日志残留，任一不符即令运行失败；本运行成功。
- [运行 46395572832](https://github.com/Bald-M/TRADEQUILL/actions/runs/46395572832)，同一安装包：准备恢复后真实等待 15 分钟再确认，界面显示“恢复确认已失效”，现有数据与安全备份不变、暂存清理。
- [运行 46399694836](https://github.com/Bald-M/TRADEQUILL/actions/runs/46399694836)，[`e8f205c` 安装包](https://github.com/Bald-M/TRADEQUILL/actions/runs/46396626473)（MSI SHA-256 `51d874d9044f2986aa59ac19e57dda71f6dbd0434668daa274da954b54685590`；与最终候选 `0311d12` 的应用代码相同，后者只增加测试）：Windows 自建 schema 5 归档恢复并升级到 schema 6；含非空人工答案的 schema 6 归档恢复；schema 6 下 Windows 原生创建、校验、修改后恢复并找回被删除的人工答案。
- 2026-11-30 人工复核了上述运行的关键截图（校验通过、恢复成功与重新连接、恢复后客户页、路径穿越与高版本拒绝、15 分钟失效、schema 2 升级确认、深色最小窗口确认页），与脚本的数据断言一致。`55e95e5` 运行属于上一候选的安装包；最终应用代码在 Windows 上的 GUI 证据为运行 46399694836。

![Windows 原生创建后校验通过](validation/issue40-backup/windows-backup-verified.png)

截图：[Windows 15 分钟失效](validation/issue40-backup/windows-expiry-rejected.png)、[schema 6 修改后恢复成功](validation/issue40-backup/windows-schema6-restored.png)。

### 最终应用代码的 macOS 补充实测

环境：macOS 15.2、Apple Silicon arm64；[`e8f205c` 安装包](https://github.com/Bald-M/TRADEQUILL/actions/runs/46396626473)的 `TradeQuill_0.1.0_aarch64.dmg`（SHA-256 `2ddc9ea79b597ff8fdebff43f68ff531ac568b58ffa92d0ebb91e9dfa295e4ae`），应用代码与 `0311d12` 相同。为避免界面自动化误操作本机其他 TradeQuill 实例，测试副本只修改 Info.plist 的应用标识并重新临时签名（去签名后的可执行文件仅 Mach-O 头 1 字节不同），数据目录使用独立 HOME 下的合成数据。

- **Windows→macOS：**恢复运行 46399694836 中 Windows GUI 创建的 schema 6 归档，25 张表、BLOB、附件及非空人工答案与来源一致，安全备份与恢复前一致，无残留。另以运行 46394518008 的 Windows 原生 schema 5 归档恢复到空数据，确认页显示“将升级到 schema 6”，恢复成功。
- **15 分钟失效：**准备恢复后等待 16 分 23 秒再点“替换为此备份”，显示“恢复确认已失效，请重新选择备份”。前后数据指纹（全部表、BLOB、附件、安全备份列表）完全一致，未生成安全备份，暂存目录已删除。
- **committed 遗留清理：**退出应用后按规格第 4.5 节构造 `committed` 状态（替换数据已就位、原数据在 `.restore-previous/<id>/`、日志为 `committed`）再启动。应用保留替换后的数据（3 位客户），删除日志与旧副本，完整性检查通过，首页无“上次恢复未完成”提示。这是构造的遗留状态，不是在提交瞬间强杀进程。
- **备份进行中：**加入 1.5 GiB 合成附件后创建备份，约 1 分钟内显示进行中，侧栏导航禁用，点击“客户管理”不跳转；完成后显示文件名、1,610,875,354 字节和 schema 6，导航恢复。独立校验归档条目与清单一致、全部 SHA-256 匹配。后端读写门对并发业务命令的拒绝无法从界面触发，由 Rust 测试覆盖。

截图：[15 分钟失效](validation/issue40-backup/mac-expiry-rejected.jpg)、[备份进行中导航禁用](validation/issue40-backup/mac-busy-backup-nav-blocked.jpg)、[committed 清理后首页](validation/issue40-backup/mac-committed-cleanup-home.jpg)。

### 合入 schema 7 后的检查

合并主分支 #92（竞品对比，schema 7 追加 `competitor_reports`）后，竞品命令同样经过共享读写门；完整恢复测试加入一份竞品报告并验证恢复后逐行一致，schema 5 归档恢复测试确认只追加空表。本机 `cargo test --lib` 133 项通过（1 项既有钥匙串实测忽略）、Clippy 与格式检查通过。上文安装包实测基于 schema 6 应用代码，schema 7 未重新打包和执行 GUI 验收。

### Windows 仅由自动化测试覆盖的场景

以下 Windows 场景未在安装包 GUI 中执行，经用户确认以 Windows CI 的 Rust 测试作为验收依据（`cargo test` 在 `windows-latest` 上运行，见 PR 最新 head 的标准 CI）：

- 替换失败回滚：`safety_backup_failure_and_every_swap_failure_preserve_original_bytes`、`a_commit_sync_failure_preserves_originals_and_never_rolls_back_under_committed_state`。
- 中断后重启与 `committed` 清理：`startup_recovers_every_partial_rename_and_preserves_true_orphan_originals`、`journal_cleanup_failure_during_startup_never_reports_the_workspace_ready`。
- 备份期间业务命令拒绝：读写门测试。
- 空间不足：没有专门的 Windows 自动化测试，按共享的预检代码路径处理，Windows 实际低空间卷未验证。
- 依赖 Unix 权限位的真实权限故障测试（`#[cfg(unix)]`）不在 Windows 上运行。

### 按平台的完整场景状态（#84）

下表对应[规格第 8 节](backup-restore.md#8-验收场景)。“通过”仅指该平台的实际安装包证据；“仅 Rust 测试”表示经用户确认以 Windows CI 的自动化测试作为该场景依据，未在安装包中实测。

| 场景                                          | macOS arm64 安装包                                                    | Windows x64 安装包                                        |
| --------------------------------------------- | --------------------------------------------------------------------- | --------------------------------------------------------- |
| 正常备份及独立校验                            | 通过，含预览和删除内容排除；最终代码另以 1.5 GiB 附件复验             | 通过，原生创建与校验，含预览和删除内容排除；schema 6 复验 |
| 备份期间业务命令拒绝                          | 界面通过：进行中导航禁用；后端拒绝由 Rust 测试覆盖                    | 仅 Rust 测试（Windows CI）                                |
| 完整恢复及恢复前安全备份                      | 通过，24 表、BLOB、版本和附件逐项一致；即时刷新                       | 通过，全部表、BLOB、附件一致；无需重启刷新；schema 6 复验 |
| 跨平台恢复                                    | Windows→macOS 通过（schema 5 与 schema 6 归档）                       | macOS→Windows 通过，含安全备份及清理                      |
| 低版本备份升级（schema 2、3，补充 4）         | 通过，schema 2/3/4→5；最终代码 5→6                                    | 通过，schema 2/3/4→5；最终代码 5→6                        |
| 高版本备份拒绝                                | 通过，清单与库均为 99；现有数据不变                                   | 通过，现有数据不变                                        |
| 截断、字节/哈希改动、清单外条目、路径穿越拒绝 | 通过，五种变体均实际拒绝，业务数据不变且无残留                        | 通过，另含 schema 不一致，业务数据不变且无残留            |
| 普通 ZIP / 非 TradeQuill 数据库拒绝           | 通过，含无关 SQLite 改后缀及其他产品标识归档                          | 通过，含无关 SQLite 改后缀及其他产品标识归档              |
| 真实卷空间不足                                | 通过，写入前拒绝且无输出或暂存残留                                    | 未验证（见上节）                                          |
| 实际替换失败后的回滚                          | 通过，原库实际移开后附件移入失败，全部原数据回位                      | 仅 Rust 测试（Windows CI）                                |
| 实际中断后重启与 committed 清理               | 通过：`swapping` 强杀后重启恢复；`committed` 以构造的遗留状态验证清理 | 仅 Rust 测试（Windows CI）                                |
| 重复恢复与最近 3 份安全备份                   | 通过，同源连续两次一致；仅保留最新 3 份且均独立校验通过               | 通过，4 次以上恢复后仅保留 3 份                           |
| 取消与 15 分钟令牌过期                        | 通过，默认回车及原生 Escape 取消；真实等待 16 分钟后拒绝              | 通过，默认取消与 Escape；真实等待 15 分钟后拒绝           |

较早 `3ca8e13` 安装包的 macOS schema 4→5 恢复和 Windows 原生窗口/文件对话框冒烟不替代本表最终候选结果。macOS Intel 仅完成包构建，未运行。签名、公证和正式发布不在本票平台验收范围内。

## 公开搜索配置与连接测试（Issue #18，第二个增量）

环境：2026-11-30，macOS Apple Silicon。基点 `c6194b8`，运行代码 `2f919d1`，测试证据修正 `671c40b`。本轮只补独立 Brave Search API 配置、凭据和固定公开查询连接测试；用户已确认首个数据源为 Brave。#18、#17 的完整验收保持未完成。

### 自动验证

- `pnpm install --frozen-lockfile`、`pnpm build`（含类型检查）、`pnpm format:check`、`cargo fmt --manifest-path src-tauri/Cargo.toml --check` 通过。构建有已有体积级别的 chunk 警告（约 540 kB），未改变拆包或门禁。
- `pnpm exec vitest run --maxWorkers=2 --testTimeout=30000`：最终全量前端测试 18 文件、143 项通过，含搜索专项 10 项；成功禁用用例明确确认 mock 保存返回值及无错误状态。
- `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings` 通过（本机隔离构建缓存、`CARGO_BUILD_JOBS=2`）。
- Rust 搜索专项 7 项通过：默认关闭/缺凭据不准备请求、非敏感设置持久化和损坏拒绝、独立凭据校验/清除、固定 GET 查询及实际来源解析、恶意指令只作文本、不合规来源省略、不伪造空结果、错误不回显 Key、重定向拒绝、256 KiB 上限、禁用/清除凭据取消已准备请求、在途取消后立即重试不被旧请求清除，以及写入失败保留原测试。
- 回环 HTTP 仅用于测试请求/响应边界，不代表真实 Brave 数据源或模型效果验收。首轮前端专项有一项在多任务高负载机器触发默认 5 秒超时；之后使用 `--maxWorkers=2 --testTimeout=30000` 的本机执行参数，不修改项目或 CI 的默认门禁。

### 原生桌面验收

使用独立应用标识 `com.tradequill.searchtest`、900 × 600 窗口的 macOS arm64 调试 `.app`。`CARGO_TARGET_DIR=<隔离构建缓存> CARGO_BUILD_JOBS=2 pnpm tauri build --debug --bundles app --config <临时验收配置>` 构建并运行；这不代表正式安装、签名、公证或 release 构建验收。

- 浅/深主题中搜索卡片、固定远端地址、公开查询、容量/时长/费用说明可达，没有横向裁切；未保存凭据时测试按钮禁用。未发送外部搜索请求。
- 点击启用、Tab/Enter 保存后徽标来自真实 IPC 保存结果；空格切换复选框、Tab 聚焦保存按钮，焦点环清晰；Enter 保存关闭后实际配置仅为 `{"enabled":false}`。
- 关闭搜索后客户页空状态和筛选正常；没有用空库导航代替真实客户/报价/跟进业务操作验收。
- 在独立 QA 目录把搜索设置文件改为损坏 JSON，重新进入设置显示默认关闭和修复提示；「保存搜索设置」恢复正常。退出重启后主题及关闭状态保留，无错误提示。QA 数据库 `integrity_check=ok`，schema 仍为 4。
- [浅色关闭](assets/validation/issue18-search/light-disabled-min.png)、[浅色查询与上限](assets/validation/issue18-search/light-query-min.png)、[深色启用](assets/validation/issue18-search/dark-enabled-min.png)、[深色键盘焦点](assets/validation/issue18-search/dark-keyboard-min.png)、[真实损坏设置提示](assets/validation/issue18-search/dark-settings-error-min.png)。截图仅隔离环境，无业务资料、密钥或个人路径。
- 在途加载/取消、服务端失败/空结果和安全文本渲染由上述回环与前端自动测试验证；没有在真实 Brave 服务或原生 UI 里伪造来源响应。

### 本地审查

Standards 和 Spec 两项独立审查通过（`671c40b`）。已修复迟到状态刷新恢复旧开关、刷新丢失开关草稿、写入/刷新双重失败丢失取消入口，以及同步取消命令等待钥匙串锁的问题。新增延迟响应和双重失败回归；测试明确断言保存成功且无错误提示。

### 未完成

尚未使用真实 Brave Key、Anthropic 或 OpenAI 兼容模型进行实测；未开通账号、采购搜索套餐或发送业务资料。Windows 原生界面、凭据管理器、安装包运行及 macOS Intel 实机未验证。未实现网页正文读取，未来需单独完成 DNS/IP、回环/内网/元数据地址和重定向等读取约束。线索智搜/评估、知识问答与竞品分析仍未实现。

### 合入 main #88 后的集成验证

集成知识资料内容复用（schema 5）时，冲突仅为本文件尾部的两份验收记录，均已保留；搜索实现没有改动。再次通过格式、类型检查、Rust 格式、Clippy 和 Rust 全量测试（79 passed、1 项既有钥匙串实测 ignored）。前端代码未改变，143 项前端结果仍对应此前已审查代码；最终远端检查按集成后的 PR head 核对。上面的 schema 4 桌面记录仍是历史实测，不作为 schema 5 的桌面验收。

## 知识资料内容复用验收（Issue #36）

日期：2026-11-30；macOS Apple Silicon arm64，Node.js 22.22.2、pnpm 11.19.0、Rust 1.98.0。运行代码为 `bde4f9b`，基点 `c6194b8`；本节后续提交仅补充验收记录。存储与迁移方案见 [知识资料内容复用](knowledge-content-storage.md)。

### 自动化验证

- `pnpm install --frozen-lockfile --ignore-scripts`（沿用已安装依赖）、`pnpm format:check`、`pnpm build`、`cargo fmt --manifest-path src-tauri/Cargo.toml --check` 与 `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets --locked -- -D warnings` 通过。
- `cargo test --manifest-path src-tauri/Cargo.toml --locked`：72 项通过、0 失败、1 项原有系统钥匙串测试按原配置忽略。包括新内容复用回归，以及原有高版本拒绝降级、旧客户业务、schema 2/3 升级和数据库加载/恢复回归。
- 前端默认并行运行出现多项 5 秒超时，单 worker 的默认超时重试仍有超时并中止；在本机同时运行多个构建的条件下，以 `pnpm exec vitest run --maxWorkers=1 --testTimeout=30000` 重跑，17 个文件、133 项全部通过。未改动前端或测试配置；远端标准配置结果以本任务 PR 最新 head 的 Checks 为准。

五项新增 Rust 回归的行为证据：

1. UTF-8 合成 TXT 原件 304,000 字节、解析正文 303,999 字节；连续更改标题、标签和确认状态 20 次，共 21 个版本，只保存 1 份内容，受管理容量始终为 607,999 字节。恰好此容量可保存，少 1 字节会拒绝；全部历史版本仍可读取同一正文。
2. 替换文件后原始字节与解析正文分别保留，容量包含旧、新两份内容。第三次替换故意超过容量时，当前版本、历史数量、内容数量保持不变，待确认预览仍可重试。
3. 两份文本资料共享内容，一份的历史仍引用原文时，删除另一份或释放过期预览不清除该内容；直接删除被引用内容被外键拒绝。删除最后一份资料后内容及解析页全部回收。
4. 冻结 schema 4 合成库升级并重复启动：重复原件与相同解析页合并；即使旧文件摘要相同，解析页不同也分别保留。保留页码、文件名、时间、历史版本、独立预览、旧客户及旧报价，`foreign_key_check` 无结果；跨资料共享的旧内容在删除其他资料后仍可读取。
5. 故意让迁移最后一步创建索引失败，确认旧版本号 4、原始字节、全部旧版本和解析页仍在，新表全部回滚；移除冲突后重试成功。

### macOS 真实桌面验证

`pnpm tauri build --debug --bundles app --config <临时验收配置>` 通过，并实际启动生成的 arm64 调试 `.app`。配置使用独立名称和标识 `com.tradequill.issue36.qa`、1000 × 720 窗口；复用上述已通过的前端构建，关闭重复的 before-build 命令。仅使用合成 schema 4 数据及独立数据目录，未访问正式业务库。

1. 启动后知识资料详情显示原正文和 v1/v2 历史。只读回查 schema 为 5、2 个版本只引用 1 份内容，受管理内容由升级前 124 字节减至 62 字节，`integrity_check=ok`。
2. 在真实表单仅更改标题、标签并保存，界面显示 v3 和原正文；数据库有 3 个版本、1 份内容，容量仍为 62 字节。
3. 通过系统文件选择器加载合成替换 TXT，核对提取预览并确认保存；详情显示 v4、新正文和 v1–v3 历史。只读核对 v1–v3 引用内容 1，v4 引用内容 2，旧、新原件及解析正文均完整，容量为 131 字节，外键检查无结果。
4. 完全退出再启动调试应用，标题、标签、v4 新正文及全部 4 个版本仍显示；旧客户/询盘/报价/样品计数保留。

### 平台范围

Windows/macOS Intel 实机流程、安装包安装、签名及公证未执行；无额外发布或部署。schema 5 不支持原地降级；升级前退出应用并备份完整应用数据目录，回退时恢复升级前备份，不能改小 `user_version`。

## 2026-11-30：#38 PDF 子进程与桌面验证

基线 `c6194b8`，受测运行代码 `13b75bf`；macOS 15.2、Apple Silicon arm64。使用独立应用标识 `com.tradequill.issue38.validation`、900 × 600 调试应用与合成 PDF/旧业务记录，未读取正式业务目录。首次验收时 main 为 schema 4；当时从冻结的 schema 2 业务表加 `catalog_schema3.sql` 组成 schema 3 旧库，以此验证升级保留数据。

### 首次自动回归（`356741b`）

- `pnpm install --frozen-lockfile --offline`、`pnpm build`（含类型检查）、`pnpm format:check` 通过；`pnpm exec vitest run --maxWorkers=2 --testTimeout=30000`：17 文件、133 passed。本机使用有限并发，仓库与 CI 的默认参数未修改。
- `cargo fmt --manifest-path src-tauri/Cargo.toml --check` 通过；`cargo test --manifest-path src-tauri/Cargo.toml --locked`：68 passed、1 ignored（既有系统钥匙串测试），另有 `pdf_process` 原生集成测试通过。`cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` 通过；心跳循环改用有界范围后，相关进程集成测试再次通过。
- 可单独复现生产链：`cargo test --manifest-path src-tauri/Cargo.toml --locked --test pdf_process`。测试通过 Cargo 提供的真实应用可执行文件启动 `--tradequill-extract-pdf`，以 stdin 输入合成三页 PDF，并经生产进程管理代码读取 stdout JSON。第 1 页为 `Synthetic steel`，第 2 页只有图片且文字为空，第 3 页为 `MOQ 100 pieces`；页面位置不因空白文字页移动。扫描件、损坏 PDF 和超过 5 MiB 的输入返回对应错误。
- 原生测试可执行文件同时充当故障子进程，覆盖异常退出、非 JSON、输出超过 4 MB、成功 JSON 却无页面，以及不读 stdin／读完输入但不结束 stdout。前者使用真实 10 秒上限，后者注入 2 秒上限加速测试；生产仍为 10 秒。超时后心跳停止，读写线程结束，每次失败后均能重新提取真实 PDF；整个测试有 45 秒看门狗，避免清理回归无限阻塞 CI。
- 空页面响应在修正前稳定失败（`unwrap_err()` 收到 `Ok([])`），增加最小校验后通过。未增加生产故障开关、外部脚本依赖或前端进程配置入口。
- 持久化回归在同一解析失败边界注入各类错误，核对资料、版本、页面和预览表数量不变，已有内容与版本不变；确认版本冲突不消费有效预览、不产生部分记录，重试成功后保留两版且重启仍可读取。现有 schema 2/3 升级、迁移回滚、重复启动和高版本拒绝测试继续通过。

### 首次 macOS 实际桌面验收（schema 4）

- `pnpm tauri build --debug --bundles app --config <隔离验收配置>` 生成并实际运行独立调试 `.app`。配置只覆盖应用名称、标识、900 × 600 窗口及跳过已单独完成的前端构建；这不是安装包、正式签名或公证验收。
- 从 schema 3 启动后变为 schema 4；客户页保留 `Legacy Buyer`、原询盘、USD 1234.56 旧报价和样品数量。知识库仍能打开 `Legacy schema 3 material` 的原文和 v1。升级前后及重启后只读逐行比对冻结的客户、询盘、旧报价、样品、样品进度、跟进和提醒记录，全部相同。
- 通过真实系统文件选择器选择 `text.pdf`，显示三页预览，第 2 页只有图片、提取文字为空，第 3 页为 `MOQ 100 pieces`。未确认时尝试保存被阻止，标题、来源和预览保留；此时数据库只有原有 1 份资料/1 个版本和 1 条待确认预览。用空格操作确认框，再以 Tab/Enter 保存，才新增 `Issue38 PDF` v1（草稿、仅内部）。
- 本地搜索 `MOQ` 命中 v1 第 3 页；点击结果后焦点定位第 3 页，滚动后可见对应原文。900 × 600 下浅色/深色的页码、空文字页、文本及来源布局可读，无页面横向溢出。
- 对已保存 PDF 分别选择损坏文件和图片扫描件进行替换，显示损坏原因/不提供 OCR 的提示，保留标题、来源和现行文件。两次失败后只读检查为 2 份资料、2 个版本、4 页、0 个待确认预览；PDF 原件字节、SHA-256 和 v1 均未改变。
- 失败后同一表单重新选择 `replacement.pdf`，成功预览第 3 页 `MOQ 200 pieces`，再次显式确认后保存 v2。完全退出并重新启动 `.app`，深色主题、旧产品、旧资料和 PDF 两个版本都保留；检索 `MOQ` 只命中现行 v2 第 3 页。
- 最终只读检查 `integrity_check=ok`、schema 4；2 份资料、3 个版本、7 页、0 个待确认预览。两个 PDF 版本各自的原件字节与 SHA-256 均匹配合成样本，旧业务逐行比较仍一致。验收应用已退出。

截图仅包含合成资料，1800 × 1200 Retina 像素对应 900 × 600 逻辑窗口：[浅色三页原文](validation/issue38/pdf-pages-light.png)、[深色三页原文](validation/issue38/pdf-pages-dark.png)、[损坏替换失败](validation/issue38/pdf-replacement-failure-dark.png)、[重启后 v2 原文](validation/issue38/pdf-restart-dark.png)。

### schema 5 主分支整合复验

首次候选 `356741b` 的双平台 CI 通过后，main 合入 `65e38a1`（#88，共享资料内容、schema 5）。本次保留该存储实现和完整回归，将失败原子性断言扩展到 `knowledge_contents` / `knowledge_content_pages`，同时检查没有孤立内容。受测运行代码为 `eb15507`；下述原生应用由相同运行源码构建，后续仅补充本节记录和截图。

- macOS 15.2 arm64：Rust 单元测试 73 passed、1 ignored，`pdf_process` 原生进程测试通过。首次并行原生构建使 doc-test 依赖产物失效；停止共享产物目录的并行编译后，统一 Tauri CLI 的 `MACOSX_DEPLOYMENT_TARGET=10.13`，串行 `cargo test --manifest-path src-tauri/Cargo.toml --locked --doc`（0 项）、Clippy 全目标 `-D warnings`、Rust 格式及 `pnpm format:check` 全部通过。未用忽略测试或修改检查配置处理该环境问题。
- 以独立标识 `com.tradequill.issue38.schema5` 构建并实际运行 900 × 600 调试 `.app`，仅使用新建合成库。首次启动从冻结 schema 3 直接迁移至 5；旧客户/询盘/报价/样品等全部业务记录逐行相同，旧产品与 `Legacy schema 3 material` v1 正文仍能在界面打开。
- 通过真实文件选择器导入三页 `text.pdf`：第 2 页仅有图片，第 3 页为 `MOQ 100 pieces`。未确认时保存被阻止；显式确认后使用 Tab/Enter 保存 v1，本地检索命中第 3 页。
- 损坏和扫描 PDF 替换均显示对应错误并保留输入及现行文件。损坏替换后只读核对资料/版本/内容/内容页/预览数量为 `2/2/2/4/0`，原件字节、SHA-256 与现行 v1 不变。随后在同一表单重选有效 `replacement.pdf`，确认后保存 v2（第 3 页为 `MOQ 200 pieces`）。
- 切换深色主题，完全退出并重启，旧业务、两版 PDF、深色主题均保留；检索只命中现行 v2 第 3 页。最终 schema 5、`integrity_check=ok`、`foreign_key_check` 无结果；资料/版本/内容/内容页/预览为 `2/3/3/7/0`。两个 PDF 版本的原件字节和 SHA-256 均匹配样本，旧业务仍逐行相同，验收进程已退出。

当前 schema 5 的合成数据截图：[扫描件替换失败（浅色）](validation/issue38/schema5-failure-light.png)、[重启后现行 v2（深色）](validation/issue38/schema5-restart-dark.png)。上面的四张 schema 4 截图仅表示首次候选；最终双平台自动检查以 PR #90 最新 head 的 Checks 为准，不能替代 Windows 实机验收。

最终提交另整合 main `a5bc8cd` 的独立搜索设置；冲突仅为更新日志新增条目，双方内容均保留。PDF、产品知识库和 SQLite 存储运行源码与 `eb15507` 相同，worker 仍在 Tauri 初始化之前返回，上述桌面证据适用于本票 PDF 范围；搜索配置新增界面沿用上游验收，最终完整前后端检查以 PR 最新 head 的 CI 为准。

### 验证边界

历史 PDF/知识库截图见上文 Issue #11/#23；不能替代本节当前版本的实际结果。Windows x64 原生编译与自动测试以本 PR 最新 SHA 的 CI 为准；Windows 实机 WebView、macOS Intel 实机、安装包安装、正式签名和公证未执行，均保持未验证。未执行额外部署。

## Issue #34 物流信息保存后继续更正

环境：2026-11-30，macOS Apple Silicon；受测代码 `40097da`。`pnpm tauri build --debug --bundles app --config <隔离验收配置>` 生成独立标识 `com.tradequill.issue34.qa` 的调试 `.app`，以临时 `HOME` 启动；隔离空数据库中只写入 1 位合成客户和 1 份"已寄出"样品。未访问正式业务数据库。

### 自动验证

- `pnpm vitest run src/components/business/ --testTimeout=60000` 通过 4 个文件、42 项；新增 4 项 `ShipmentForm` 用例在修复前全部失败。本机并发负载高，默认 5 秒超时会让无关用例超时，未修改测试门禁。
- `pnpm build`（含类型检查）与改动文件 Prettier 检查通过；PR CI 的 macOS 与 Windows 检查通过。

### 真实 macOS WebView

1. 浅色 1280×820：首次保存 `DHL` / `QA34-T1` 后显示"物流信息已保存。"，保存按钮恢复可用；继续输入后提示消失。不离开页面再次修改并保存，数据库为第二次的值。
2. 临时将隔离数据库设为只读后保存，真实 IPC 返回 `attempt to write a readonly database`，输入保留、按钮可用；恢复权限后直接重试成功。
3. 深色 900×600：无横向裁切；通过 Tab 到保存按钮、Enter 提交，重复只读失败与重试，均符合预期。切回浅色 900×600 后显示正常。
4. 只读核对：样品 1 的物流为最后一次成功值 `DHLUPUPS` / `QA34-T1QA34-TQA34-T2UPS-3-D`（后台键盘自动化无法全选，修改以追加方式输入），阶段仍为 `sent`，进度记录未增加，`integrity_check=ok`。

截图仅含合成资料：[首次保存](validation/issue34/first-save-light-1280.jpg)、[再次更正保存](validation/issue34/second-save-light-1280.jpg)、[写入失败](validation/issue34/write-failure-light-1280.jpg)、[重试成功](validation/issue34/retry-saved-light-1280.jpg)、[深色最小窗口写入失败](validation/issue34/write-failure-dark-min.jpg)、[深色最小窗口重试成功](validation/issue34/retry-saved-dark-min.jpg)、[浅色最小窗口](validation/issue34/saved-light-min.jpg)。

### 验证边界

"写入成功但刷新失败"无法在真实应用中稳定注入，只由组件测试覆盖（只重试读取、不重复写入、二次失败重新聚焦错误）。WebKit 后台窗口不绘制焦点样式，成功提示获得焦点未在桌面截图中确认。Windows 实机 WebView、macOS Intel、安装包安装、签名和公证未执行。未执行额外部署。

## v0.0.1 发布构建（Issue #139）

环境：2026-12-07；发布提交 `8f81063`（tag `v0.0.1`，PR #144 合入后）。

### 构建与发布

- 发布前 PR #144 的 Desktop checks（run 47817599642）macOS 与 Windows 均通过。
- `package.yml` 在 tag `v0.0.1` 上构建（Desktop packages run 47821956164），三个任务均成功：Windows x64（`x86_64-pc-windows-msvc`，MSI 与 NSIS）、macOS Apple Silicon（`aarch64-apple-darwin`，dmg）、macOS Intel（`x86_64-apple-darwin`，dmg）。
- 下载的两个 dmg 均可挂载，`Info.plist` 版本为 `0.0.1`，主程序架构分别为 `arm64` 与 `x86_64`。
- [GitHub Release v0.0.1](https://github.com/Bald-M/TRADEQUILL/releases/tag/v0.0.1) 附四个安装包和 `SHA256SUMS.txt`，SHA-256 由下载后的文件计算。

### 未验证

- 未从 Release 安装包在 macOS 或 Windows 上实际安装并启动；在已装 0.1.0 的 Windows 上覆盖安装或需先卸载的结果未记录。
- 安装包未签名、未公证（macOS 仅 ad-hoc 签名）。
- #133–#137 及 Sprint 2 预览功能的验收不在本次范围。
