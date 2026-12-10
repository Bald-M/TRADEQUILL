# Issue #138 AI 对话验收记录

候选代码：`ec769bc`（之后只改文档）。环境：macOS 15.2 Apple Silicon。

## 自动验证

- `pnpm format:check`、`pnpm build`（含 `tsc`）、`cargo fmt --check`、`pnpm check:rust`（Clippy `-D warnings`）通过。
- `cargo test`：248 通过、1 忽略；其中 16 条为对话测试（会话增删改、历史合并与截取、重新生成替换、两种 SSE 格式及 UTF-8 跨块、流中错误隐藏密钥、无正文报错、停止、数据库替换后拒绝写入、schema 14→15 升级失败回滚与重复启动保留数据）。
- `vitest`：AI 对话组件 8 条测试通过。
- GitHub Actions `check`：macos-latest、windows-latest 均通过。

## macOS 真实桌面验证

`pnpm tauri build --debug --bundles app` 生成的调试应用，使用独立名称和标识 `com.tradequill.issue138.qa`、独立数据目录，未访问正式业务库。密钥从系统钥匙串读取（首次读取由用户在系统弹窗中允许），只用测试会话内容。

1. AI 未启用时，「AI 对话」显示「还不能开始对话」和「前往设置」，按钮跳到设置页；浅色、深色均正常。设置页显示数据库版本 15。
2. 在设置页启用 AI 并选 DeepSeek 后，已打开的对话页自动显示会话列表；新建会话后标题由第一条消息自动生成。
3. 真实多轮对话（共 3 轮，跨服务商）：
   - 第 1 轮 DeepSeek `deepseek-flash`：用 Shift+Enter 输入两行，Enter 发送；流式回复，显示服务、模型、时间和「输入 52 · 输出 109 tokens」。
   - 第 2 轮 DeepSeek：回复正确引用第 1 轮内容。
   - 会话中切换到 ChatGPT `gpt-6.2-sol`，第 3 轮回复正确引用第 1 轮内容，元数据显示 ChatGPT（OpenAI）。Claude 因未保存 Key 显示「（未配置）」且不可选。
4. 重新生成：只读核对数据库，最后一条回复被替换为新记录，旧记录删除。生成期间旧回复仍显示，完成后被替换。
5. 停止：长回复生成中按 Esc，已收到的部分保留并标「已中断」，token 显示「未知」，下方提示已停止并可重新生成。
6. 错误：选择非对话模型 `gpt-live-1.1` 发送，显示「模型不存在或当前账户不可用，请重新选择模型（HTTP 404：…）」和「重试」，用户消息保留。
7. 会话重命名（Enter 保存）；删除时列表项内确认「删除后无法恢复」，确认后会话移除。
8. 窗口缩到最小约 900 × 600：会话列表与对话区上下排列，页面可滚动，输入框、发送和错误提示可用。
9. 完全退出再启动：会话标题、全部消息、「已中断」标记和会话的模型选择保留。

## Windows 实机验证

用与本分支相同代码、只把名称和标识改为 `TradeQuill QA 138` / `com.tradequill.issue138.qa` 的临时分支，由 GitHub Actions「Desktop packages」生成 NSIS 安装包，SHA-256 与产物一致后静默安装到独立目录；数据目录为 `%APPDATA%\com.tradequill.issue138.qa`，未触碰正式安装和数据。机器为 Windows x64（经远程桌面操作），只测 DeepSeek，Key 由用户在应用设置页自行保存。

1. AI 未启用时「AI 对话」显示「还不能开始对话」，浅色、深色均正常；设置页数据库版本 15。
2. DeepSeek `deepseek-v4-pro` 两轮：Shift+Enter 换行、Enter 发送，流式回复，第 2 轮正确引用第 1 轮；元数据显示服务、模型、时间和 token。标题自动生成。
3. 会话中改用 `deepseek-flash` 发第 3 轮长回复，生成中按 Esc，部分回复保留并标「已中断」、token 显示「未知」；点「重新生成」后被完整回复替换，提示消失。
4. 窗口缩到最小：上下排列，滚到底部后输入框、发送和模型选择可用。
5. 关闭窗口再启动：会话、全部消息和模型选择保留。

## 验证边界

- Claude（Anthropic）真实对话由用户在自己的环境中实测通过（2026-12-07 口头确认），本记录未包含其过程细节。
- Windows 上只测了 DeepSeek；OpenAI、Claude 在 Windows 上未做真实请求。
- 截图未提交。AI 未启用时不发请求由代码和组件测试保证，桌面上未抓包确认。
