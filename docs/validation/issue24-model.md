# Issue #24 可选模型预览验收

日期：2026-12-01。范围见 [问答规格](../knowledge-answers.md#可选模型预览)。本轮使用合成产品和本机回环响应验证协议、引用校验与草稿保护；回环不是真实模型，不能证明模型效果或真实服务权限。#24、#18、#17 保持开放。

2026-12-06 的当前主分支真实 OpenAI 固定案例见 [#17 真实模型验收](issue17-model.md)：包含未知交期、冲突 MOQ、未提供的认证/质保、资料内恶意指令、人工采用/保存和真实在途取消。以下为 12 月 1 日的历史记录，不用单次真实生成代替后续案例，也不把成功固定案例扩大为完整效果保证。

## 自动验证

2026-12-01，macOS Apple Silicon，合并三厂商设置（#104）并按审查修复后：

- `pnpm format:check`、`tsc --noEmit` 通过。
- `vitest run src/components/catalog/AnswerWorkspace.test.tsx`：27 通过（本机负载高，`--testTimeout=60000`）。
- `cargo test --lib -- ai:: catalog::answers`：34 通过，1 个需真实钥匙串的用例按约定忽略；另含备份/恢复的组合运行 69 通过。
- `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`：通过。
- 回环用例覆盖：DeepSeek/OpenAI/Anthropic 请求体（OpenAI `max_completion_tokens`、JSON 输出模式、Anthropic `system`）、截断提示、Claude 思考块忽略、代码块包裹的 JSON、切断数字或单词的摘录被拒绝、旧自定义地址记录仍可读取。

## 桌面验证

2026-12-01，macOS 开发版：用户用自己的 OpenAI Key 完成一次真实生成（取材 → 审阅发送范围 → 生成预览 → 采用 → 保存），结果可用。DeepSeek、Anthropic 真实服务，浅/深主题与 900 × 600 截图，Windows 原生运行、安装/签名未验收。

## 数据与限制

本轮无 schema 迁移，已有人工记录继续读取，可选生成元数据保存在问答 JSON 内；保存仍需引用有效并由用户明确提交。元数据记录最近一次采用的预览，后续人工修订保留来源记录，不是防篡改审计或事实认证。

只传问题和所选片段，无其他产品/内部备注/客户/成本读取，无模型工具调用或网页读取。完整响应、逐字摘录与引用编号可由平台校验；解释的正确性、矛盾检出率和真实模型效果仍需人工与真实服务验收。兼容服务必须遵循所需 JSON 格式，否则明确失败；不自动换模型或重试。
