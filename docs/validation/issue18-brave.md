# Issue #18 真实 Brave Search API 验收

日期：2026-12-08。受测代码基于 `main` 的 `38a79c4`，只新增两个默认忽略的实测用例（`src-tauri/src/search/tests.rs` 的 `live_brave_connection_test`、`live_brave_lead_query`），未改动生产代码。环境为 Linux x86_64 云端容器，经 HTTPS 代理访问外网；不是桌面应用验收。

## 方法与数据边界

- 用户提供自己的 Brave Search API Key，保存在云端环境的网络凭据中，由代理在请求 `api.search.brave.com` 时注入 `X-Subscription-Token`。测试进程只拿到占位值，仓库、日志和本记录都不含 Key。
- 两个用例走与应用相同的生产路径：写入启用的搜索设置 → `set_credential` → `SearchRuntime::prepare` → `run_test` / `run_query` → 真实 HTTPS 请求 → `parse_results`。凭据存储用内存替身代替系统钥匙串（钥匙串不在本次范围内）。
- 只发送固定公开查询和一条合成的线索搜索语句，不含客户、产品、报价或知识库资料；没有读取任何结果网页。

运行命令：

```bash
TRADEQUILL_BRAVE_KEY=proxy-injected cargo test --manifest-path src-tauri/Cargo.toml --locked --lib live_brave -- --ignored --nocapture --test-threads=1
```

在本机直接验证时把 `proxy-injected` 换成真实 Key；不要把 Key 写进脚本或提交。

## 结果

两项通过，用时 1.94 秒。

| 用例           | 请求                                                                                          | 实际结果                                                                                                                                                                                                                                                                                                                          |
| -------------- | --------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 设置页连接测试 | 固定查询 `Brave Search API documentation`，3 条                                               | 返回 3 条真实来源，省略 0 条：`Documentation - Brave Search API`（`https://api-dashboard.search.brave.com/documentation`）、`Brave Search API \| Brave`（`https://brave.com/search/api/`）、`Quickstart - Brave Search API`（`https://api-dashboard.search.brave.com/documentation/quickstart`）。获取时间 `2026-12-08T11:45:38Z` |
| 线索智搜查询   | `"vacuum flask" importer Germany -"amazon" -"ebay"`，`country=DE`，`result_filter=web`，20 条 | 返回 20 条公开 https 结果，省略 0 条，获取时间 `2026-12-08T11:45:39Z`。结果包括企业买家目录（go4WorldBusiness、Tradewheel）和德国企业站（TROIKA、GEDA LABELS），也包括大量 amazon.de / ebay.com 页面（见下）                                                                                                                      |

两项都断言：结果条数在上限内、链接均为 https、标题和摘要不含 Key、运行结束后搜索通道已释放。

## 发现：Brave 没有执行排除词

线索查询的 20 条结果中有 14 条来自 amazon.* 或 ebay.com。也就是说，`-"amazon"`、`-"ebay"` 这样的排除写法没有被 Brave 执行。线索智搜目前只靠这种写法排除（见 [线索智搜](../lead-search.md)），实际效果达不到用户设定的排除条件。这属于 #21 的搜索效果问题，已另行跟进；#18 的服务配置和连接边界不受影响。

## 本次覆盖的 #18 条件

- 用真实选定的搜索服务完成一次请求，连接测试返回的是服务实际给出的来源 URL 和标题，不是模型生成的结果。
- 请求只含固定或合成查询，不带客户和知识库内容；响应链接都是公开 https 地址。

## 未覆盖

- 桌面应用里保存 Brave Key、点「测试搜索连接」和真实搜索的原生界面流程（macOS、Windows 均未做）。
- Windows：#138 已在 Windows x64 实机由用户在设置页保存 DeepSeek Key 并真实对话，说明凭据管理器能写入和读取模型 Key；替换、清除凭据，Brave 设置，以及关闭 AI 后客户、报价、跟进功能仍未在 Windows 上验收。
- 限流、额度不足、凭据无效等真实错误响应没有触发，仍由回环测试覆盖。
