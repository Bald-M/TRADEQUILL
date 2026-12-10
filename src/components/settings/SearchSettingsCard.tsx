import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type FormEvent,
} from "react";
import { LoaderCircle } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { Separator } from "@/components/ui/separator";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { errorText } from "@/lib/ai";
import {
  cancelSearchTest,
  clearSearchCredential,
  getSearchStatus,
  saveSearchSettings,
  setSearchCredential,
  testSearchConnection,
  type SearchReport,
  type SearchStatus,
} from "@/lib/search";

type TestState =
  | { kind: "idle" }
  | { kind: "running" | "background" }
  | { kind: "success"; report: SearchReport }
  | { kind: "error"; message: string };

export function SearchSettingsCard() {
  const [status, setStatus] = useState<SearchStatus | null>(null);
  const [enabled, setEnabled] = useState(false);
  const [readPages, setReadPages] = useState(false);
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [test, setTest] = useState<TestState>({ kind: "idle" });
  const generation = useRef(0);
  const writing = useRef(false);

  const load = useCallback(async (resetDraft = true) => {
    const id = ++generation.current;
    try {
      const next = await getSearchStatus();
      if (id !== generation.current) return;
      setStatus(next);
      if (resetDraft) {
        setEnabled(next.settings.enabled);
        setReadPages(next.settings.readPages ?? false);
      }
      setError("");
      setTest(next.testRunning ? { kind: "background" } : { kind: "idle" });
    } catch (failure) {
      if (id === generation.current) setError(errorText(failure));
    }
  }, []);

  useEffect(() => {
    void load();
    return () => {
      generation.current += 1;
    };
  }, [load]);

  const running = test.kind === "running" || test.kind === "background";
  const dirty =
    status !== null &&
    (enabled !== status.settings.enabled ||
      readPages !== (status.settings.readPages ?? false));

  // Distinguish successful writes from failed refreshes and invalidate late test replies.
  const write = async (
    operation: () => Promise<unknown>,
    success: string,
    clearKey = false,
  ) => {
    if (writing.current) return;
    writing.current = true;
    setBusy(true);
    setError("");
    setMessage("");
    generation.current += 1;
    setTest(running ? { kind: "background" } : { kind: "idle" });
    try {
      await operation();
      if (clearKey) setKey("");
      setMessage(success);
    } catch (failure) {
      setError(errorText(failure));
      try {
        const next = await getSearchStatus();
        setStatus(next);
        setTest(next.testRunning ? { kind: "background" } : { kind: "idle" });
      } catch {
        /* Preserve the original failure and all input for explicit retry. */
      }
      writing.current = false;
      setBusy(false);
      return;
    }
    try {
      const next = await getSearchStatus();
      setStatus(next);
      setTest(next.testRunning ? { kind: "background" } : { kind: "idle" });
    } catch (failure) {
      // The old status can no longer authorize a test after a successful mutation.
      setStatus(null);
      setError(`已保存，但刷新搜索状态失败：${errorText(failure)}`);
    }
    writing.current = false;
    setBusy(false);
  };

  const run = async () => {
    const id = ++generation.current;
    setTest({ kind: "running" });
    setError("");
    try {
      const report = await testSearchConnection();
      if (id === generation.current) setTest({ kind: "success", report });
    } catch (failure) {
      if (id === generation.current)
        setTest({ kind: "error", message: errorText(failure) });
    }
  };

  const cancel = async () => {
    if (writing.current) return;
    writing.current = true;
    setBusy(true);
    const id = ++generation.current;
    setTest({ kind: "background" });
    try {
      await cancelSearchTest();
      if (id !== generation.current) return;
      setTest({ kind: "idle" });
      setMessage("搜索测试已结束。已发送的查询无法撤回。");
    } catch (failure) {
      if (id === generation.current) setError(errorText(failure));
    } finally {
      writing.current = false;
      setBusy(false);
    }
  };

  const submitKey = (event: FormEvent) => {
    event.preventDefault();
    void write(
      () => setSearchCredential(key),
      "搜索 API Key 已保存到系统钥匙串。",
      true,
    );
  };

  return (
    <Card className="shadow-none" aria-labelledby="search-settings-heading">
      <CardHeader>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <CardTitle id="search-settings-heading">公开搜索服务</CardTitle>
          {status && (
            <Badge variant={status.settings.enabled ? "secondary" : "outline"}>
              {status.settings.enabled ? "搜索已启用" : "搜索未启用"}
            </Badge>
          )}
        </div>
        <CardDescription className="leading-6">
          Brave Search
          API，独立于模型服务，默认关闭。用于连接测试、线索智搜和竞品公开搜索取证。读取网页正文是另一个默认关闭的开关，不经过
          Brave，也不需要 Key。
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-5">
        {error && (
          <p
            role="alert"
            className="break-words rounded-md border border-destructive/30 bg-destructive/10 p-3 text-sm"
          >
            {error}
          </p>
        )}
        {message && (
          <p role="status" className="text-sm text-muted-foreground">
            {message}
          </p>
        )}
        {!status ? (
          error ? (
            <Button
              variant="outline"
              disabled={busy}
              onClick={() => void load()}
            >
              重新读取搜索设置
            </Button>
          ) : (
            <p role="status" className="text-sm text-muted-foreground">
              正在读取搜索设置…
            </p>
          )
        ) : (
          <>
            {status.settingsError && (
              <p role="alert" className="text-sm text-destructive">
                {status.settingsError} 当前显示默认关闭的设置。
              </p>
            )}
            <form
              className="space-y-3"
              onSubmit={(event) => {
                event.preventDefault();
                void write(
                  async () => {
                    const saved = await saveSearchSettings({
                      enabled,
                      readPages,
                    });
                    setEnabled(saved.enabled);
                    setReadPages(saved.readPages ?? false);
                  },
                  [
                    enabled !== status.settings.enabled &&
                      (enabled
                        ? "公开搜索已启用，仅在你主动操作时发出查询。"
                        : "公开搜索已关闭，进行中的搜索测试已取消。"),
                    readPages !== (status.settings.readPages ?? false) &&
                      (readPages
                        ? "网页读取已启用，仅在你主动操作时访问网页。"
                        : "网页读取已关闭，进行中的读取（如有）已取消。"),
                  ]
                    .filter(Boolean)
                    .join("") || "搜索设置已保存。",
                );
              }}
            >
              <label className="flex items-start gap-3 text-sm">
                <Checkbox
                  className="mt-0.5"
                  checked={enabled}
                  disabled={busy}
                  onChange={(event) => setEnabled(event.target.checked)}
                />
                <span>
                  <span className="font-medium">启用公开搜索</span>
                  <span className="block text-xs leading-5 text-muted-foreground">
                    取消勾选并保存会停止新查询并取消在途测试；已发送的查询无法撤回。本地业务和本地检索继续可用。
                  </span>
                </span>
              </label>
              <label className="flex items-start gap-3 text-sm">
                <Checkbox
                  className="mt-0.5"
                  checked={readPages}
                  disabled={busy}
                  onChange={(event) => setReadPages(event.target.checked)}
                />
                <span>
                  <span className="font-medium">允许读取网页正文</span>
                  <span className="block text-xs leading-5 text-muted-foreground">
                    在竞品对比中按你填写的网址读取一个公开 https
                    网页的文字，对方网站会看到你的网络地址。不登录、不执行脚本、不访问本机或内网地址；取消勾选并保存会停止正在进行的读取。
                  </span>
                </span>
              </label>
              <Button
                type="submit"
                disabled={busy || (!dirty && !status.settingsError)}
              >
                保存搜索设置
              </Button>
            </form>
            <Separator />
            <form className="space-y-3" onSubmit={submitKey}>
              <p role="status" className="text-sm text-muted-foreground">
                {status.credentialError ??
                  (status.credentialStored
                    ? "搜索凭据已保存（内容不显示）。"
                    : "尚未保存搜索凭据。")}
              </p>
              <div className="space-y-1.5">
                <label htmlFor="search-key" className="text-sm font-medium">
                  {status.credentialStored
                    ? "替换搜索 API Key"
                    : "搜索 API Key"}
                </label>
                <Input
                  id="search-key"
                  type="password"
                  autoComplete="off"
                  spellCheck={false}
                  disabled={busy}
                  value={key}
                  onChange={(event) => setKey(event.target.value)}
                  aria-describedby="search-key-hint"
                />
                <p
                  id="search-key-hint"
                  className="text-xs leading-5 text-muted-foreground"
                >
                  只存系统钥匙串，与模型 Key
                  分开；不写入数据库、日志或设置文件。需要你自行开通 Brave
                  Search API。
                </p>
              </div>
              <div className="flex flex-wrap gap-2">
                <Button
                  type="submit"
                  variant="outline"
                  disabled={busy || !key.trim()}
                >
                  保存搜索 API Key
                </Button>
                {status.credentialStored && (
                  <Button
                    type="button"
                    variant="ghost"
                    disabled={busy}
                    onClick={() =>
                      void write(clearSearchCredential, "搜索 API Key 已清除。")
                    }
                  >
                    清除搜索 API Key
                  </Button>
                )}
              </div>
            </form>
            <Separator />
            <section
              className="space-y-3"
              aria-labelledby="search-test-heading"
            >
              <h3 id="search-test-heading" className="text-sm font-medium">
                搜索连接测试
              </h3>
              <dl className="grid gap-2 text-sm sm:grid-cols-[6rem_1fr]">
                <dt className="text-muted-foreground">处理方</dt>
                <dd>Brave Search API · 远端联网处理</dd>
                <dt className="text-muted-foreground">请求地址</dt>
                <dd className="break-all font-mono text-xs leading-5">
                  {status.endpoint}
                </dd>
                <dt className="text-muted-foreground">固定查询</dt>
                <dd className="break-words">{status.testQuery}</dd>
              </dl>
              <p className="text-xs leading-5 text-muted-foreground">
                仅发送上面的公开测试查询，不含客户或知识库资料，也不调用模型。最多
                3 条结果、256 KiB 响应、30
                秒超时；不跟随重定向、不读取结果网页、不自动重试。每次测试可能消耗搜索配额或产生费用，实际费用及数据留存以服务商条款为准。
              </p>
              {(!status.settings.enabled ||
                !status.credentialStored ||
                dirty) && (
                <p className="text-sm text-muted-foreground">
                  启用并保存搜索设置、保存搜索凭据后才能测试；修改后请先保存。
                </p>
              )}
              <div className="flex flex-wrap gap-2">
                <Button
                  disabled={
                    busy ||
                    running ||
                    dirty ||
                    !status.settings.enabled ||
                    !status.credentialStored ||
                    !!status.settingsError ||
                    !!status.credentialError
                  }
                  onClick={() => void run()}
                >
                  {running && (
                    <LoaderCircle
                      className="animate-spin motion-reduce:animate-none"
                      aria-hidden="true"
                    />
                  )}
                  {running ? "正在测试搜索…" : "测试搜索连接"}
                </Button>
                {running && (
                  <Button
                    variant="outline"
                    disabled={busy}
                    onClick={() => void cancel()}
                  >
                    取消搜索测试
                  </Button>
                )}
                {test.kind === "background" && (
                  <Button
                    variant="ghost"
                    disabled={busy}
                    onClick={() => void load(false)}
                  >
                    刷新搜索状态
                  </Button>
                )}
              </div>
              {test.kind === "background" && (
                <p role="status" className="text-sm text-muted-foreground">
                  上次的搜索测试仍在进行，可以取消或刷新状态。
                </p>
              )}
              {test.kind === "error" && (
                <p
                  role="alert"
                  className="break-words text-sm text-destructive"
                >
                  搜索连接失败：{test.message}
                </p>
              )}
              {test.kind === "success" && (
                <div className="space-y-3 rounded-md border bg-muted/40 p-3 text-sm">
                  <p role="status" className="font-medium">
                    搜索连接成功 · {test.report.results.length} 条可显示结果
                  </p>
                  <p className="text-xs text-muted-foreground">
                    获取时间：{test.report.retrievedAt}
                    。以下是搜索服务摘要，未读取或核实原网页。
                  </p>
                  {test.report.results.length === 0 && (
                    <p>没有可显示的公开网页结果，可显式重试。</p>
                  )}
                  {test.report.omittedResults > 0 && (
                    <p>
                      已省略 {test.report.omittedResults} 条超限或不符合公开
                      HTTPS 来源格式的结果。
                    </p>
                  )}
                  <ul className="space-y-3">
                    {test.report.results.map((result, index) => (
                      <li
                        key={`${index}-${result.url}`}
                        className="space-y-1 break-words"
                      >
                        <p className="font-medium">{result.title}</p>
                        <p className="break-all text-xs text-muted-foreground">
                          {result.url}
                        </p>
                        <p className="whitespace-pre-wrap leading-6">
                          {result.description}
                        </p>
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </section>
          </>
        )}
      </CardContent>
    </Card>
  );
}
