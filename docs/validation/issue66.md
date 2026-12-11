# Issue #66 选品任务看板验收

环境：2026-12-10，macOS Apple Silicon；受测代码 `125c177`。

## 已验证

- `pnpm format:check`、`pnpm build`、`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings` 通过。
- `cargo test --workspace`：amazon-core 20 项、amazon-ops 22 项、应用 249 项通过，1 项（钥匙串）按原样忽略。
- `pnpm vitest run`：33 个文件、320 项通过；看板的加载、失败重试、空状态、筛选、预估、新建失败、确认与焦点归还、指派过期报错由组件测试覆盖。
- 迁移：schema 15 → 16 在事务内加列，人为阻断时整体回滚；旧中文状态 `待领取` 迁为 `pending`；重复启动保留任务；高版本 schema 仍拒绝打开。

## 真实 macOS WebView

`pnpm tauri build --debug --bundles app`，独立标识 `com.tradequill.issue66.qa`，临时 HOME 和新建数据库，未访问正式业务数据库。数据全部为合成数据：一条 `selection.quotaEstimate/asin = 15` 参数，以及用 sqlite 直接写入的状态、异常、P2 建议和已取消任务。

1. 空看板：只有一个「新建任务」按钮和说明文字（此步在同分支评审修复前的构建上查看）。
2. 新建任务：类目节点任务未维护参数时，预估行显示「暂无法预估次数消耗」及缺少的参数名；切到竞品 ASIN 后显示「预估消耗约 15 次卖家精灵调用」与参数版本和生效日期。输入小写 ASIN 后，保存的输入和卡片显示为大写 `B0QA000001`；该任务由修复前的构建创建，标题仍是小写，现由 Rust 用规范化后的值生成标题（单元测试覆盖，桌面未复测）。
3. 列与卡片（浅色 1280 × 820）：十一个状态列加「异常」「已取消」可横向滚动；初筛中卡片显示「P2 待判定 2」；异常卡片显示原状态「待补价」、「费率过期」和备注；已取消卡片显示原状态「待评审」，只保留指派和重跑。
4. 异常已处理：点「已处理」后卡片回到「待补价」列；审计日志新增一行，`updated_by = human:local`，hold 由 `exception` 变为空，`PRAGMA integrity_check` 为 ok。
5. 键盘：打开取消确认后焦点在「保留」，按 Enter 关闭确认且焦点回到「取消任务」；再按 Enter 打开、Shift+Tab 到「确认取消」、Enter 后任务移入「已取消」列。
6. 深色主题，900 × 600（拖到窗口下限）：筛选改为两列两行，看板在页面内横向滚动，页面无横向溢出。

截图：[空看板](issue66/desktop-empty-light-1280.jpg)、[次数预估](issue66/desktop-quota-estimate-light.jpg)、[看板（浅色 1280）](issue66/desktop-board-light-1280.jpg)、[异常与已取消列](issue66/desktop-exception-cancelled-light-1280.jpg)、[取消确认](issue66/desktop-cancel-confirm-light.jpg)、[看板（深色 900 × 600）](issue66/desktop-board-dark-900.jpg)。

## 2026-12-11 补测 macOS 缺口

受测代码 `ef7e4e1`（main）及修复后的工作区，同一独立标识调试应用和临时 HOME，深色主题、1280 × 820。

1. 来源单选框方向键：从「类目节点」输入框按 Shift+Tab 聚焦选中的单选框，按右方向键依次切到「关键词」「竞品 ASIN」，输入框标签、占位与次数预估随之更新；在最后一项再按右方向键停在原处。上次未切换是焦点不在单选框上，不是缺陷。
2. 发现并修复：深色主题下原生单选框按浅色样式绘制，未选项是白色实心圆、选中项是灰色带点，容易看反。单选框加 `dark:scheme-dark` 后，选中项为浅色带点、未选项为深灰；浅色主题不变。重建应用后复测通过。
3. 失败状态：在临时库里把 `ops_tasks` 改名制造读取失败。已有内容时点「刷新」，看板保留上次内容并提示失败；提示原为「请重试。。下面是…」双句号，已修复并补组件测试。离开再进入看板时显示「读取任务看板失败」和「重试」；把表改回后点「重试」，看板恢复。`PRAGMA integrity_check` 为 ok，`foreign_key_check` 无输出。

