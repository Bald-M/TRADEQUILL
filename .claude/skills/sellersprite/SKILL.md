---
name: sellersprite
description: 用卖家精灵 MCP（ss_mcp 工具）查亚马逊数据时必读：选品、类目分析、竞品销量/价格/排名、关键词、评论、广告洞察。规定工具怎么选、口径陷阱、额度节约、出处记录和数据存放。用户提到卖家精灵、SellerSprite、ss_mcp，或要求查 ASIN、关键词、类目数据时使用。
---

# 卖家精灵 MCP 查询规则

本文件写给 Agent。人看的入门说明在 `docs/amazon-ops/卖家精灵MCP使用说明.md`。项目背景、证据等级、运营领域知识见根目录 `CLAUDE.md`。

## 1. 四条硬规则

1. **站点默认 `US`**。用户没说别的站点就传 `marketplace: "US"`。
2. **阈值不由你定**。筛选口径以 `docs/amazon-ops/需求-01-选品.md` 第 6 节为准（市场分层、三口径垄断系数、CPC、自营个数、利润与资金门槛、P0–P3 排除、SKU 上限）。用户在当次对话给了别的阈值就用用户的，并在结果里写明"本次用了用户指定阈值"。官方提示词 PDF 里的示例阈值（如"评论 < 200、月销 > 300""售价 20–60 美元"）不是我们的口径，不要直接套用。
3. **关键数字只搬运，不自己推算**。卖家精灵返回什么就写什么并注明字段名。毛利率、ROI、到岸成本这类要用费率表的数字，标【粗算】并写明用了哪些假设（佣金比例、头程单价、汇率），等成本引擎上线后改由它算。
4. **每个数字都要能追溯**。见第 5 节。

## 2. 按问题选工具

| 要回答的问题                                     | 用这个工具                                                                   | 不要用                                                                    |
| ------------------------------------------------ | ---------------------------------------------------------------------------- | ------------------------------------------------------------------------- |
| 类目叫什么、完整节点路径                         | `category_search`（按类目名或产品词）                                        | —                                                                         |
| 按条件筛类目、比多个类目                         | `category_stats_list`                                                        | `category_report_detail`                                                  |
| 已知一个类目：规模、新品表现、近 24 个月逐月     | `category_report_detail`                                                     | `category_stats_list`                                                     |
| 类目头部商品 / 品牌 / 卖家各占多少               | `category_top_list`（`dimension` 选 product / brand / seller）               | —                                                                         |
| 类目内部分布：价格带、评分、上架时间、卖家国别   | `category_trend`                                                             | 用它回答"市场多大"                                                        |
| 亚马逊官方口径：退货率、搜索购买比、官方商品总数 | `category_demand_report`（选品指南针数据）                                   | 三方样本工具                                                              |
| 类目相关关键词及 24 个月走势                     | `category_demand_trend`（词池会混入无关词，要过滤）                          | —                                                                         |
| 类目里的产品属性/卖点分布                        | `category_ai_feature_list`                                                   | —                                                                         |
| 按条件筛商品（销量、价格、评论、上架时间…）      | `asin_list`（`bestSellingVariant: true` 时每个父体只返回销量最大的那个变体） | —                                                                         |
| 1–20 个 ASIN 的基础信息、尺寸、重量              | `asin_detail`                                                                | —                                                                         |
| ASIN 每月销量                                    | `asin_sales_trend`                                                           | `keepa_trend` 的 `monthlySoldHistory`                                     |
| ASIN 最近每天销量                                | `asin_prediction_sales`                                                      | —                                                                         |
| 历史价格、BSR、优惠券、卖家数（逐日）            | `keepa_trend`                                                                | —                                                                         |
| 大类排名 X 大概日销多少                          | `bsr_prediction_sales`（只接受一级类目 + 大类 BSR）                          | 用小类排名去查                                                            |
| ASIN 的流量词列表                                | `keyword_asin_list`                                                          | `keyword_aba_list`                                                        |
| ASIN 核心词每月搜索量                            | `asin_coreKeyword_trend`                                                     | —                                                                         |
| 一个词现在的搜索量、购买率（≤ 20 个词）          | `keyword_batch_info`                                                         | `keyword_trend`                                                           |
| 一个词的月度走势                                 | `keyword_trend`                                                              | —                                                                         |
| 扩相关词                                         | `keyword_related_list`                                                       | —                                                                         |
| 词的 PPC 竞价、点击转化、ACOS、CPA               | `keyword_conversion_analysis`                                                | —                                                                         |
| ABA 排名（用户明确说 ABA 时）                    | `keyword_aba_list` / `keyword_aba_trend`                                     | —                                                                         |
| 季节性                                           | `keyword_google_trend` 交叉 `keyword_trend`                                  | —                                                                         |
| 评论                                             | `asin_review_list`（≤ 100 条，可按星级过滤）                                 | 扩展版 `asin_review_list_extended`：只在用户明确要更多评论时用，约 2 分钟 |
| 五点描述和主图                                   | `asin_content_list`                                                          | —                                                                         |
| 竞品广告活动                                     | `ads_insights_lookup`                                                        | —                                                                         |
| 一起买 / 看了又看                                | `asin_related_list`（只有近 30 天）                                          | 当作"同类竞品"                                                            |
| **商标查询**                                     | **MCP 没有这个工具**，用 USPTO（tmsearch.uspto.gov）人工查并说明             | 声称卖家精灵查过商标                                                      |

