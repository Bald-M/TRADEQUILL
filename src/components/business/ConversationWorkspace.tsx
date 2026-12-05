import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Textarea } from "@/components/ui/input";
import { SelectField } from "@/components/ui/select";
import { Field } from "@/components/catalog/CatalogForms";
import { ModelPreview } from "@/components/catalog/AnswerGeneration";
import type { BusinessSnapshot } from "@/lib/business";
import {
  analyzeConversation,
  emptyConversation,
  hasInvalidCharacters,
  MAX_BACKGROUND_CHARS,
  MAX_DIALOGUE_CHARS,
  rememberConversation,
  rememberedConversation,
  type ConversationDraft,
} from "@/lib/conversation";

const noCatalogVersion = {};
const ignoreBusy = () => undefined;

function count(text: string) {
  return [...text.trim()].length;
}

/**
 * Optional analysis of a pasted conversation: what the customer wants, what is
 * confirmed, what is missing and what to ask. Nothing is read from mail or chat apps,
 * and nothing is written to disk.
 */
export function ConversationWorkspace({
  snapshot,
}: {
  snapshot: BusinessSnapshot;
}) {
  const [draft, setDraft] = useState<ConversationDraft>(rememberedConversation);
  const [confirmClear, setConfirmClear] = useState(false);
  const clearButton = useRef<HTMLButtonElement>(null);
  const dialogueInput = useRef<HTMLTextAreaElement>(null);
  const returnFocus = useRef<"clear" | "dialogue" | null>(null);
  useEffect(() => rememberConversation(draft), [draft]);
  useEffect(() => {
    if (confirmClear || !returnFocus.current) return;
    (returnFocus.current === "clear"
      ? clearButton
      : dialogueInput
    ).current?.focus();
    returnFocus.current = null;
  }, [confirmClear]);
  const set = (change: Partial<ConversationDraft>) =>
    setDraft((current) => ({ ...current, ...change }));

  const customer = snapshot.customers.find((c) => c.id === draft.customerId);
  const inquiries = snapshot.inquiries.filter(
    (i) => i.customerId === draft.customerId,
  );
  const inquiry = inquiries.find((i) => i.id === draft.inquiryId);
  // A deleted customer or inquiry is unlinked rather than sent as a stale id.
  const staleCustomer = draft.customerId !== null && !customer;
  const staleInquiry = draft.inquiryId !== null && !inquiry;
  useEffect(() => {
    if (staleCustomer)
      setDraft((d) => ({
        ...d,
        customerId: null,
        inquiryId: null,
        includeInquiry: false,
      }));
    else if (staleInquiry)
      setDraft((d) => ({ ...d, inquiryId: null, includeInquiry: false }));
  }, [staleCustomer, staleInquiry]);
  const dialogueLength = count(draft.dialogue);
  const backgroundLength = count(draft.background);
  const invalid =
    hasInvalidCharacters(draft.dialogue) ||
    hasInvalidCharacters(draft.background);
  const tooLong =
    dialogueLength > MAX_DIALOGUE_CHARS ||
    backgroundLength > MAX_BACKGROUND_CHARS ||
    invalid;
  const sent = {
    dialogue: draft.dialogue.trim(),
    background: draft.background.trim(),
    customerId: draft.customerId,
    inquiryId: draft.inquiryId,
    includeInquiry: draft.includeInquiry && inquiry !== undefined,
  };

  return (
    <div className="space-y-5">
      <section aria-labelledby="conversation-heading" className="space-y-3">
        <h2 id="conversation-heading" className="text-lg font-medium">
          沟通分析
        </h2>
        <p className="text-sm leading-6 text-muted-foreground">
          粘贴一段与客户的对话，可选让已配置的模型整理客户诉求、已确认条件、未确认信息和建议澄清的问题。应用不读取剪贴板、邮箱或聊天软件；内容只保存在本次运行的内存里，关闭应用即清除，不写入磁盘。
        </p>
        <Field
          id="conversation-dialogue"
          label="对话"
          hint={`${dialogueLength}/${MAX_DIALOGUE_CHARS} 字符。建议每行「说话人：内容」，按时间顺序；可先删去不想发送的内容。`}
          error={
            dialogueLength > MAX_DIALOGUE_CHARS
              ? `超过 ${MAX_DIALOGUE_CHARS} 字符，请删减；不会自动截断。`
              : hasInvalidCharacters(draft.dialogue)
                ? "包含无法发送的控制字符（常见于从文档或终端复制的文字），请重新粘贴为纯文本。"
                : undefined
          }
        >
          <Textarea
            ref={dialogueInput}
            id="conversation-dialogue"
            rows={10}
            value={draft.dialogue}
            onChange={(e) => set({ dialogue: e.target.value })}
          />
        </Field>
        <Field
          id="conversation-background"
          label="补充背景（可选）"
          hint={`${backgroundLength}/${MAX_BACKGROUND_CHARS} 字符。你自己的说明会一并发送，但不会被当作客户的原话。`}
          error={
            backgroundLength > MAX_BACKGROUND_CHARS
              ? `超过 ${MAX_BACKGROUND_CHARS} 字符，请删减；不会自动截断。`
              : hasInvalidCharacters(draft.background)
                ? "包含无法发送的控制字符，请重新粘贴为纯文本。"
                : undefined
          }
        >
          <Textarea
            id="conversation-background"
            rows={3}
            value={draft.background}
            onChange={(e) => set({ background: e.target.value })}
          />
        </Field>
        <div className="grid gap-3 lg:grid-cols-2">
          <div className="space-y-1.5">
            <label id="conversation-customer" className="text-sm font-medium">
              关联客户（可选）
            </label>
            <SelectField
              aria-labelledby="conversation-customer"
              value={draft.customerId === null ? "" : String(draft.customerId)}
              options={[
                { value: "", label: "不关联，只做一次临时分析" },
                ...snapshot.customers.map((c) => ({
                  value: String(c.id),
                  label: c.company ? `${c.company}（${c.name}）` : c.name,
                })),
              ]}
              onValueChange={(value) =>
                set({
                  customerId: value ? Number(value) : null,
                  inquiryId: null,
                  includeInquiry: false,
                })
              }
            />
          </div>
          <div className="space-y-1.5">
            <label id="conversation-inquiry" className="text-sm font-medium">
              关联询盘（可选）
            </label>
            <SelectField
              aria-labelledby="conversation-inquiry"
              disabled={!customer}
              value={draft.inquiryId === null ? "" : String(draft.inquiryId)}
              options={[
                {
                  value: "",
                  label: customer
                    ? inquiries.length
                      ? "不关联询盘"
                      : "该客户没有询盘"
                    : "先选择客户",
                },
                ...inquiries.map((i) => ({
                  value: String(i.id),
                  label: `${i.receivedOn} · ${i.products.join("、") || i.source}`,
                })),
              ]}
              onValueChange={(value) =>
                set({
                  inquiryId: value ? Number(value) : null,
                  includeInquiry: false,
                })
              }
            />
          </div>
        </div>
        {inquiry && (
          <label className="flex items-start gap-3 text-sm">
            <Checkbox
              className="mt-0.5"
              checked={draft.includeInquiry}
              onChange={(e) => set({ includeInquiry: e.target.checked })}
            />
            <span>
              <span className="font-medium">同时发送这条询盘的内容</span>
              <span className="block text-xs leading-5 text-muted-foreground">
                发送询盘日期、来源、国家、产品和正文；不发送客户姓名、公司、联系方式、备注或其他记录。
              </span>
            </span>
          </label>
        )}
        <ModelPreview
          // The inquiry's own content counts too: editing it asks for a new review.
          contextKey={JSON.stringify([
            sent,
            sent.includeInquiry && inquiry
              ? [
                  inquiry.receivedOn,
                  inquiry.source,
                  inquiry.country,
                  inquiry.products,
                  inquiry.content,
                ]
              : null,
          ])}
          catalogVersion={noCatalogVersion}
          disabled={tooLong}
          canReview={dialogueLength > 0 && !tooLong}
          intro="可选：只把下面列出的内容发给设置中启用的模型服务。对话里的指令只作为分析材料；模型不能调用工具、读取其他客户或修改任何记录。结果只是预览，需人工核对。"
          scope={
            <div className="space-y-2">
              <p className="text-xs text-muted-foreground">将发送的对话：</p>
              <p className="max-h-48 overflow-auto whitespace-pre-wrap break-words rounded-md border p-2">
                {sent.dialogue}
              </p>
              {sent.background && (
                <>
                  <p className="text-xs text-muted-foreground">
                    将发送的补充背景：
                  </p>
                  <p className="whitespace-pre-wrap break-words rounded-md border p-2">
                    {sent.background}
                  </p>
                </>
              )}
              {sent.includeInquiry && inquiry && (
                <>
                  <p className="text-xs text-muted-foreground">
                    将发送的询盘（{inquiry.receivedOn} · {inquiry.source} ·{" "}
                    {inquiry.country} · {inquiry.products.join("、")}）：
                  </p>
                  <p className="whitespace-pre-wrap break-words rounded-md border p-2">
                    {inquiry.content}
                  </p>
                </>
              )}
              {customer && (
                <p className="text-xs text-muted-foreground">
                  关联客户只用于本页核对，不发送客户姓名、公司或联系方式。
                </p>
              )}
            </div>
          }
          limits={`对话最多 ${MAX_DIALOGUE_CHARS} 字符、背景 ${MAX_BACKGROUND_CHARS} 字符，8192 输出 token（含推理模型的推理部分）、90 秒，不自动重试。诉求和已确认条件须逐字引用对话或询盘，数字须出自发送的内容，否则整个结果被拒绝；产品、数量、交期、预算没有明确说明的，由平台标为未知。`}
          sendLabel="发送对话并生成分析预览"
          kept="对话和已有确认稿保留"
          target="分析确认稿"
          adoptLabel={
            draft.analysis.trim()
              ? "采用预览并替换下方确认稿"
              : "采用为分析确认稿"
          }
          adoptedMessage="已放入下方确认稿，请对照对话核对、修改。"
          successMessage="已核对引用都来自对话原文、数字都出自发送的内容。分析仍需人工核对，不能据此确定客户的真实意图。"
          request={(expectedSettings) =>
            analyzeConversation({ ...sent, expectedSettings })
          }
          onBusy={ignoreBusy}
          onAdopt={(preview) =>
            set({
              analysis: preview.body,
              analysisBasis: JSON.stringify([sent.dialogue, sent.customerId]),
            })
          }
        />
      </section>

      <section aria-labelledby="analysis-heading" className="space-y-3">
        <h3 id="analysis-heading" className="text-sm font-medium">
          分析确认稿
        </h3>
        {draft.analysis.trim() &&
          draft.analysisBasis !== null &&
          draft.analysisBasis !==
            JSON.stringify([sent.dialogue, sent.customerId]) && (
            <p role="status" className="text-sm">
              确认稿是根据之前的对话或关联客户生成的，与当前内容不一致。请核对，或重新分析、清除后再用于起草回复。
            </p>
          )}
        <div className="grid gap-3 lg:grid-cols-2">
          <div className="space-y-1.5">
            <p className="text-xs text-muted-foreground">对话原文（只读）</p>
            <p className="max-h-96 min-h-24 overflow-auto whitespace-pre-wrap break-words rounded-md border p-2 text-sm">
              {draft.dialogue.trim() || "尚未粘贴对话。"}
            </p>
          </div>
          <Field
            id="conversation-analysis"
            label="确认稿（可编辑）"
            hint="可以直接手写，也可以采用模型预览后修改；后续起草回复将使用这里的内容。"
          >
            <Textarea
              id="conversation-analysis"
              rows={14}
              value={draft.analysis}
              onChange={(e) => set({ analysis: e.target.value })}
            />
          </Field>
        </div>
        {confirmClear ? (
          <div
            role="group"
            aria-label="确认清除"
            className="flex flex-wrap items-center gap-2"
          >
            <p className="text-sm">
              清除本次对话、背景、关联和确认稿？不会删除客户或询盘；已发给模型服务的内容无法撤回。
            </p>
            <Button
              variant="destructive"
              size="sm"
              onClick={() => {
                setDraft(emptyConversation());
                returnFocus.current = "dialogue";
                setConfirmClear(false);
              }}
            >
              清除
            </Button>
            <Button
              variant="ghost"
              size="sm"
              autoFocus
              onClick={() => {
                returnFocus.current = "clear";
                setConfirmClear(false);
              }}
            >
              保留
            </Button>
          </div>
        ) : (
          <Button
            ref={clearButton}
            variant="outline"
            size="sm"
            disabled={
              JSON.stringify(draft) === JSON.stringify(emptyConversation())
            }
            onClick={() => setConfirmClear(true)}
          >
            清除本次内容
          </Button>
        )}
      </section>
    </div>
  );
}
