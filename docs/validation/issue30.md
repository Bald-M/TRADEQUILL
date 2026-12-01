# Issue #30 切换页面时保护未保存的业务输入

## 2026-12-01 自动验证

环境：macOS Apple Silicon，Node.js 22.22.2、pnpm 11.19.0；受测代码提交 `9d39d2c`，后续仅补充验收记录。

- `pnpm exec vitest run --maxWorkers=2 --testTimeout=60000`：24 个文件、213 个测试全部通过。本机同时运行其他构建，限制并发并延长用例超时；较早的默认并发运行出现超时，未将其计为通过。
- `pnpm typecheck`、`pnpm build`、`pnpm format:check` 通过。生产构建有既有的单个资源超过 500 kB 提示。
- `src/AppCatalogNavigation.test.tsx`：未编辑直接切换、当前页入口不误提示、继续编辑/放弃、知识库分区、保存后离开、保存中导航、写入失败、已写入但刷新失败，以及客户和交易跨页入口。
- `src/components/business/UnsavedNavigation.test.tsx`：询盘编辑对象切换；筛选保留/隐藏当前客户；跟进保存中再次切换；放弃后重置仍挂载的样品草稿；折叠样品校验失败后展开并归还错误焦点。
- `src/components/business/BusinessForms.test.tsx`：写入后刷新失败锁定已提交输入，保留关闭入口，避免新输入被误当成已保存。
- `src/components/catalog/CatalogWorkspace.test.tsx` 与交易工作区测试：产品、知识资料、供货与订单内部记录切换的继续编辑和放弃行为。原有问答、竞品、文件预览和保存失败测试一并通过。
- Standards 与 Spec 两项独立本地审查均通过，无未解决发现。
- 本票未修改 Rust、SQLite schema 或 IPC；Rust 格式、Clippy、测试及双平台原生编译由 PR 最新提交的 CI 覆盖，以远端实际结果为准。

## 原分支的 2026-11-30 桌面记录

环境：macOS Apple Silicon；隔离应用标识 `com.tradequill.qa30`，独立数据目录，临时数据已移入废纸篓。该记录来自本任务原有分支，不能代替后续代码的复验。

- 新建客户填写姓名，点击侧栏「工作台」后出现未保存提示；继续编辑保留姓名并返回输入焦点；保存后离开写入客户并进入工作台。
- 深色主题下产品只填名称后保存离开，校验失败留在原页并保留输入；放弃后离开不创建产品。

## 本次桌面复验

环境：macOS Apple Silicon；受测代码提交 `9d39d2c`，`pnpm tauri build --debug --bundles app`，隔离应用标识 `com.tradequill.qa30`，窗口以 900 × 600 最小尺寸打开，深色主题；临时数据已移入废纸篓。

- 新建客户填写姓名后点击侧栏「工作台」：900 × 600 下弹窗完整显示，三个按钮可见可点。
- 按 Escape 关闭弹窗：姓名保留，焦点回到姓名输入框（继续键入直接追加）。
- 再次切换并选择「保存后离开」：客户写入成功并进入工作台，摘要显示 1 位客户。

## 未验证项

- 本次桌面复验未覆盖记录切换、交易和知识库表单的弹窗流程，由自动行为测试覆盖。
- Windows 实机交互、安装与签名；Windows CI 的编译和测试不代替实机验收。
- 桌面端写入失败、刷新失败与保存中重复导航故障注入，仅由自动行为测试覆盖。
