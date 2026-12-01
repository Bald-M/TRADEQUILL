import { useCallback, useEffect, useState, type FormEvent } from "react";
import { LoaderCircle } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { errorText } from "@/lib/ai";
import {
  clearSourceCredential,
  getSourceStatus,
  setSourceCredential,
  testSourceConnection,
  type SourceStatus,
  type ToolsReport,
} from "@/lib/agents";

type TestState =
  | { kind: "idle" | "running" }
  | { kind: "success"; report: ToolsReport }
  | { kind: "error"; message: string };

export function SourceSettingsSection() {
  const [status, setStatus] = useState<SourceStatus | null>(null);
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [test, setTest] = useState<TestState>({ kind: "idle" });

  const load = useCallback(async () => {
    try {
      setStatus(await getSourceStatus());
      setError("");
    } catch (failure) {
      setError(errorText(failure));
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const write = async (operation: () => Promise<void>, success: string) => {
    setBusy(true);
    setError("");
    setMessage("");
    setTest({ kind: "idle" });
    try {
      await operation();
      setKey("");
      setMessage(success);
    } catch (failure) {
      setError(errorText(failure));
    }
    await load();
    setBusy(false);
  };

  const submit = (event: FormEvent) => {
    event.preventDefault();
    void write(
      () => setSourceCredential(key),
      "卖家精灵授权已保存到系统钥匙串。",
    );
  };

  const run = async () => {
    setTest({ kind: "running" });
    try {
      setTest({ kind: "success", report: await testSourceConnection() });
    } catch (failure) {
      setTest({ kind: "error", message: errorText(failure) });
    }
  };

  const stored = status?.credentialStored ?? false;

  return (
    <section className="space-y-3" aria-labelledby="source-heading">
      <div className="flex flex-wrap items-center gap-2">
        <h3 id="source-heading" className="text-sm font-medium">
          数据源 · 卖家精灵
        </h3>
        {status && (
          <Badge variant={stored ? "secondary" : "outline"}>
            {stored ? "已保存授权" : "未保存授权"}
          </Badge>
        )}
      </div>
      {error && (
        <p role="alert" className="break-words text-sm text-destructive">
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
          <Button variant="outline" onClick={() => void load()}>
            重新读取数据源设置
          </Button>
        ) : (
          <p role="status" className="text-sm text-muted-foreground">
            正在读取数据源设置…
          </p>
        )
      ) : (
        <>
          {status.credentialError && (
            <p role="alert" className="text-sm text-destructive">
              {status.credentialError}
            </p>
          )}
          <dl className="grid gap-2 text-sm sm:grid-cols-[6rem_1fr]">
            <dt className="text-muted-foreground">端点</dt>
            <dd className="break-all font-mono text-xs leading-5">
              {status.endpoint}
            </dd>
            <dt className="text-muted-foreground">用量</dt>
            <dd>未接入（#63）</dd>
          </dl>
          <form className="space-y-2" onSubmit={submit}>
            <label htmlFor="source-key" className="text-sm font-medium">
              卖家精灵授权
            </label>
            <Input
              id="source-key"
              type="password"
              autoComplete="off"
              spellCheck={false}
              disabled={busy}
              value={key}
              onChange={(event) => setKey(event.target.value)}
              aria-describedby="source-key-hint"
            />
            <p
              id="source-key-hint"
              className="text-xs leading-5 text-muted-foreground"
            >
              只存系统钥匙串，保存后不再显示。过渡期内外部 Agent 仍可按
              sellersprite 技能直连，source_query 上线后移除直连配置。
            </p>
            <div className="flex flex-wrap gap-2">
              <Button
                type="submit"
                variant="outline"
                disabled={busy || !key.trim()}
              >
                {stored ? "更新授权" : "保存授权"}
              </Button>
              {stored && (
                <Button
                  type="button"
                  variant="ghost"
                  disabled={busy}
                  onClick={() =>
                    void write(clearSourceCredential, "卖家精灵授权已清除。")
                  }
                >
                  清除授权
                </Button>
              )}
              <Button
                type="button"
                variant="outline"
                disabled={busy || !stored || test.kind === "running"}
                onClick={() => void run()}
              >
                {test.kind === "running" && (
                  <LoaderCircle
                    className="animate-spin motion-reduce:animate-none"
                    aria-hidden="true"
                  />
                )}
                {test.kind === "running" ? "正在测试…" : "测试卖家精灵连接"}
              </Button>
            </div>
            <p className="text-xs leading-5 text-muted-foreground">
              测试只列出工具清单，不消耗查询次数。
            </p>
          </form>
          {test.kind === "success" && (
            <p role="status" className="break-words text-sm">
              连接成功 · {test.report.toolCount} 个工具 ·{" "}
              {test.report.elapsedMs} ms
              {test.report.sample.length > 0 &&
                `：${test.report.sample.join("、")}`}
            </p>
          )}
          {test.kind === "error" && (
            <p role="alert" className="break-words text-sm text-destructive">
              卖家精灵连接失败：{test.message}
            </p>
          )}
        </>
      )}
    </section>
  );
}
