import { useCallback, useEffect, useState, type FormEvent } from "react";
import { CircleCheck, KeyRound, LoaderCircle, PlugZap } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Separator } from "@/components/ui/separator";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { SelectField } from "@/components/ui/select";
import { fieldClass } from "@/components/business/BusinessForms";
import { Field } from "@/components/catalog/CatalogForms";
import {
  DEFAULT_ANTHROPIC_MODEL,
  cancelAiTest,
  clearAiCredential,
  errorText,
  getAiStatus,
  providerLabels,
  saveAiSettings,
  setAiCredential,
  testAiConnection,
  type AiProvider,
  type AiSettings,
  type AiStatus,
  type ConnectionReport,
} from "@/lib/ai";

const providerOptions = (Object.keys(providerLabels) as AiProvider[]).map(
  (value) => ({ value, label: providerLabels[value] }),
);

const processingLabels = {
  local: "本机处理（本地模型）",
  remote: "远端处理（发送到服务商）",
  unconfigured: "接口地址未配置",
} as const;

type TestState =
  | { kind: "idle" }
  | { kind: "running" }
  | { kind: "background" }
  | { kind: "success"; report: ConnectionReport }
  | { kind: "error"; message: string };

function sameSettings(a: AiSettings, b: AiSettings) {
  return (
    a.enabled === b.enabled &&
    a.provider === b.provider &&
    a.model.trim() === b.model.trim() &&
    (a.provider === "anthropic" || a.baseUrl.trim() === b.baseUrl.trim())
  );
}

