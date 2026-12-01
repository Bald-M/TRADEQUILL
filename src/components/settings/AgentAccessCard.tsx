import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type FormEvent,
} from "react";
import { Tabs } from "radix-ui";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { LoaderCircle } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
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
import { agentSnippets } from "@/lib/agent-snippets";
import {
  CLIENT_LABELS,
  PERMISSION_LABELS,
  createAgent,
  getAgentOverview,
  resetAgentToken,
  setAgentPort,
  setAgentStatus,
  startAgentService,
  stopAgentService,
  testAgentConnection,
  type AgentOverview,
  type AgentRecord,
  type AuditResult,
  type Client,
  type NewAgentInput,
  type ProbeReport,
  type ServiceState,
} from "@/lib/agents";
import { NewAgentDialog, ResetTokenDialog, TokenDialog } from "./AgentDialogs";
import { SourceSettingsSection } from "./SourceSettingsSection";

type TestState =
  | { kind: "idle" | "running" }
  | { kind: "success"; report: ProbeReport }
  | { kind: "error"; message: string };

const SERVICE_LABELS: Record<ServiceState["kind"], string> = {
  running: "运行中",
  stopped: "已停止",
  failed: "启动失败",
};

const RESULT_LABELS: Record<AuditResult, string> = {
  ok: "成功",
  denied: "拒绝",
  error: "出错",
};

const clients = Object.keys(CLIENT_LABELS) as Client[];

function since(at: string | null): string {
  if (!at) return "从未调用";
  const minutes = Math.floor((Date.now() - new Date(at).getTime()) / 60000);
  if (minutes < 1) return "最近调用 刚刚";
  if (minutes < 60) return `最近调用 ${minutes} 分钟前`;
  if (minutes < 1440) return `最近调用 ${Math.floor(minutes / 60)} 小时前`;
  return `最近调用 ${Math.floor(minutes / 1440)} 天前`;
}

const timeText = (at: string) =>
  new Date(at).toLocaleString("zh-CN", { hour12: false });

function Snippet({
  label,
  what,
  text,
  hint,
  onCopy,
}: {
  label: string;
  what: string;
  text: string;
  hint?: string;
  onCopy: (text: string, what: string) => void;
}) {
  return (
    <div className="space-y-1.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-sm font-medium">{label}</p>
        <Button size="sm" variant="outline" onClick={() => onCopy(text, what)}>
          复制{what}
        </Button>
      </div>
      <pre className="overflow-x-auto whitespace-pre-wrap break-all rounded-md border bg-muted/40 p-3 font-mono text-xs leading-5">
        {text}
      </pre>
      {hint && (
        <p className="text-xs leading-5 text-muted-foreground">{hint}</p>
      )}
    </div>
  );
}