## 3. 口径陷阱（写结论前逐条对照）

- **类目 ID 必须是完整路径**（如 `1055398:284507:289668`）。传短节点 ID 不报错、直接返回空。先用 `category_search` 拿路径。
- **样本口径 ≠ 官方口径**。`category_stats_list` / `category_report_detail` / `category_trend` 默认按头部 100 个商品的样本统计；`category_demand_report` 是亚马逊官方全量。两者的商品数、销量不能放在一起比。
- **垄断系数**：需求-01 的定义是"前 3 名销量 ÷ 前 100 名销量"，Listing / 品牌 / 卖家三个口径分别算、分别判断（`category_top_list` 的 `dimension` 选 product / brand / seller）。用 `category_report_detail` 时传 `topN: 3`、`sampleCount: 100`，取商品集中度；响应里如果是 top5 口径要写明，不能当 top3 用。三个口径的结果分列记录，不要合成一个数，也不要拿某一个口径代替另外两个。
- **父体销量 vs 子体销量**：`asin_sales_trend` 的 `parentSales` 是整个父体（含所有变体），`childSales` 是搜索页"X+ bought in past month"快照。比较竞品时统一用一种并写明。
- **月度 price / bsr / rating 是月末快照**，不是月均。要月均价用 `keepa_trend` 的 `price` 按整月日数据平均，并写明覆盖天数。
- **`recentDailySales` 是滚动 30 天预测**，跨自然月，不能当某个月的合计。
- **`bsr_prediction_sales` 的 `estMonSales` = 日销 × 30**，不是逐日相加。
- **购买率是小数**：0.0059 = 0.59%。
- **`keyword_conversion_analysis` 的 searches** 与 `keyword_trend` 不同源不同窗口，搜索量绝对值不可比；只用它的竞价、转化率、CPA。
- **评论只到父体维度**，不能按子体单独拉；`sku` 参数是按款式文字过滤。
- **查不到 ≠ 没有**。未收录的 ASIN 或冷门词返回空，写"卖家精灵未收录"，不要写"无销量 / 无流量"。
- **不要自己推断日期参数**。`dataMonth`、`dateRange` 只在用户明确指定历史时间时才传，默认让服务端用最新可用数据；以响应里回显的实际月份为准。

## 4. 节约额度

总览规定：卖家精灵每分钟最多 40 次；单份完整选品报告预算 10–20 次调用。

- **查之前先估次数**。预计超过 20 次，先告诉用户打算查什么、大约多少次，等确认再查。
- **先查本地**。`选品数据/<产品>/` 下当天已经有同一 ASIN / 关键词 / 类目的数据，直接用，不重查。
- **能批量就批量**：`asin_detail` 一次 20 个 ASIN，`keyword_batch_info` 一次 20 个词，`keyword_asin_list` 一次 10 个 ASIN。
- **用 `includeFields` 只要需要的字段**。
- **不主动翻页**。工具返回 `hasMore` 只说明还有，除非用户要全量、导出，或要的条数超过一页。
- **扩展版评论慎用**：默认标准版 100 条，按星级过滤（差评传 `star: [1,2,3]`）。