export function AiSettingsCard() {
  const [status, setStatus] = useState<AiStatus | null>(null);
  const [loadError, setLoadError] = useState("");
  const [draft, setDraft] = useState<AiSettings | null>(null);
  const [saving, setSaving] = useState(false);
  const [settingsMessage, setSettingsMessage] = useState("");
  const [settingsError, setSettingsError] = useState("");
  const [keyInput, setKeyInput] = useState("");
  const [keyBusy, setKeyBusy] = useState(false);
  const [keyMessage, setKeyMessage] = useState("");
  const [keyError, setKeyError] = useState("");
  const [test, setTest] = useState<TestState>({ kind: "idle" });

  const refresh = useCallback(async () => {
    const next = await getAiStatus();
    setStatus(next);
    setLoadError("");
    return next;
  }, []);

  useEffect(() => {
    refresh().then(
      (next) => {
        setDraft(next.settings);
        // A test started before this page was left is still running in the backend.
        if (next.testRunning) setTest({ kind: "background" });
      },
      (error: unknown) => setLoadError(errorText(error)),
    );
  }, [refresh]);

  if (loadError && !status) {
    return (
      <Card className="shadow-none">
        <CardHeader>
          <CardTitle>AI 模型服务</CardTitle>
        </CardHeader>
        <CardContent className="space-y-3 text-sm">
          <p role="alert">{loadError}</p>
          <Button
            variant="outline"
            onClick={() =>
              refresh().then(
                (next) => setDraft(next.settings),
                (error: unknown) => setLoadError(errorText(error)),
              )
            }
          >
            重试
          </Button>
        </CardContent>
      </Card>
    );
  }

  if (!status || !draft) {
    return (
      <Card className="shadow-none">
        <CardContent
          role="status"
          className="flex items-center gap-3 p-6 text-sm text-muted-foreground"
        >
          <LoaderCircle
            className="size-4 animate-spin motion-reduce:animate-none"
            aria-hidden="true"
          />
          正在读取 AI 设置…
        </CardContent>
      </Card>
    );
  }

  const saved = status.settings;
  const dirty = !sameSettings(draft, saved);
  const provider = saved.provider;
  const running = test.kind === "running" || test.kind === "background";
  const keyOptional =
    provider === "openai-compatible" && status.processing === "local";
  const canTest =
    saved.enabled &&
    !dirty &&
    status.processing !== "unconfigured" &&
    (status.credentialStored || keyOptional);

  const set = (patch: Partial<AiSettings>) => {
    setDraft({ ...draft, ...patch });
    setSettingsMessage("");
    setSettingsError("");
  };

  /** Refreshes status after a successful write; a refresh failure is reported apart from the write. */
  const refreshAfterWrite = async (onError: (message: string) => void) => {
    try {
      return await refresh();
    } catch (error) {
      onError(`已保存，但刷新状态失败：${errorText(error)}`);
      return null;
    }
  };

  const submitSettings = async (event: FormEvent) => {
    event.preventDefault();
    setSaving(true);
    setSettingsError("");
    setSettingsMessage("");
    let next: AiSettings;
    try {
      next = await saveAiSettings(draft);
    } catch (error) {
      setSettingsError(errorText(error));
      setSaving(false);
      return;
    }
    if (!running) setTest({ kind: "idle" });
    setSettingsMessage(
      next.enabled
        ? "设置已保存。AI 服务已启用，仅在你点击操作时发起请求。"
        : "设置已保存。AI 服务已关闭，不会发起新的请求。",
    );
    const fresh = await refreshAfterWrite(setSettingsError);
    setDraft(fresh ? fresh.settings : next);
    if (test.kind === "background" && fresh && !fresh.testRunning)
      setTest({ kind: "idle" });
    setSaving(false);
  };

  const saveKey = async (event: FormEvent) => {
    event.preventDefault();
    setKeyBusy(true);
    setKeyError("");
    setKeyMessage("");
    try {
      await setAiCredential(provider, keyInput);
    } catch (error) {
      setKeyError(errorText(error));
      setKeyBusy(false);
      return;
    }
    setKeyInput("");
    if (!running) setTest({ kind: "idle" });
    setKeyMessage("API Key 已保存到系统钥匙串。");
    await refreshAfterWrite(setKeyError);
    setKeyBusy(false);
  };

  const clearKey = async () => {
    setKeyBusy(true);
    setKeyError("");
    setKeyMessage("");
    try {
      await clearAiCredential(provider);
    } catch (error) {
      setKeyError(errorText(error));
      setKeyBusy(false);
      return;
    }
    if (!running) setTest({ kind: "idle" });
    setKeyMessage("已从系统钥匙串清除 API Key。");
    await refreshAfterWrite(setKeyError);
    setKeyBusy(false);
  };

  const runTest = async () => {
    setTest({ kind: "running" });
    try {
      const report = await testAiConnection();
      setTest({ kind: "success", report });
    } catch (error) {
      setTest({ kind: "error", message: errorText(error) });
    }
  };

  const cancelTest = async () => {
    await cancelAiTest().catch(() => false);
    // A test from an earlier visit has no pending promise here; resync with the backend.
    if (test.kind === "background") await checkBackground();
  };

  const checkBackground = async () => {
    const next = await refresh().catch(() => null);
    if (next && !next.testRunning) setTest({ kind: "idle" });
  };

  return (
    <Card className="shadow-none">
      <CardHeader>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <CardTitle>AI 模型服务</CardTitle>
          <Badge variant={saved.enabled ? "secondary" : "outline"}>
            {saved.enabled ? "已启用" : "未启用"}
          </Badge>
        </div>
        <CardDescription className="leading-6">
          可选功能，默认关闭。启用后只在你主动操作时调用你配置的模型服务；关闭时客户、报价、跟进等本地业务照常使用。
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-6">
        {status.settingsError && (
          <p
            role="alert"
            className="rounded-md border border-destructive/30 bg-destructive/10 p-3 text-sm"
          >
            {status.settingsError} 当前显示的是默认设置。
          </p>
        )}
        <form onSubmit={submitSettings} className="space-y-4" noValidate>
          <label className="flex items-start gap-3 text-sm">
            <input
              type="checkbox"
              className="mt-1"
              checked={draft.enabled}
              onChange={(event) => set({ enabled: event.target.checked })}
            />
            <span>
              <span className="font-medium">启用 AI 服务</span>
              <span className="block text-xs leading-5 text-muted-foreground">
                取消勾选并保存后即停止新的请求，并中止进行中的测试；已发出的请求内容无法从服务商处撤回。
              </span>
            </span>
          </label>
          <div className="grid gap-4 lg:grid-cols-2">
            <div className="space-y-1.5">
              <label id="ai-provider-label" className="text-sm font-medium">
                服务类型
              </label>
              <SelectField
                aria-labelledby="ai-provider-label"
                value={draft.provider}
                options={providerOptions}
                onValueChange={(value) =>
                  set({
                    provider: value as AiProvider,
                    model:
                      value === "anthropic" && !draft.model.trim()
                        ? DEFAULT_ANTHROPIC_MODEL
                        : draft.model,
                  })
                }
              />
            </div>
            <Field
              id="ai-model"
              label="模型名称"
              hint={
                draft.provider === "anthropic"
                  ? `例如 ${DEFAULT_ANTHROPIC_MODEL}`
                  : "填写服务端提供的模型 ID，例如 qwen3"
              }
            >
              <input
                id="ai-model"
                value={draft.model}
                onChange={(event) => set({ model: event.target.value })}
                autoComplete="off"
                spellCheck={false}
                className={fieldClass}
              />
            </Field>
          </div>
          {draft.provider === "openai-compatible" && (
            <Field
              id="ai-base-url"
              label="接口地址"
              hint="填写到 /v1 为止，例如 https://api.example.com/v1；本机模型可用 http://localhost:11434/v1。远端地址必须使用 https。"
            >
              <input
                id="ai-base-url"
                value={draft.baseUrl}
                onChange={(event) => set({ baseUrl: event.target.value })}
                autoComplete="off"
                spellCheck={false}
                inputMode="url"
                className={fieldClass}
              />
            </Field>
          )}
          {settingsError && (
            <p role="alert" className="text-sm text-destructive">
              {settingsError}
            </p>
          )}
          {settingsMessage && (
            <p role="status" className="text-sm text-muted-foreground">
              {settingsMessage}
            </p>
          )}
          <div className="flex flex-wrap gap-2">
            <Button type="submit" disabled={saving || !dirty}>
              {saving && (
                <LoaderCircle
                  className="animate-spin motion-reduce:animate-none"
                  aria-hidden="true"
                />
              )}
              {saving ? "正在保存…" : "保存设置"}
            </Button>
            {dirty && (
              <Button
                type="button"
                variant="ghost"
                disabled={saving}
                onClick={() => setDraft(saved)}
              >
                放弃修改
              </Button>
            )}
          </div>
        </form>

        <Separator />

        <form onSubmit={saveKey} className="space-y-3" noValidate>
          <div className="flex items-center gap-2 text-sm font-medium">
            <KeyRound className="size-4" aria-hidden="true" />
            {providerLabels[provider]} API Key
          </div>
          <p className="text-sm text-muted-foreground" role="status">
            {status.credentialError
              ? status.credentialError
              : status.credentialStored
                ? "已保存在系统钥匙串（内容不显示）。"
                : keyOptional
                  ? "未保存。本机模型通常不需要 API Key。"
                  : "未保存。"}
          </p>
          <Field
            id="ai-key"
            label={status.credentialStored ? "替换 API Key" : "API Key"}
            hint="只保存在系统钥匙串，不写入数据库、日志或设置文件。"
          >
            <input
              id="ai-key"
              type="password"
              value={keyInput}
              onChange={(event) => {
                setKeyInput(event.target.value);
                setKeyError("");
                setKeyMessage("");
              }}
              autoComplete="off"
              spellCheck={false}
              className={fieldClass}
            />
          </Field>
          {keyError && (
            <p role="alert" className="text-sm text-destructive">
              {keyError}
            </p>
          )}
          {keyMessage && (
            <p role="status" className="text-sm text-muted-foreground">
              {keyMessage}
            </p>
          )}
          <div className="flex flex-wrap gap-2">
            <Button
              type="submit"
              variant="outline"
              disabled={keyBusy || !keyInput.trim()}
            >
              保存 API Key
            </Button>
            {status.credentialStored && (
              <Button
                type="button"
                variant="ghost"
                disabled={keyBusy}
                onClick={() => void clearKey()}
              >
                清除 API Key
              </Button>
            )}
          </div>
        </form>

        <Separator />

        <section aria-labelledby="ai-test-heading" className="space-y-3">
          <h3
            id="ai-test-heading"
            className="flex items-center gap-2 text-sm font-medium"
          >
            <PlugZap className="size-4" aria-hidden="true" />
            连接测试
          </h3>
          <dl className="grid gap-2 text-sm sm:grid-cols-[8rem_1fr]">
            <dt className="text-muted-foreground">服务 / 模型</dt>
            <dd className="break-all">
              {providerLabels[provider]} · {saved.model}
            </dd>
            <dt className="text-muted-foreground">请求地址</dt>
            <dd className="break-all font-mono text-xs leading-5">
              {status.endpoint ?? "未配置"}
            </dd>
            <dt className="text-muted-foreground">处理方式</dt>
            <dd>{processingLabels[status.processing]}</dd>
          </dl>
          <p className="text-xs leading-5 text-muted-foreground">
            测试只发送一句固定的英文测试文本，不包含任何客户、报价或知识库内容；单次请求最多生成
            64 个 token、30
            秒超时，失败不会自动重试。远端服务可能按调用计费，实际费用以服务商账单为准。
          </p>
          {!saved.enabled && (
            <p className="text-sm text-muted-foreground">
              启用并保存设置后才能测试连接。
            </p>
          )}
          {saved.enabled && dirty && (
            <p className="text-sm text-muted-foreground">
              有未保存的修改，请先保存设置再测试。
            </p>
          )}
          <div className="flex flex-wrap gap-2">
            <Button
              disabled={!canTest || running}
              onClick={() => void runTest()}
            >
              {running && (
                <LoaderCircle
                  className="animate-spin motion-reduce:animate-none"
                  aria-hidden="true"
                />
              )}
              {running
                ? "正在测试…"
                : test.kind === "idle"
                  ? "测试连接"
                  : "重新测试"}
            </Button>
            {running && (
              <Button variant="outline" onClick={() => void cancelTest()}>
                取消测试
              </Button>
            )}
          </div>
          {test.kind === "success" && (
            <div
              role="status"
              className="space-y-1 rounded-md border bg-muted/40 p-3 text-sm"
            >
              <p className="flex items-center gap-2 font-medium">
                <CircleCheck
                  className="size-4 text-primary"
                  aria-hidden="true"
                />
                连接成功
              </p>
              <p className="text-muted-foreground">
                服务返回模型 {test.report.reportedModel ?? "（未提供）"} · 耗时{" "}
                {test.report.latencyMs} ms
                {test.report.inputTokens !== null &&
                  ` · 输入 ${test.report.inputTokens} / 输出 ${test.report.outputTokens ?? "未知"} tokens`}
              </p>
            </div>
          )}
          {test.kind === "background" && (
            <div role="status" className="space-y-2 text-sm">
              <p>
                上次发起的连接测试仍在进行。可以取消，或稍后刷新查看是否已结束。
              </p>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => void checkBackground()}
              >
                刷新状态
              </Button>
            </div>
          )}
          {test.kind === "error" && (
            <p
              role="alert"
              className="rounded-md border border-destructive/30 bg-destructive/10 p-3 text-sm"
            >
              连接失败：{test.message}
            </p>
          )}
        </section>
      </CardContent>
    </Card>
  );
}