export function AgentAccessCard() {
  const [overview, setOverview] = useState<AgentOverview | null>(null);
  const [loadError, setLoadError] = useState("");
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const [port, setPort] = useState("");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [tab, setTab] = useState<Client>("claude-code");
  const [test, setTest] = useState<TestState>({ kind: "idle" });
  const [creating, setCreating] = useState(false);
  const [resetting, setResetting] = useState<AgentRecord | null>(null);
  const [resetError, setResetError] = useState("");
  const [revealed, setRevealed] = useState<{
    name: string;
    token: string;
  } | null>(null);

  const selectedRef = useRef<string | null>(null);

  const select = (agent: AgentRecord) => {
    selectedRef.current = agent.id;
    setSelectedId(agent.id);
    setTab(agent.client);
    setTest({ kind: "idle" });
  };

  const load = useCallback(async (selectId?: string) => {
    try {
      const next = await getAgentOverview();
      setOverview(next);
      setPort(String(next.port));
      setLoadError("");
      const wanted = selectId ?? selectedRef.current;
      const agent =
        next.agents.find((a) => a.id === wanted) ?? next.agents[0] ?? null;
      if (agent && agent.id !== selectedRef.current) setTab(agent.client);
      selectedRef.current = agent?.id ?? null;
      setSelectedId(selectedRef.current);
    } catch (failure) {
      setLoadError(errorText(failure));
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const act = async <T,>(
    operation: () => Promise<T>,
    done?: (value: T) => void | Promise<void>,
  ) => {
    setBusy(true);
    setError("");
    setMessage("");
    try {
      const value = await operation();
      await done?.(value);
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setBusy(false);
    }
  };

  const copy = (text: string, label: string) => {
    writeText(text).then(
      () => setMessage(`已复制${label}。`),
      (failure) => setError(`复制失败：${errorText(failure)}`),
    );
  };

  const setService = (service: ServiceState) =>
    setOverview((current) => current && { ...current, service });

  const create = async (input: NewAgentInput) => {
    try {
      const created = await createAgent(input);
      setCreating(false);
      setRevealed({ name: created.agent.name, token: created.token });
      void load(created.agent.id);
      return null;
    } catch (failure) {
      return errorText(failure);
    }
  };

  // Errors stay inside the reset dialog, which would otherwise hide them.
  const reset = async (agent: AgentRecord) => {
    setBusy(true);
    setResetError("");
    try {
      const created = await resetAgentToken(agent.id);
      setResetting(null);
      setTest({ kind: "idle" });
      setRevealed({ name: created.agent.name, token: created.token });
      await load(agent.id);
    } catch (failure) {
      setResetError(errorText(failure));
    } finally {
      setBusy(false);
    }
  };

  const runTest = async (id: string) => {
    setTest({ kind: "running" });
    let next: TestState;
    try {
      next = { kind: "success", report: await testAgentConnection(id) };
    } catch (failure) {
      next = { kind: "error", message: errorText(failure) };
    }
    // Drop a late reply once another agent is selected.
    if (selectedRef.current === id) setTest(next);
    // The test call itself lands in the audit list.
    await load();
  };

  const savePort = (event: FormEvent) => {
    event.preventDefault();
    const value = Number(port);
    if (!Number.isInteger(value) || value < 1024 || value > 65535) {
      setError("端口需为 1024–65535 之间的整数。");
      return;
    }
    void act(
      () => setAgentPort(value),
      async (service) => {
        setService(service);
        setMessage("端口已保存。");
        await load();
      },
    );
  };

  const service = overview?.service;
  const address = overview && `http://127.0.0.1:${overview.port}/mcp`;
  const selected = overview?.agents.find((a) => a.id === selectedId) ?? null;

  return (
    <Card className="shadow-none" aria-labelledby="agent-access-heading">
      <CardHeader>
        <CardTitle id="agent-access-heading">Agent 与数据源</CardTitle>
        <CardDescription className="leading-6">
          外部 Agent 通过本机 MCP 服务接入，每个 Agent
          使用自己的令牌；令牌只存系统钥匙串。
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
        {!overview || !service || !address ? (
          loadError ? (
            <div className="space-y-3">
              <p role="alert" className="break-words text-sm text-destructive">
                {loadError}
              </p>
              <Button variant="outline" onClick={() => void load()}>
                重试
              </Button>
            </div>
          ) : (
            <p role="status" className="text-sm text-muted-foreground">
              正在读取 Agent 设置…
            </p>
          )
        ) : (
          <>
            <section className="space-y-3" aria-labelledby="mcp-heading">
              <div className="flex flex-wrap items-center gap-2">
                <h3 id="mcp-heading" className="text-sm font-medium">
                  本机 MCP 服务
                </h3>
                <Badge
                  variant={
                    service.kind === "running"
                      ? "secondary"
                      : service.kind === "failed"
                        ? "destructive"
                        : "outline"
                  }
                >
                  {SERVICE_LABELS[service.kind]}
                </Badge>
              </div>
              <p className="break-all font-mono text-xs leading-5">
                {address} · 只监听本机
              </p>
              {service.kind === "failed" && (
                <p
                  role="alert"
                  className="break-words text-sm text-destructive"
                >
                  启动失败：{service.reason}
                  修改端口并保存后，请点击「启动服务」。
                </p>
              )}
              <div className="flex flex-wrap items-end gap-2">
                <Button variant="outline" onClick={() => copy(address, "地址")}>
                  复制地址
                </Button>
                {service.kind === "running" ? (
                  <Button
                    variant="outline"
                    disabled={busy}
                    onClick={() => void act(stopAgentService, setService)}
                  >
                    停止服务
                  </Button>
                ) : (
                  <Button
                    disabled={busy}
                    onClick={() => void act(startAgentService, setService)}
                  >
                    启动服务
                  </Button>
                )}
                <form className="flex items-end gap-2" onSubmit={savePort}>
                  <div className="space-y-1">
                    <label htmlFor="agent-port" className="text-xs">
                      端口
                    </label>
                    <Input
                      id="agent-port"
                      type="number"
                      inputMode="numeric"
                      className="w-28"
                      min={1024}
                      max={65535}
                      disabled={busy}
                      value={port}
                      onChange={(event) => setPort(event.target.value)}
                    />
                  </div>
                  <Button
                    type="submit"
                    variant="outline"
                    disabled={busy || port === String(overview.port)}
                  >
                    保存端口
                  </Button>
                </form>
              </div>
            </section>
            <Separator />
            <section className="space-y-3" aria-labelledby="agents-heading">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <h3 id="agents-heading" className="text-sm font-medium">
                  已登记的 Agent
                </h3>
                <Button
                  variant="outline"
                  disabled={busy}
                  onClick={() => setCreating(true)}
                >
                  新建 Agent
                </Button>
              </div>
              {overview.agents.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                  还没有登记的 Agent
                </p>
              ) : (
                <ul className="space-y-1">
                  {overview.agents.map((agent) => (
                    <li key={agent.id}>
                      <button
                        type="button"
                        aria-pressed={agent.id === selectedId}
                        onClick={() => select(agent)}
                        className="flex w-full flex-wrap items-center justify-between gap-2 rounded-md border px-3 py-2 text-left text-sm outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring/50 aria-pressed:bg-accent"
                      >
                        <span className="min-w-0 break-words">
                          <span className="font-medium">{agent.name}</span>
                          <span className="block text-xs text-muted-foreground">
                            {PERMISSION_LABELS[agent.permission]} ·{" "}
                            {since(agent.lastCallAt)}
                          </span>
                        </span>
                        <Badge
                          variant={
                            agent.status === "active" ? "secondary" : "outline"
                          }
                        >
                          {agent.status === "active" ? "已启用" : "已停用"}
                        </Badge>
                      </button>
                    </li>
                  ))}
                </ul>
              )}
            </section>
            <Separator />
            <section className="space-y-3" aria-labelledby="config-heading">
              <h3 id="config-heading" className="text-sm font-medium">
                接入配置{selected && ` · ${selected.name}`}
              </h3>
              <Tabs.Root
                value={tab}
                onValueChange={(value) => setTab(value as Client)}
              >
                <Tabs.List
                  aria-label="客户端"
                  className="inline-flex flex-wrap gap-1 rounded-md border p-1"
                >
                  {clients.map((client) => (
                    <Tabs.Trigger
                      key={client}
                      value={client}
                      className="rounded-sm px-3 py-1 text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring/50 data-[state=active]:bg-secondary data-[state=active]:font-medium"
                    >
                      {CLIENT_LABELS[client]}
                    </Tabs.Trigger>
                  ))}
                </Tabs.List>
                {clients.map((client) => {
                  const s = agentSnippets({
                    client,
                    platform: overview.platform,
                    port: overview.port,
                  });
                  return (
                    <Tabs.Content
                      key={client}
                      value={client}
                      className="mt-3 space-y-3 outline-none"
                    >
                      <Snippet
                        label="第 1 步：设置环境变量"
                        what="环境变量命令"
                        text={s.envStep}
                        hint={s.envHint}
                        onCopy={copy}
                      />
                      {client === "dsh" ? (
                        <p className="text-sm">第 2 步：{s.registerStep}</p>
                      ) : (
                        <Snippet
                          label="第 2 步：登记命令"
                          what="登记命令"
                          text={s.registerStep}
                          onCopy={copy}
                        />
                      )}
                      {s.configFile && (
                        <Snippet
                          label={
                            client === "dsh"
                              ? s.configFile.path
                              : `等价配置：${s.configFile.path}`
                          }
                          what="配置片段"
                          text={s.configFile.body}
                          onCopy={copy}
                        />
                      )}
                    </Tabs.Content>
                  );
                })}
              </Tabs.Root>
              <p className="text-xs leading-5 text-muted-foreground">
                片段里不含令牌；令牌只在创建或重置时显示一次。
              </p>
              {selected && (
                <div className="space-y-2">
                  <div className="flex flex-wrap gap-2">
                    <Button
                      disabled={busy || test.kind === "running"}
                      onClick={() => void runTest(selected.id)}
                    >
                      {test.kind === "running" && (
                        <LoaderCircle
                          className="animate-spin motion-reduce:animate-none"
                          aria-hidden="true"
                        />
                      )}
                      测试连接
                    </Button>
                    <Button
                      variant="outline"
                      disabled={busy}
                      onClick={() => {
                        setResetError("");
                        setResetting(selected);
                      }}
                    >
                      重置令牌
                    </Button>
                    <Button
                      variant="ghost"
                      disabled={busy}
                      onClick={() =>
                        void act(
                          () =>
                            setAgentStatus(
                              selected.id,
                              selected.status === "active"
                                ? "disabled"
                                : "active",
                            ),
                          () => load(selected.id),
                        )
                      }
                    >
                      {selected.status === "active" ? "停用" : "启用"}
                    </Button>
                  </div>
                  {test.kind === "running" && (
                    <p role="status" className="text-sm text-muted-foreground">
                      正在测试连接…
                    </p>
                  )}
                  {test.kind === "success" && (
                    <p role="status" className="text-sm">
                      测试结果：whoami 返回「{test.report.name}，
                      {PERMISSION_LABELS[test.report.permission]}」
                      {test.report.elapsedMs} ms
                    </p>
                  )}
                  {test.kind === "error" && (
                    <p
                      role="alert"
                      className="break-words text-sm text-destructive"
                    >
                      测试连接失败：{test.message}
                    </p>
                  )}
                </div>
              )}
            </section>
            <Separator />
            <SourceSettingsSection />
            <Separator />
            <section className="space-y-3" aria-labelledby="audit-heading">
              <h3 id="audit-heading" className="text-sm font-medium">
                最近调用（最近 20 条）
              </h3>
              {overview.audit.length === 0 ? (
                <p className="text-sm text-muted-foreground">还没有调用记录</p>
              ) : (
                <div className="overflow-x-auto">
                  <table className="w-full text-left text-sm">
                    <thead className="text-xs text-muted-foreground">
                      <tr>
                        <th className="py-1 pr-3 font-normal">时间</th>
                        <th className="py-1 pr-3 font-normal">Agent</th>
                        <th className="py-1 pr-3 font-normal">工具</th>
                        <th className="py-1 pr-3 font-normal">结果</th>
                        <th className="py-1 font-normal">耗时</th>
                      </tr>
                    </thead>
                    <tbody>
                      {overview.audit.map((entry, index) => (
                        <tr key={`${entry.at}-${index}`} className="border-t">
                          <td className="py-1 pr-3 whitespace-nowrap">
                            {timeText(entry.at)}
                          </td>
                          <td className="py-1 pr-3 break-words">
                            {entry.agentName ?? "未识别"}
                          </td>
                          <td className="py-1 pr-3 font-mono text-xs">
                            {entry.tool}
                          </td>
                          <td className="py-1 pr-3">
                            {RESULT_LABELS[entry.result]}
                            {entry.reason && `（${entry.reason}）`}
                          </td>
                          <td className="py-1 whitespace-nowrap">
                            {entry.durationMs} ms
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </section>
            <NewAgentDialog
              open={creating}
              platform={overview.platform}
              onClose={() => setCreating(false)}
              onCreate={create}
            />
            <TokenDialog
              revealed={revealed}
              onClose={() => setRevealed(null)}
            />
            <ResetTokenDialog
              name={resetting?.name ?? null}
              busy={busy}
              error={resetError}
              onClose={() => {
                setResetError("");
                setResetting(null);
              }}
              onConfirm={() => resetting && void reset(resetting)}
            />
          </>
        )}
      </CardContent>
    </Card>
  );
}
