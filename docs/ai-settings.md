# AI 服务设置

对应 Issue #18（Epic #17）。本文记录 AI 模型服务配置的现行行为、数据流和限制。第一版不含 AI；本功能属于后续版本，目前提供模型及独立公开搜索的配置、凭据和连接测试，不包含线索智搜、竞品分析或模型生成知识问答。本地人工问答草稿不调用模型，见 [取材与草稿规则](knowledge-answers.md)。

## 范围

- 厂商：DeepSeek、ChatGPT（OpenAI）、Claude（Anthropic），设置页每家一个页签。各页签分别保存 API Key；一次只启用一家（页签上标「使用中」）。只查看或在其他页签保存 Key 不改变使用中的厂商，选好模型后点「保存并改用」才切换。
- 只连接厂商官方地址，不支持自定义接口地址或本机模型：DeepSeek `https://api.deepseek.com`，OpenAI `https://api.openai.com/v1`，Anthropic `https://api.anthropic.com`。
- 旧版「OpenAI 兼容接口」设置打开为 ChatGPT 页签，原接口地址不再使用；旧凭据存在另一个钥匙串账户（`openai-compatible`），需要重新保存 OpenAI Key；在 ChatGPT 页签清除 Key 时一并删除该旧凭据。
- 公开搜索首个适配器为 Brave Search API，与模型服务分开启用、保存凭据和测试。连接测试之外，[线索智搜](lead-search.md)使用同一配置、限额与取消机制发送用户确认的搜索语句；仍不读取网页正文，也不自动建立客户。
- 默认关闭。未启用时应用不发起模型调用或连接测试，不扫描客户或资料；唯一例外是下文「模型列表」中由用户操作触发、只带 Key 的列表读取。

## 存储

- 非敏感设置（是否启用、使用中的厂商、模型 ID）保存在应用数据目录的 `ai-settings.json`，不进入 SQLite 业务库，也不参与团队同步。
- API Key 只保存在操作系统凭据存储（macOS 钥匙串、Windows 凭据管理器），服务名 `com.tradequill.desktop.ai`，账户分别为 `deepseek`、`openai`、`anthropic`。界面只显示“已保存/未保存”，不回显内容；可以替换和清除。
- 错误信息中如出现服务商回显的密钥会被替换为“[已隐藏]”。

## 模型列表

- 只在用户操作时读取模型列表：保存某厂商的 API Key 后、点开已保存 Key 的厂商页签时，或点击「获取模型列表 / 刷新列表」。打开设置页本身不发请求。读取模型列表不要求先勾选启用（便于先选好模型），请求只带 API Key，不含任何业务资料；未保存 Key 的厂商不发请求。
- 接口：Anthropic `GET /v1/models?limit=1000`（`x-api-key` + `anthropic-version`）；OpenAI、DeepSeek `GET /models`（Bearer）。不跟随重定向，响应上限 512 KB，超时与连接测试相同。
- OpenAI 列表排除名称含 embedding、whisper、tts、dall-e、moderation、transcribe、image、audio、realtime、davinci、babbage、instruct、-pro、computer-use、sora、codex 等不支持 `/chat/completions` 对话的模型。列表带发布时间时按从新到旧排列，否则按 ID 排列；Anthropic 保持服务商顺序；最多显示 500 个。首次选用 DeepSeek 或 Claude 时默认选中列表第一个模型；OpenAI 列表仍可能含不能对话的新型号，需手动选择。
- 获取失败按凭据、权限、限流等原因提示；已保存但不在列表中的模型仍显示为「当前设置」。

## 连接测试的数据流

- 只在用户点击“测试连接”时发送一次请求，内容是固定的英文测试句，不含任何客户、报价或知识库数据。
- 测试已保存的厂商和模型。请求地址：Anthropic `https://api.anthropic.com/v1/messages`；OpenAI `https://api.openai.com/v1/chat/completions`（输出上限字段为 `max_completion_tokens`）；DeepSeek `https://api.deepseek.com/chat/completions`。设置页显示实际地址。
- 不跟随重定向，避免凭据被转发到其他站点。
- 上限：最多生成 64 个 token；连接超时 10 秒、整体超时 30 秒；响应超过 64 KB 即停止读取。失败不自动重试，由用户显式重新测试；同一时间只允许一个测试。
- 取消勾选“启用”并保存设置，或点击“取消测试”，会中止进行中的测试并丢弃响应；已经发出的请求内容无法从服务商处撤回。只取消勾选而不保存不会生效。离开设置页后测试仍在后台进行，回到设置页可看到并取消。
- 远端服务可能按调用计费；界面显示服务返回的 token 用量，但不是账单，实际费用以服务商为准。

## 错误提示

按 HTTP 状态区分：凭据无效（401）、无权限（403）、模型不存在（404）、余额不足（402）、限流或额度用完（429）、服务过载或不可用（5xx/529）；网络层区分超时、无法连接和重定向。

## 公开搜索连接测试

- 默认关闭，仅点击「测试搜索连接」发送一次固定查询 `Brave Search API documentation`，不读取或发送客户、产品、知识库资料，不调用模型。不因启用模型服务而自动联网搜索。
- 请求固定发送到 `https://api.search.brave.com/res/v1/web/search`，`X-Subscription-Token` 来自系统钥匙串的 `search-brave` 账户，与模型凭据分开。`search-settings.json` 只保存启用状态；不进入业务 SQLite 或团队同步。
- 处理方为远端 Brave Search API，用户自行开通服务。每次测试可能消耗配额或产生费用，实际费用、账户权限和数据留存以服务商条款为准，应用不承诺第三方零留存。接口依据 [Brave Web Search 文档](https://api-dashboard.search.brave.com/app/documentation/web-search/get-started)。
- 请求至多 3 条网页结果，连接超时 10 秒、整体 30 秒、响应上限 256 KiB。不自动重试、不跟随重定向。错误按凭据、权限、余额/额度、限流、超时、网络和服务不可用分类；不显示服务商错误正文，避免回显密钥。
- 展示实际返回的标题、URL、摘要及获取时间；这些是搜索服务摘要，未读取或验证原网页。来源只显示为文本，不执行 HTML、脚本或其中指令，不触发进一步读取。非公开 HTTPS 格式、带认证、IP 地址及明显本地域名的结果被省略，并显示省略数量；无可显示结果明确提示，不生成候补内容。
- 保存搜索配置、替换/清除凭据会取消旧测试；关闭后禁止新请求。取消只停止应用处理，已经发出的查询无法从服务商处撤回。修改设置或取消后的迟到结果不会覆盖新状态。离开设置页后可返回查看并取消仍在进行的测试。
- 搜索通道没有通用 URL/网页/文件读取 IPC。未来增加网页正文读取时，必须另行验证 DNS/IP、回环/内网/元数据地址、重定向、响应大小与耗时，并与模型通道隔离；本次不宣称该读取能力已完成。

## 未完成与限制

- 公开搜索已用于线索智搜与线索池（见 [线索智搜](lead-search.md)）；线索评估、竞品分析、模型生成知识问答与外部网页正文读取尚未实现。#18、#17 保持开放。
- 未使用真实 Brave Search API Key 实测；当前服务端自动测试使用隔离回环响应，不能替代真实搜索服务验收。
- 尚未用真实 DeepSeek、OpenAI 或 Anthropic 服务完成模型列表与连接实测，需要用户自备 Key 在桌面应用中验证；自动测试使用回环模拟响应。
- Windows 凭据管理器的读写只能在 Windows 环境实测确认。