## 5. 出处与证据等级

每份结果（对话里的表格、导出的 Excel）都要带这些信息：

| 字段                | 例子                                                    |
| ------------------- | ------------------------------------------------------- |
| 数据源              | 卖家精灵 MCP                                            |
| 工具                | `category_report_detail`                                |
| 关键参数            | `marketplace=US, categoryId=…, topN=3, sampleCount=100` |
| 数据口径 / 实际月份 | 响应回显的 `dataMonth`、`dataRange`                     |
| 查询日期            | 2026-11-19                                              |
| 执行者              | 哪个 Agent / 哪个人                                     |

证据等级按 `CLAUDE.md` 的分级标注：

- `category_demand_report`、`keyword_aba_*`：亚马逊官方数据（经卖家精灵转出），可作为决策依据。
- 其余销量、搜索量、利润、集中度：**第三方估算**，用来比较和看趋势，不当精确值；做成可调参数时写明来源。
- 你自己根据数据写的判断（"这个方向值得做"）：标【建议】，留给人决定。

## 6. 数据存放

- 路径：`选品数据/<产品或类目中文名>/<产品或类目中文名>-<内容>-<YYYYMMDD>.xlsx`，例如 `选品数据/家具搬运滑垫/家具搬运滑垫-美国站选品数据-20261119.xlsx`。
- 同一天对同一份数据追加分析，在原文件里加工作表，不另存一个"含 XX"的新文件。
- 每个 Excel 都加一张 `出处` 工作表，按第 5 节逐个工具列出参数、查询日期、口径。
- Agent 自己算出来的列（毛利率、ROI 等）在表头加【粗算】，并在 `出处` 表写明公式和假设。
- 竞品图片放 `竞品图片/`，只用于分析打法，不能用于自己的 Listing。

## 7. 常用场景的查询顺序

对应官方《卖家精灵 MCP 场景使用提示词.pdf》（`参考资料/`），已改成我们的口径。

**A. 在大类里找细分类目（需求-01 选品漏斗第一步）**
`category_search` 拿路径 → `category_stats_list` 一次传全部条件（价格、平均销量、品牌集中度、新品销量占比）→ 对候选 3–5 个类目各调 `category_report_detail`（`topN: 3`）算垄断系数 → 按需求-01 第 6 节判通过/不通过。

**B. 找评论少、销量高的后来者**
`asin_list`（`keyword` 或 `categoryId`，`bestSellingVariant: true`，评论和销量区间按需求-01 第 6.2 节换算）→ 挑 2–3 个 `asin_sales_trend` 看是新起还是稳定。

**C. 从一个词拆细分需求**
`keyword_related_list` → 按人群 / 功能 / 场景分组 → 每组挑 1–2 个 `keyword_trend` 看 12 个月走势 → `keyword_google_trend` 判季节性（季节性品在需求-01 排除规则里）。

**D. 单个候选品的完整报告（需求-01 F3）**
类目：`category_report_detail` + `category_top_list`(brand) + `category_trend`(price, shelfTime)
竞品：`asin_list` 取 Top 20 → `asin_detail`（尺寸重量，给成本引擎）→ 2–3 个代表款 `asin_sales_trend`
关键词：核心竞品 `keyword_asin_list` → 核心词 `keyword_batch_info` + `keyword_conversion_analysis`（CPC 判 6.1 硬指标）
评论：2–3 个代表款 `asin_review_list`（`star: [1,2,3]`），归纳差评原因，判断"改善不了就不做"
商标：USPTO 人工查
控制在 20 次调用以内。

**E. 首批备货量预估（需求-04）**
找 4–5 款价格接近、评论不多的同类 → 先列给用户确认 → `asin_sales_trend` 近 12 个月看淡旺季 → `asin_prediction_sales` 看近期日销。结果只给区间。

## 8. 不做的事

- 不复制竞品图片、文案；分析结论只写打法方向。
- 不提供或建议刷单、刷评、操纵评论、变体合并养评。
- 不用"加购无限购"等方式反查库存；库存靠第三方估算。
- 不把密钥写进任何文件或输出。
