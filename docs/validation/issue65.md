# Issue #65 运营界面骨架验收

环境：2026-12-02，macOS Apple Silicon；受测代码 `631b1e8`。

## 已验证

- `pnpm format:check`、`pnpm build` 通过。
- `pnpm vitest run --testTimeout=60000`：28 个文件、273 项通过。另有一次在修复前按默认 5 秒超时的完整运行：本机负载约 63，`UnsavedNavigation` 一项以 5089ms 超时，单独重跑通过；未修改测试门禁。
- 浏览器预览（Vite 生产构建），900 × 600：侧栏在中部滚动、底部数据边界提示可见；分工表局部横向滚动，页面无横向溢出；浅色与深色主题下的运营总览、深色占位页；聚焦导航项后按 Enter 可打开页面。1280 × 820 深色总览在 `a270c21` 之前的构建上查看。
- 未连接本地工作区（失败）状态：运营页面沿用全局提示与重试按钮。
- `pnpm tauri build --debug --bundles app`（独立标识 `com.tradequill.issue65.qa`）构建成功，应用能启动并在临时 HOME 中建立隔离数据库。

截图：[总览（浅色）](issue65/overview-light-900.jpg)、[总览（深色）](issue65/overview-dark-900.jpg)、[占位页（深色）](issue65/placeholder-dark-900.jpg)。

## 未验证

- macOS 真实 WebView 的界面操作、主题和键盘验收：未取得操作该窗口的授权，未执行。
- Windows 实机：未执行。
- 加载状态截图未留存。本单页面不读取运营数据，没有空状态数据分支。

浏览器预览不替代桌面验收。
