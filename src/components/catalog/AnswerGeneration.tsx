import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import {
  cancelAiTest,
  errorText,
  getAiStatus,
  providerLabels,
  type AiStatus,
} from "@/lib/ai";
import {
  generateKnowledgeAnswer,
  type AnswerGenerationInput,
  type GeneratedAnswerPreview,
} from "@/lib/knowledge-answers";
import { ErrorNotice } from "./CatalogForms";

type Context = Omit<AnswerGenerationInput, "expectedSettings">;

export function AnswerGeneration({
  context,
  catalogVersion,
  disabled,
  onBusy,
  onAdopt,
}: {
  context: Context;
  catalogVersion: object;
  disabled: boolean;
  onBusy: (busy: boolean) => void;
  onAdopt: (preview: GeneratedAnswerPreview) => void;
}) {
  const [status, setStatus] = useState<AiStatus | null>(null);
  const [preview, setPreview] = useState<GeneratedAnswerPreview | null>(null);
  const [phase, setPhase] = useState<
    "loading" | "sending" | "cancelling" | null
  >(null);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const operation = useRef(0);
  const active = useRef(false);
  const sending = useRef(false);
  const pending = useRef<Promise<GeneratedAnswerPreview> | null>(null);
  const stopping = useRef<Promise<boolean> | null>(null);
  const contextKey = JSON.stringify(context);

  // A new question, source selection or catalog refresh invalidates the reviewed payload.
  useEffect(() => {
    setStatus(null);
    setPhase(stopping.current ? "cancelling" : null);
    setPreview(null);
    setError("");
    setMessage("");
    return () => {
      const id = ++operation.current;
      if (sending.current || stopping.current) {
        sending.current = false;
        // Do not allow a new send until this cancellation IPC has settled.
        const cancellation = stopping.current ?? cancelAiTest();
        stopping.current = cancellation;
        void cancellation
          .catch((failure) => {
            if (id === operation.current)
              setError(
                `取消旧请求失败：${errorText(failure)}。旧结果不会采用；请稍后重新查看模型状态。`,
              );
          })
          .finally(() => {
            if (stopping.current === cancellation) stopping.current = null;
            if (id === operation.current) {
              active.current = false;
              setPhase(null);
              onBusy(false);
            }
          });
      } else if (active.current) {
        active.current = false;
        onBusy(false);
      }
    };
  }, [contextKey, catalogVersion, onBusy]);

  const finish = (id: number) => {
    if (id !== operation.current) return;
    active.current = false;
    sending.current = false;
    setPhase(null);
    onBusy(false);
  };
  const review = async () => {
    if (active.current || disabled) return;
    const id = ++operation.current;
    active.current = true;
    onBusy(true);
    setPhase("loading");
    setError("");
    setMessage("");
    setPreview(null);
    setStatus(null);
    try {
      const next = await getAiStatus();
      if (id === operation.current) setStatus(next);
    } catch (failure) {
      if (id === operation.current)
        setError(`无法读取模型配置：${errorText(failure)}`);
    } finally {
      finish(id);
    }
  };
  const generate = async () => {
    if (!status || active.current || disabled) return;
    const id = ++operation.current;
    active.current = true;
    sending.current = true;
    onBusy(true);
    setPhase("sending");
    setPreview(null);
    setError("");
    setMessage("");
    try {
      const request = generateKnowledgeAnswer({
        ...context,
        expectedSettings: status.settings,
      });
      pending.current = request;
      const result = await request;
      if (id === operation.current) {
        setPreview(result);
        setMessage("已校验引用原文。模型解释仍需人工核对，现有草稿未更改。");
      }
    } catch (failure) {
      if (id === operation.current)
        setError(`模型生成失败，草稿与来源保留：${errorText(failure)}`);
    } finally {
      finish(id);
    }
  };
  const cancel = async () => {
    if (!sending.current || stopping.current) return;
    const id = ++operation.current;
    const request = pending.current;
    setPhase("cancelling");
    const cancellation = cancelAiTest();
    stopping.current = cancellation;
    try {
      await cancellation;
      if (id !== operation.current) return;
      setPreview(null);
      setError("");
      setMessage("已取消，草稿与来源保留。已发送的内容无法撤回。");
      finish(id);
    } catch (failure) {
      if (id !== operation.current) return;
      setError(`取消失败：${errorText(failure)}。可再次取消或等待请求结束。`);
      if (sending.current) setPhase("sending");
      // The old result stays invalid, including when it completed before cancel failed.
      void request
        ?.then(
          () => {},
          () => {},
        )
        .finally(() => finish(id));
    } finally {
      if (stopping.current === cancellation) stopping.current = null;
    }
  };

  const ready =
    status &&
    status.settings.enabled &&
    status.endpoint &&
    !status.settingsError &&
    !status.credentialError &&
    !status.testRunning &&
    (status.credentialStored ||
      (status.settings.provider === "openai-compatible" &&
        status.processing === "local"));
  return (
    <section
      aria-label="可选模型生成"
      className="space-y-3 rounded-md border p-3"
    >
      <h3 className="text-sm font-medium">可选模型生成</h3>
      <p className="text-xs leading-6 text-muted-foreground">
        先在设置中配置模型，再审阅下方已选引用。只发送问题、已选片段及其标题、版本和待核对说明；不发送现有草稿或其他业务资料，不调用搜索。
      </p>
      <Button
        type="button"
        variant="outline"
        disabled={
          disabled ||
          active.current ||
          !context.question.trim() ||
          context.citations.length === 0
        }
        onClick={() => void review()}
      >
        {phase === "loading" ? "读取模型配置…" : "查看模型与发送范围"}
      </Button>
      {status && (
        <div className="space-y-2 break-words text-sm">
          <p>
            {providerLabels[status.settings.provider]} · {status.settings.model}{" "}
            ·{" "}
            {status.processing === "local"
              ? "本机处理"
              : status.processing === "remote"
                ? "远端处理"
                : "接口未配置"}
          </p>
          <p className="break-all text-xs text-muted-foreground">
            {status.endpoint ?? "接口未配置"}
          </p>
          <p className="whitespace-pre-wrap break-words">
            将发送问题：{context.question}
          </p>
          <p>
            仅发送已选的 {context.citations.length}{" "}
            个引用，原文可在本区域前查看和缩短。
          </p>
          <p className="text-xs leading-6 text-muted-foreground">
            最多 24 KiB 上下文、2048 输出 token、30
            秒，不自动重试。可能消耗模型额度；服务用量不是账单，费用及留存以服务商为准。
          </p>
          {!ready && (
            <p>
              模型尚未就绪或已有模型请求。请在设置中启用服务、检查配置与凭据，或等待请求结束后重新查看；本地查找仍可使用。
            </p>
          )}
          {status.settingsError && <p>{status.settingsError}</p>}
          {status.credentialError && <p>{status.credentialError}</p>}
          <Button
            type="button"
            disabled={!ready || disabled || active.current}
            onClick={() => void generate()}
          >
            {phase === "sending" || phase === "cancelling"
              ? "正在生成预览…"
              : "发送所选片段并生成预览"}
          </Button>
        </div>
      )}
      {sending.current && (
        <Button
          type="button"
          variant="outline"
          disabled={phase === "cancelling"}
          onClick={() => void cancel()}
        >
          {phase === "cancelling" ? "正在取消…" : "取消模型生成"}
        </Button>
      )}
      <ErrorNotice message={error} />
      {phase === "cancelling" && !sending.current && (
        <p role="status" className="text-sm text-muted-foreground">
          资料已变化，正在取消旧模型请求…
        </p>
      )}
      {message && (
        <p role="status" className="text-sm text-muted-foreground">
          {message}
        </p>
      )}
      {preview && (
        <div className="space-y-3">
          <h4 className="text-sm font-medium">生成预览（尚未写入草稿）</h4>
          <p className="whitespace-pre-wrap break-words text-sm leading-7">
            {preview.body}
          </p>
          <p className="break-words text-xs text-muted-foreground">
            {preview.generation.model}（服务返回{" "}
            {preview.generation.reportedModel ?? "未提供"}）· 生成于{" "}
            {preview.generation.generatedAt} · 输入/输出 token：
            {preview.generation.inputTokens ?? "未知"}/
            {preview.generation.outputTokens ?? "未知"}
          </p>
          <Button
            type="button"
            variant="outline"
            disabled={disabled}
            onClick={() => {
              onAdopt(preview);
              setPreview(null);
              setMessage("已采用为草稿，请编辑核对后再保存到本机。");
            }}
          >
            采用预览并替换当前正文
          </Button>
          <Button
            type="button"
            variant="ghost"
            disabled={disabled}
            onClick={() => {
              setPreview(null);
              setMessage("预览已丢弃，当前草稿保留。");
            }}
          >
            丢弃预览
          </Button>
        </div>
      )}
    </section>
  );
}
