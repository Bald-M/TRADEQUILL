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

## 未验证

- Windows 实机：未执行。
- 桌面失败状态与加载状态：未在应用里人为制造，只由组件测试覆盖。
- 来源单选框的方向键切换：桌面上按右方向键未改变选择，当时焦点很可能不在单选框上，未复测确认。
- 状态推进（`advance`）和上报异常（`report_exception`）没有界面入口，桌面上用 sqlite 写入合成状态代替；Agent 接入见 #64、#76，留/砍评审界面见 #68。
- 团队实时同步（#71）不在本单范围，看板只刷新本机数据。
