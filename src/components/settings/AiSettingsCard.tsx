import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type FormEvent,
} from "react";
import {
  CircleCheck,
  KeyRound,
  LoaderCircle,
  PlugZap,
  RefreshCw,
} from "lucide-react";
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
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { Field } from "@/components/catalog/CatalogForms";
import {
  cancelAiTest,
  clearAiCredential,
  errorText,
  getAiStatus,
  listAiModels,
  providerEndpoints,
  providerLabels,
  providers,
  saveAiSettings,
  setAiCredential,
  testAiConnection,
  type AiProvider,
  type AiSettings,
  type AiStatus,
  type ConnectionReport,
  type ModelOption,
} from "@/lib/ai";

type TestState =
  | { kind: "idle" }
  | { kind: "running" }
  | { kind: "background" }
  | { kind: "success"; report: ConnectionReport }
  | { kind: "error"; message: string };

type ModelList =
  | { kind: "idle" }
  | { kind: "loading" }
  | { kind: "ready"; models: ModelOption[] }
  | { kind: "error"; message: string };

const idleLists = (): Record<AiProvider, ModelList> => ({
  deepseek: { kind: "idle" },
  openai: { kind: "idle" },
  anthropic: { kind: "idle" },
});

function sameSettings(a: AiSettings, b: AiSettings) {
  return (
    a.enabled === b.enabled &&
    a.provider === b.provider &&
    a.model.trim() === b.model.trim()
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
  const [lists, setLists] = useState(idleLists);
  // Latest list request per vendor; an older reply never overwrites a newer state.
  const listRequests = useRef<Record<AiProvider, number>>({
    deepseek: 0,
    openai: 0,
    anthropic: 0,
  });

  const refresh = useCallback(async () => {
    const next = await getAiStatus();
    setStatus(next);
    setLoadError("");
    return next;
  }, []);

  const loadModels = useCallback(async (provider: AiProvider) => {
    const request = ++listRequests.current[provider];
    setLists((current) => ({ ...current, [provider]: { kind: "loading" } }));
    let next: ModelList;
    try {
      next = { kind: "ready", models: await listAiModels(provider) };
    } catch (error) {
      next = { kind: "error", message: errorText(error) };
    }
    if (listRequests.current[provider] !== request) return;
    setLists((current) => ({ ...current, [provider]: next }));
    if (next.kind === "ready") {
      const first = next.models[0]?.id ?? "";
      // Preselect the newest model for a vendor that has no model chosen yet.
      setDraft((current) =>
        current && current.provider === provider && !current.model.trim()
          ? { ...current, model: first }
          : current,
      );
    }
  }, []);

  const resetModels = (provider: AiProvider) => {
    listRequests.current[provider] += 1;
    setLists((current) => ({ ...current, [provider]: { kind: "idle" } }));
  };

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

  const tab = draft?.provider;
  const tabKeyStored = Boolean(
    tab && status?.credentials.find((c) => c.provider === tab)?.stored,
  );
  const tabListKind = tab ? lists[tab].kind : "idle";

  // Opening a vendor whose key is saved fetches its model list once.
  useEffect(() => {
    if (tab && tabKeyStored && tabListKind === "idle") void loadModels(tab);
  }, [tab, tabKeyStored, tabListKind, loadModels]);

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
  const provider = draft.provider;
  const credential = status.credentials.find((c) => c.provider === provider);
  const keyStored = credential?.stored ?? false;
  const savedKeyStored =
    status.credentials.find((c) => c.provider === saved.provider)?.stored ??
    false;
  const list = lists[provider];
  const running = test.kind === "running" || test.kind === "background";
  const canTest = saved.enabled && !dirty && savedKeyStored;

  const modelOptions = (() => {
    const models = list.kind === "ready" ? list.models : [];
    const options = models.map((m) => ({ value: m.id, label: m.label }));
    // Keep a model chosen earlier visible even if the vendor no longer lists it.
    if (draft.model && !models.some((m) => m.id === draft.model))
      options.unshift({
        value: draft.model,
        label: `${draft.model}（当前设置）`,
      });
    return options;
  })();

  const set = (patch: Partial<AiSettings>) => {
    setDraft({ ...draft, ...patch });
    setSettingsMessage("");
    setSettingsError("");
  };

  const selectTab = (next: AiProvider) => {
    if (next === provider) return;
    set({
      provider: next,
      model: next === saved.provider ? saved.model : "",
    });
    setKeyInput("");
    setKeyError("");
    setKeyMessage("");
    // A list loaded earlier preselects its newest model right away.
    const loaded = lists[next];
    if (next !== saved.provider && loaded.kind === "ready")
      setDraft((current) =>
        current ? { ...current, model: loaded.models[0]?.id ?? "" } : current,
      );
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
        ? `设置已保存。正在使用 ${providerLabels[next.provider]} · ${next.model}，仅在你点击操作时发起请求。`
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
    setKeyMessage("API Key 已保存到系统钥匙串，正在获取模型列表。");
    // A new key may unlock different models; the effect refetches the list.
    resetModels(provider);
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
    resetModels(provider);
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
            {saved.enabled
              ? `已启用 · ${providerLabels[saved.provider]}`
              : "未启用"}
          </Badge>
        </div>
        <CardDescription className="leading-6">
          可选功能，默认关闭。选择一家模型厂商并保存 API Key
          后，从该厂商的模型列表中选择模型。启用后只在你主动操作时调用；关闭时客户、报价、跟进等本地业务照常使用。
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
        <label className="flex items-start gap-3 text-sm">
          <Checkbox
            className="mt-0.5"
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

        <div className="space-y-4">
          <div
            role="tablist"
            aria-label="模型厂商"
            className="flex flex-wrap gap-2"
          >
            {providers.map((value) => (
              <Button
                key={value}
                type="button"
                role="tab"
                id={`ai-tab-${value}`}
                aria-selected={provider === value}
                aria-controls="ai-provider-panel"
                variant={provider === value ? "default" : "outline"}
                onClick={() => selectTab(value)}
              >
                {providerLabels[value]}
                {saved.provider === value && (
                  <Badge variant={provider === value ? "secondary" : "outline"}>
                    使用中
                  </Badge>
                )}
              </Button>
            ))}
          </div>

          <div
            role="tabpanel"
            id="ai-provider-panel"
            aria-labelledby={`ai-tab-${provider}`}
            className="space-y-5 rounded-md border p-4"
          >
            <form onSubmit={saveKey} className="space-y-3" noValidate>
              <div className="flex items-center gap-2 text-sm font-medium">
                <KeyRound className="size-4" aria-hidden="true" />
                {providerLabels[provider]} API Key
              </div>
              <p className="text-sm text-muted-foreground" role="status">
                {credential?.error
                  ? credential.error
                  : keyStored
                    ? "已保存在系统钥匙串（内容不显示）。"
                    : "未保存。保存后会向该厂商请求一次模型列表，只发送 API Key，不含任何业务资料。"}
              </p>
              <Field
                id="ai-key"
                label={keyStored ? "替换 API Key" : "API Key"}
                hint="只保存在系统钥匙串，不写入数据库、日志或设置文件。"
              >
                <Input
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
                {keyStored && (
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

            <form onSubmit={submitSettings} className="space-y-3" noValidate>
              <div className="flex flex-wrap items-end gap-2">
                <div className="min-w-0 flex-1 space-y-1.5">
                  <label id="ai-model-label" className="text-sm font-medium">
                    模型
                  </label>
                  {keyStored || draft.model ? (
                    <SelectField
                      aria-labelledby="ai-model-label"
                      value={draft.model}
                      options={modelOptions}
                      disabled={modelOptions.length === 0}
                      // The underlying select can report "" while its options change.
                      onValueChange={(value) => value && set({ model: value })}
                    />
                  ) : null}
                </div>
                {keyStored && (
                  <Button
                    type="button"
                    variant="outline"
                    disabled={list.kind === "loading"}
                    onClick={() => void loadModels(provider)}
                  >
                    <RefreshCw
                      className={
                        list.kind === "loading"
                          ? "animate-spin motion-reduce:animate-none"
                          : undefined
                      }
                      aria-hidden="true"
                    />
                    刷新列表
                  </Button>
                )}
              </div>
              <p
                className="text-xs leading-5 text-muted-foreground"
                role={list.kind === "error" ? "alert" : "status"}
              >
                {!keyStored
                  ? `保存 ${providerLabels[provider]} 的 API Key 后，可从它的模型列表中选择。`
                  : list.kind === "loading"
                    ? "正在获取模型列表…"
                    : list.kind === "error"
                      ? `获取模型列表失败：${list.message}`
                      : list.kind === "ready"
                        ? `共 ${list.models.length} 个可用模型，按服务商返回的顺序排列。请求地址 ${providerEndpoints[provider]}。`
                        : ""}
              </p>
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
                <Button
                  type="submit"
                  disabled={saving || !dirty || !draft.model.trim()}
                >
                  {saving && (
                    <LoaderCircle
                      className="animate-spin motion-reduce:animate-none"
                      aria-hidden="true"
                    />
                  )}
                  {saving
                    ? "正在保存…"
                    : provider === saved.provider
                      ? "保存设置"
                      : `保存并改用 ${providerLabels[provider]}`}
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
          </div>
        </div>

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
              {providerLabels[saved.provider]} · {saved.model}
            </dd>
            <dt className="text-muted-foreground">请求地址</dt>
            <dd className="break-all font-mono text-xs leading-5">
              {providerEndpoints[saved.provider]}
            </dd>
          </dl>
          <p className="text-xs leading-5 text-muted-foreground">
            测试已保存的厂商和模型，只发送一句固定的英文测试文本，不包含任何客户、报价或知识库内容；单次请求最多生成
            64 个 token、30
            秒超时，失败不会自动重试。服务按调用计费，实际费用以服务商账单为准。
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
          {saved.enabled && !dirty && !savedKeyStored && (
            <p className="text-sm text-muted-foreground">
              请先保存 {providerLabels[saved.provider]} 的 API Key 再测试。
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