截图：[单选框修复前（深色）](issue66/desktop-source-radios-dark-before.jpg)、[单选框修复后（深色）](issue66/desktop-source-radios-dark-after.jpg)、[刷新失败双句号（修复前）](issue66/desktop-refresh-failure-before.jpg)、[读取失败与重试](issue66/desktop-load-failure-dark.jpg)。

## Windows 实机

2026-12-11，Windows 10 x64（19044）。受测代码 `7543c52`，即 main `ac8587d` 只把应用名和标识改为 `TradeQuill QA66` / `com.tradequill.issue66.qa`（临时分支，不合并）；GitHub Actions「Desktop packages」构建的 NSIS 安装包，在 Windows 上用 `certutil` 核对 SHA-256 与 Mac 端一致，静默安装到独立目录，空数据库，未访问正式业务数据。经 UU 远程操作，画面经远程传输有压缩，细节以 macOS 截图为准。

1. 空看板只显示一个「新建任务」按钮。
2. 新建表单：没有生效参数时显示「暂无法预估次数消耗」及对应参数键；从输入框按 Shift+Tab 回到单选框，右方向键依次切到「关键词」「竞品 ASIN」，标签与参数键随之变化。
3. 以小写 `b0qa660001` 新建竞品 ASIN 任务，卡片显示为 `B0QA660001`，位于「待领取」。
4. 暂停后卡片显示「已暂停」，操作变为指派、恢复、重跑、取消任务。
5. 取消确认：按 Enter 落在「保留」，任务不变、焦点回到「取消任务」；再按 Enter 打开确认并点「确认取消」，卡片移到「已取消」列，显示「原状态：待领取」。
6. 深色主题：新建表单里选中的单选框为浅色、未选项为深灰，可以区分。
7. 最小窗口：从默认尺寸拖小，宽度停在约 900、高度不再缩小；筛选器两列换行，看板在自身区域横向滚动，侧栏可滚动，页面无横向溢出。

截图：[空看板（浅色）](issue66/windows-empty-light.jpg)、[暂停](issue66/windows-paused-light.jpg)、[已取消列](issue66/windows-cancelled-light.jpg)、[新建表单（深色）](issue66/windows-new-task-dark.jpg)、[最小窗口（深色）](issue66/windows-min-dark.jpg)。

### 失败状态与审计补测

同日、同一安装和数据库，深色主题。机器上的 Python 3.13 自带 `sqlite3` 模块，用它只读查库，并在应用运行时临时改表名制造失败。

1. 审计：`ops_audit_log` 有三行，依次是新建（版本 1）、暂停（版本 2，hold 空 → `paused`）、取消（版本 3，hold `paused` → `cancelled`），`updated_by` 都是 `human:local`；`PRAGMA integrity_check` 为 ok，`foreign_key_check` 无输出。
2. 刷新失败：把 `ops_tasks` 改名后点「刷新」，看板顶部显示「刷新失败：运营数据操作失败，请重试。下面是上次读取的内容。」（单个句号），「已取消」列仍保留原卡片。
3. 读取失败：离开再进入看板，显示「读取任务看板失败：运营数据操作失败，请重试。」和「重试」，「新建任务」按钮隐藏。
4. 恢复：把表改回原名（任务 1 条，`integrity_check` 为 ok，`foreign_key_check` 无输出）后点「重试」，看板恢复，失败提示消失。

截图：[刷新失败（深色）](issue66/windows-refresh-failure-dark.jpg)、[读取失败（深色）](issue66/windows-load-failure-dark.jpg)。

## 未验证

- 加载状态：读取太快，桌面上看不到，只由组件测试覆盖。
- 状态推进（`advance`）和上报异常（`report_exception`）没有界面入口，桌面上用 sqlite 写入合成状态代替；Agent 接入见 #64、#76，留/砍评审界面见 #68。
- 团队实时同步（#71）不在本单范围，看板只刷新本机数据。
