# Issue tracker: GitHub

需求、规格和任务记录在 [Bald-M/TRADEQUILL](https://github.com/Bald-M/TRADEQUILL/issues)，通过 `gh` 操作。PR 不作为需求入口；读取当前用户明确关联的 PR 不受此约定影响。

## 格式（必须遵守）

人和 Agent 新建或改名 Issue 都按此格式；不符合的先改正再继续。

标题：`[类型][优先级] 领域：简述`，例如 `[Bug][P1] 报价：保存后金额丢失`。

- 类型只用 `Bug`、`Enhancement`（新功能、改进、重构、测试补齐）、`Documentation`（文档、调研核验）、`Release`。
- 优先级由创建者按影响和紧急程度判定，不写 `[P?]`：
  - `P0`：服务不可用、数据丢失或安全问题。
  - `P1`：核心流程受损且无绕行，或核心主线功能。
  - `P2`：有绕行的缺陷或常规改进。
  - `P3`：体验细节、可延后。
- 方括号只有类型和优先级两段，后面一个空格；领域写产品模块（如 `报价`、`知识库`、`选品`），用全角冒号接简述。
- 标题须匹配 `^\[(Bug|Enhancement|Documentation|Release)\]\[P[0-3]\] [^：]+：.+`。

标签：`Bug` 用 `bug`，`Enhancement` 用 `enhancement`，`Documentation` 用 `documentation`；待评估加 `needs-triage`。

正文：章节与 [Bug 模板](../../.github/ISSUE_TEMPLATE/bug_report.yml)或[功能模板](../../.github/ISSUE_TEMPLATE/feature_request.yml)一致，用 `gh` 创建时也一样；没有对应模板的类型写背景、期望行为。每条都须有验收标准（可验证的 `- [ ]` 清单）和非目标，模板没有的章节补上。不粘贴密钥、客户数据、数据库内容或未公开资料。

## 读取与发布

- 操作时显式使用 `--repo Bald-M/TRADEQUILL`；开始前搜索所有状态的 Issue，读取相关正文和评论，避免重复发布。
- 使用 `gh issue view` / `gh issue list` 读取；多行正文写入临时文件，通过 `gh issue create` / `gh issue edit --body-file` 发布，保留真实换行。
- 先发布总需求，再按依赖顺序发布子单；每条包含目标行为、可验证验收、范围、来源、依赖和未满足条件。只修改当次任务授权的 Issue。
- 创建后读回正文、标签与关系。发布结果未知时先搜索确认，不直接重试创建。

## 父子与依赖

优先使用 GitHub 原生 sub-issue 和 blocked-by 关系。正文同时保留关联编号，便于脱离 GitHub UI 阅读。API 的关系参数使用 Issue 的数据库 `id`，不是显示的 `number` 或 GraphQL `node_id`。

- 父子关系：`POST /repos/Bald-M/TRADEQUILL/issues/{parent}/sub_issues`，JSON 为 `{"sub_issue_id": <child database id>}`。
- 阻塞关系：`POST /repos/Bald-M/TRADEQUILL/issues/{child}/dependencies/blocked_by`，JSON 为 `{"issue_id": <blocker database id>}`。
- 通过对应 GET 端点读回关系；平台不支持时，保留父单任务清单及子单的 `Parent` / `Blocked by`，并报告降级。

依赖表示实施前置，不表示总需求归属。前置单部分完成或关闭不自动证明下游已就绪：先核对该路线的验收和决策记录，再调整状态。已批准的拆分本身不代表功能实现授权，也不因创建子单关闭总需求。

标签含义见 [分流标签](triage-labels.md)。
