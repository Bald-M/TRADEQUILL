import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
} from "react";
import {
  Bot,
  Check,
  Copy,
  LoaderCircle,
  MessageSquarePlus,
  Pencil,
  RefreshCw,
  Send,
  Settings2,
  Square,
  Trash2,
  X,
} from "lucide-react";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Badge } from "@/components/ui/badge";
import { Input, Textarea } from "@/components/ui/input";
import { SelectField } from "@/components/ui/select";
import {
  errorText,
  getAiStatus,
  listAiModels,
  providerLabels,
  providers,
  type AiProvider,
  type AiStatus,
  type ModelOption,
} from "@/lib/ai";
import {
  createChatSession,
  deleteChatSession,
  listChatMessages,
  listChatSessions,
  regenerateChatReply,
  renameChatSession,
  sendChatMessage,
  setChatSessionModel,
  stopChatReply,
  chatReplyRunning,
  type ChatMessage,
  type ChatSession,
  type ModelChoice,
  type SendResult,
} from "@/lib/chat";

type Load<T> =
  | { kind: "loading" }
  | { kind: "ready"; data: T }
  | { kind: "error"; message: string };
type ModelList =
  | { kind: "loading" }
  | { kind: "ready"; models: ModelOption[] }
  | { kind: "error"; message: string };
/** The reply being streamed, shown until the stored messages are reloaded. */
type Pending = { sessionId: number; user: string | null; text: string };

const time = (value: string) =>
  new Date(value).toLocaleString("zh-CN", {
    month: "numeric",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
function without<T>(record: Record<number, T>, id: number) {
  const next = { ...record };
  delete next[id];
  return next;
}
const tokens = (value: number | null) => (value === null ? "未知" : value);

/** Vendors that can be used now: AI is enabled and the vendor's key is saved. */
function usableProviders(status: AiStatus): AiProvider[] {
  if (!status.settings.enabled) return [];
  return providers.filter(
    (provider) =>
      status.credentials.find((c) => c.provider === provider)?.stored,
  );
}

export function ChatWorkspace({
  active,
  onOpenSettings,
}: {
  active: boolean;
  onOpenSettings: () => void;
}) {
  const [status, setStatus] = useState<Load<AiStatus>>({ kind: "loading" });
  const [sessions, setSessions] = useState<Load<ChatSession[]>>({
    kind: "loading",
  });
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [messages, setMessages] = useState<Load<ChatMessage[]>>({
    kind: "loading",
  });
  const [models, setModels] = useState<Partial<Record<AiProvider, ModelList>>>(
    {},
  );
  const [pending, setPending] = useState<Pending | null>(null);
  /** `retry` is false when the message never reached storage: retrying would act on an older reply. */
  const [errors, setErrors] = useState<
    Record<number, { message: string; retry: boolean }>
  >({});
  const [drafts, setDrafts] = useState<Record<number, string>>({});
  /** A reply started before this page was remounted is still running in the backend. */
  const [background, setBackground] = useState(false);
  const [focusKey, setFocusKey] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState("");
  const [renaming, setRenaming] = useState<{ id: number; title: string }>();
  const [deleting, setDeleting] = useState<number | null>(null);
  const [copied, setCopied] = useState<number | null>(null);
  const logRef = useRef<HTMLDivElement>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);
  const selectedRef = useRef<number | null>(null);
  selectedRef.current = selectedId;

  const usable = status.kind === "ready" ? usableProviders(status.data) : [];
  const ready = usable.length > 0;
  const sessionList = sessions.kind === "ready" ? sessions.data : [];
  const session = sessionList.find((s) => s.id === selectedId) ?? null;
  const running = pending !== null;
  const draft = selectedId !== null ? (drafts[selectedId] ?? "") : "";
  const setDraftFor = (id: number, value: string) =>
    setDrafts((current) => ({ ...current, [id]: value }));

  const refreshStatus = useCallback(async () => {
    try {
      setStatus({ kind: "ready", data: await getAiStatus() });
    } catch (error) {
      setStatus({ kind: "error", message: errorText(error) });
    }
  }, []);

  const refreshSessions = useCallback(async () => {
    try {
      const data = await listChatSessions();
      setSessions({ kind: "ready", data });
      setSelectedId((current) =>
        current !== null && data.some((s) => s.id === current)
          ? current
          : (data[0]?.id ?? null),
      );
    } catch (error) {
      setSessions({ kind: "error", message: errorText(error) });
    }
  }, []);

  const refreshMessages = useCallback(async (sessionId: number) => {
    try {
      const data = await listChatMessages(sessionId);
      if (selectedRef.current === sessionId)
        setMessages({ kind: "ready", data });
      return data;
    } catch (error) {
      if (selectedRef.current === sessionId)
        setMessages({ kind: "error", message: errorText(error) });
      return null;
    }
  }, []);

  const loadModels = useCallback(async (provider: AiProvider) => {
    setModels((current) => ({ ...current, [provider]: { kind: "loading" } }));
    let next: ModelList;
    try {
      next = { kind: "ready", models: await listAiModels(provider) };
    } catch (error) {
      next = { kind: "error", message: errorText(error) };
    }
    setModels((current) => ({ ...current, [provider]: next }));
    return next;
  }, []);

  // Settings may change on another page; re-read them whenever this page is shown.
  useEffect(() => {
    if (active) void refreshStatus();
  }, [active, refreshStatus]);

  useEffect(() => {
    if (ready && sessions.kind === "loading") void refreshSessions();
  }, [ready, sessions.kind, refreshSessions]);

  useEffect(() => {
    if (!ready) return;
    chatReplyRunning().then(setBackground, () => undefined);
  }, [ready]);

  // Returns focus to a control after the element that held it was replaced.
  useEffect(() => {
    if (!focusKey) return;
    const target = rootRef.current?.querySelector<HTMLElement>(
      `[data-focus-key="${focusKey}"]`,
    );
    if (target) {
      target.focus();
      setFocusKey(null);
    }
  }, [focusKey, sessions, renaming, deleting]);

  useEffect(() => {
    if (selectedId === null) return;
    setMessages({ kind: "loading" });
    void refreshMessages(selectedId);
  }, [selectedId, refreshMessages]);

  // Model lists are read only for a vendor in use, and only while AI is usable.
  const sessionProvider = session?.provider;
  useEffect(() => {
    if (active && ready && sessionProvider && !models[sessionProvider])
      void loadModels(sessionProvider);
  }, [active, ready, sessionProvider, models, loadModels]);

  useEffect(() => {
    const log = logRef.current;
    if (log) log.scrollTop = log.scrollHeight;
  }, [messages, pending?.text]);

  if (status.kind === "loading")
    return (
      <p role="status" className="flex items-center gap-2 text-sm">
        <LoaderCircle
          className="size-4 animate-spin motion-reduce:animate-none"
          aria-hidden="true"
        />
        正在读取 AI 设置…
      </p>
    );

  if (status.kind === "error")
    return (
      <Card className="shadow-none">
        <CardHeader>
          <CardTitle>无法读取 AI 设置</CardTitle>
          <CardDescription role="alert" className="leading-6">
            {status.message}
          </CardDescription>
        </CardHeader>
        <CardContent>
          <Button variant="outline" onClick={() => void refreshStatus()}>
            <RefreshCw aria-hidden="true" />
            重试
          </Button>
        </CardContent>
      </Card>
    );

  if (!ready)
    return (
      <Card className="shadow-none">
        <CardHeader>
          <CardTitle className="flex items-center gap-2">
            <Bot className="size-5" aria-hidden="true" />
            还不能开始对话
          </CardTitle>
          <CardDescription className="leading-6">
            {status.data.settings.enabled
              ? "还没有保存任何模型服务的 API Key。"
              : "AI 服务未启用。"}
            请先在设置页启用 AI，并保存 DeepSeek、ChatGPT 或 Claude 的 API
            Key。在此之前这里不会发出任何请求。
          </CardDescription>
        </CardHeader>
        <CardContent>
          <Button onClick={onOpenSettings}>
            <Settings2 aria-hidden="true" />
            前往设置
          </Button>
        </CardContent>
      </Card>
    );

  const settings = status.data.settings;
  const defaultModel = async (provider: AiProvider): Promise<string | null> => {
    if (provider === settings.provider) return settings.model;
    const list = models[provider];
    const loaded = list?.kind === "ready" ? list : await loadModels(provider);
    if (loaded.kind === "ready") return loaded.models[0]?.id ?? null;
    setActionError(
      `获取 ${providerLabels[provider]} 模型列表失败：${loaded.message}`,
    );
    return null;
  };

  const act = async (operation: () => Promise<void>) => {
    setBusy(true);
    setActionError("");
    try {
      await operation();
    } catch (error) {
      setActionError(errorText(error));
    } finally {
      setBusy(false);
    }
  };

  const newSession = () =>
    act(async () => {
      const provider = usable.includes(settings.provider)
        ? settings.provider
        : usable[0];
      const model = await defaultModel(provider);
      if (!model) return;
      const created = await createChatSession({ provider, model });
      setSessions((current) =>
        current.kind === "ready"
          ? { kind: "ready", data: [created, ...current.data] }
          : current,
      );
      setSelectedId(created.id);
      inputRef.current?.focus();
    });

  const replaceSession = (next: ChatSession) =>
    setSessions((current) =>
      current.kind === "ready"
        ? {
            kind: "ready",
            data: current.data.map((s) => (s.id === next.id ? next : s)),
          }
        : current,
    );

  const changeModel = (choice: ModelChoice) =>
    act(async () => {
      if (!session) return;
      replaceSession(await setChatSessionModel(session.id, choice));
    });

  const changeProvider = (provider: AiProvider) =>
    act(async () => {
      if (!session || provider === session.provider) return;
      const model = await defaultModel(provider);
      if (model)
        replaceSession(
          await setChatSessionModel(session.id, { provider, model }),
        );
    });

  const closeRename = (id: number) => {
    setRenaming(undefined);
    setFocusKey(`rename-${id}`);
  };

  const saveRename = () => {
    if (busy || !renaming) return;
    const { id, title } = renaming;
    void act(async () => {
      replaceSession(await renameChatSession(id, title));
      closeRename(id);
    });
  };

  const keepSession = (id: number) => {
    setDeleting(null);
    setFocusKey(`delete-${id}`);
  };

  const confirmDelete = (id: number) => {
    if (busy) return;
    void act(async () => {
      await deleteChatSession(id);
      setDeleting(null);
      setErrors((current) => without(current, id));
      setDrafts((current) => without(current, id));
      await refreshSessions();
      setFocusKey("new-session");
    });
  };

  /** Runs a send or regenerate; reloads the stored messages whatever the result. */
  const reply = async (
    sessionId: number,
    user: string | null,
    request: (onText: (text: string) => void) => Promise<SendResult>,
  ) => {
    setPending({ sessionId, user, text: "" });
    setErrors((current) => without(current, sessionId));
    let failure: string | null = null;
    let stored = true;
    setBackground(false);
    try {
      const result = await request((text) =>
        setPending((current) =>
          current ? { ...current, text: current.text + text } : current,
        ),
      );
      failure = result.error;
    } catch (error) {
      failure = errorText(error);
      stored = false;
    }
    const saved = await refreshMessages(sessionId);
    setPending(null);
    const last = saved ? saved[saved.length - 1] : undefined;
    const unsent =
      user !== null &&
      !stored &&
      !(last?.role === "user" && last.content === user);
    if (failure)
      setErrors((current) => ({
        ...current,
        [sessionId]: { message: failure, retry: !unsent && !!last },
      }));
    // A message that was never stored goes back into that session's input.
    if (unsent)
      setDrafts((current) =>
        current[sessionId] ? current : { ...current, [sessionId]: user },
      );
    void refreshSessions();
  };

  const send = () => {
    const content = draft;
    if (!session || running || background || !content.trim()) return;
    setDraftFor(session.id, "");
    const choice = { provider: session.provider, model: session.model };
    void reply(session.id, content, (onText) =>
      sendChatMessage(session.id, content, choice, onText),
    );
  };

  const regenerate = () => {
    if (!session || running || background) return;
    const choice = { provider: session.provider, model: session.model };
    void reply(session.id, null, (onText) =>
      regenerateChatReply(session.id, choice, onText),
    );
  };

  const stop = () => void stopChatReply();
  const stopBackground = async () => {
    await stopChatReply().catch(() => undefined);
    setBackground(false);
    if (selectedId !== null) void refreshMessages(selectedId);
  };

  const copy = async (message: ChatMessage) => {
    try {
      await writeText(message.content);
      setCopied(message.id);
      setTimeout(
        () => setCopied((id) => (id === message.id ? null : id)),
        2000,
      );
    } catch (error) {
      setActionError(`复制失败：${errorText(error)}`);
    }
  };

  const onComposerKey = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (
      event.key === "Enter" &&
      !event.shiftKey &&
      !event.nativeEvent.isComposing
    ) {
      event.preventDefault();
      send();
    }
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    // Only the reply shown on screen is stopped.
    if (event.key === "Escape" && shownPending) {
      event.preventDefault();
      stop();
    }
  };

  const list = messages.kind === "ready" ? messages.data : [];
  const shownPending =
    pending && pending.sessionId === selectedId ? pending : null;
  const last = list[list.length - 1] as ChatMessage | undefined;
  const sessionError = selectedId !== null ? errors[selectedId] : undefined;
  const errorMessage = sessionError?.message ?? actionError;
  const modelList = session ? models[session.provider] : undefined;
  const modelOptions: ModelOption[] = [
    ...(modelList?.kind === "ready" ? modelList.models : []),
  ];
  if (session && !modelOptions.some((m) => m.id === session.model))
    modelOptions.unshift({ id: session.model, label: session.model });

  return (
    <div
      ref={rootRef}
      className="grid gap-4 lg:grid-cols-[15rem_minmax(0,1fr)]"
      onKeyDown={onKeyDown}
    >
      <Card className="shadow-none lg:h-[max(28rem,calc(100vh-17rem))]">
        <div className="flex items-center justify-between gap-2 px-4">
          <h2 className="text-sm font-medium">会话</h2>
          <Button
            size="sm"
            variant="outline"
            data-focus-key="new-session"
            aria-disabled={busy}
            onClick={() => {
              if (!busy) void newSession();
            }}
          >
            <MessageSquarePlus aria-hidden="true" />
            新建对话
          </Button>
        </div>
        <div className="max-h-48 min-h-0 flex-1 overflow-y-auto px-2 lg:max-h-none dark:scheme-dark">
          {sessions.kind === "loading" && (
            <p role="status" className="px-2 text-sm text-muted-foreground">
              正在读取会话…
            </p>
          )}
          {sessions.kind === "error" && (
            <div className="space-y-2 px-2">
              <p role="alert" className="text-sm text-destructive">
                读取会话失败：{sessions.message}
              </p>
              <Button
                size="sm"
                variant="outline"
                onClick={() => void refreshSessions()}
              >
                重试
              </Button>
            </div>
          )}
          {sessions.kind === "ready" && sessionList.length === 0 && (
            <p className="px-2 text-sm leading-6 text-muted-foreground">
              还没有对话。点击「新建对话」开始。
            </p>
          )}
          <ul className="space-y-1">
            {sessionList.map((item) => (
              <li key={item.id}>
                {renaming?.id === item.id ? (
                  <form
                    className="flex items-center gap-1 p-1"
                    onSubmit={(event) => {
                      event.preventDefault();
                      void saveRename();
                    }}
                  >
                    <Input
                      autoFocus
                      aria-label="会话名称"
                      maxLength={80}
                      value={renaming.title}
                      onChange={(event) =>
                        setRenaming({ id: item.id, title: event.target.value })
                      }
                      onKeyDown={(event) => {
                        if (event.key === "Escape") {
                          event.stopPropagation();
                          closeRename(item.id);
                        }
                      }}
                    />
                    <Button
                      type="submit"
                      size="icon-sm"
                      variant="ghost"
                      aria-label="保存名称"
                      aria-disabled={busy}
                    >
                      <Check aria-hidden="true" />
                    </Button>
                    <Button
                      type="button"
                      size="icon-sm"
                      variant="ghost"
                      aria-label="取消重命名"
                      onClick={() => closeRename(item.id)}
                    >
                      <X aria-hidden="true" />
                    </Button>
                  </form>
                ) : deleting === item.id ? (
                  <div
                    role="group"
                    aria-label={`删除「${item.title}」`}
                    className="space-y-2 rounded-md border border-destructive/40 p-2"
                  >
                    <p className="text-sm leading-5">
                      删除「{item.title}」及其全部消息？删除后无法恢复。
                    </p>
                    <div className="flex gap-2">
                      <Button
                        autoFocus
                        size="sm"
                        variant="outline"
                        onClick={() => keepSession(item.id)}
                      >
                        保留
                      </Button>
                      <Button
                        size="sm"
                        variant="destructive"
                        aria-disabled={busy}
                        onClick={() => confirmDelete(item.id)}
                      >
                        删除
                      </Button>
                    </div>
                  </div>
                ) : (
                  <div
                    className={`group flex items-center gap-1 rounded-md pr-1 ${
                      item.id === selectedId
                        ? "bg-secondary"
                        : "hover:bg-accent"
                    }`}
                  >
                    <button
                      type="button"
                      aria-current={item.id === selectedId ? "true" : undefined}
                      className="min-w-0 flex-1 rounded-md px-2 py-2 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
                      onClick={() => setSelectedId(item.id)}
                    >
                      <span className="block truncate text-sm">
                        {item.title}
                      </span>
                      <span className="block truncate text-xs text-muted-foreground">
                        {time(item.updatedAt)}
                      </span>
                    </button>
                    <Button
                      size="icon-sm"
                      variant="ghost"
                      aria-label={`重命名「${item.title}」`}
                      data-focus-key={`rename-${item.id}`}
                      onClick={() =>
                        setRenaming({ id: item.id, title: item.title })
                      }
                    >
                      <Pencil aria-hidden="true" />
                    </Button>
                    <Button
                      size="icon-sm"
                      variant="ghost"
                      aria-label={`删除「${item.title}」`}
                      data-focus-key={`delete-${item.id}`}
                      disabled={pending?.sessionId === item.id}
                      onClick={() => setDeleting(item.id)}
                    >
                      <Trash2 aria-hidden="true" />
                    </Button>
                  </div>
                )}
              </li>
            ))}
          </ul>
        </div>
      </Card>

      <Card
        className="h-[max(28rem,calc(100vh-17rem))] shadow-none"
        style={{ "--card-spacing": "0px" } as CSSProperties}
      >
        {!session ? (
          <div className="flex flex-1 flex-col items-center justify-center gap-3 p-6 text-center">
            <Bot className="size-8 text-muted-foreground" aria-hidden="true" />
            <p className="max-w-sm text-sm leading-6 text-muted-foreground">
              新建一个对话，就可以向模型提问、改写邮件或解释术语。只会发送你在这里输入的内容和本会话的历史。
            </p>
            {actionError && (
              <p role="alert" className="text-sm text-destructive">
                {actionError}
              </p>
            )}
          </div>
        ) : (
          <>
            <div className="flex flex-wrap items-center gap-2 border-b p-3">
              <h2 className="min-w-0 flex-1 basis-40 truncate font-medium">
                {session.title}
              </h2>
              <SelectField
                aria-label="模型服务"
                className="w-auto min-w-36 flex-none"
                value={session.provider}
                disabled={busy || running}
                options={providers.map((provider) => ({
                  value: provider,
                  label: usable.includes(provider)
                    ? providerLabels[provider]
                    : `${providerLabels[provider]}（未配置）`,
                  disabled: !usable.includes(provider),
                }))}
                onValueChange={(value) =>
                  value && void changeProvider(value as AiProvider)
                }
              />
              <SelectField
                aria-label="模型"
                className="w-auto min-w-44 flex-none basis-48"
                value={session.model}
                disabled={busy || running}
                options={modelOptions.map((m) => ({
                  value: m.id,
                  label: m.label,
                }))}
                onValueChange={(value) =>
                  value &&
                  value !== session.model &&
                  void changeModel({ provider: session.provider, model: value })
                }
              />
              {modelList?.kind === "loading" && (
                <span role="status" className="text-xs text-muted-foreground">
                  正在获取模型列表…
                </span>
              )}
              {modelList?.kind === "error" && (
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => void loadModels(session.provider)}
                >
                  <RefreshCw aria-hidden="true" />
                  重新获取模型列表
                </Button>
              )}
            </div>
            {modelList?.kind === "error" && (
              <p role="alert" className="px-3 pt-2 text-xs text-destructive">
                获取模型列表失败：{modelList.message}
              </p>
            )}

            <div
              ref={logRef}
              role="log"
              aria-label="对话消息"
              aria-busy={running}
              className="min-h-0 flex-1 space-y-4 overflow-y-auto p-4 dark:scheme-dark"
            >
              {messages.kind === "loading" && (
                <p role="status" className="text-sm text-muted-foreground">
                  正在读取消息…
                </p>
              )}
              {messages.kind === "error" && (
                <div className="space-y-2">
                  <p role="alert" className="text-sm text-destructive">
                    读取消息失败：{messages.message}
                  </p>
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => void refreshMessages(session.id)}
                  >
                    重试
                  </Button>
                </div>
              )}
              {messages.kind === "ready" &&
                list.length === 0 &&
                !shownPending && (
                  <p className="text-sm leading-6 text-muted-foreground">
                    在下方输入第一条消息。对话记录只保存在本机，不会同步。
                  </p>
                )}
              {list.map((message) => (
                <MessageItem
                  key={message.id}
                  message={message}
                  copied={copied === message.id}
                  onCopy={() => void copy(message)}
                  onRegenerate={
                    message === last && message.role === "assistant" && !running
                      ? regenerate
                      : undefined
                  }
                />
              ))}
              {shownPending?.user !== null && shownPending && (
                <div className="ml-auto max-w-[85%] rounded-lg bg-secondary px-3 py-2 text-sm leading-6 break-words whitespace-pre-wrap">
                  {shownPending.user}
                </div>
              )}
              {shownPending && (
                <div className="space-y-1">
                  <p className="text-xs text-muted-foreground">
                    {providerLabels[session.provider]} · {session.model}
                  </p>
                  {shownPending.text && (
                    <div className="text-sm leading-6 break-words whitespace-pre-wrap">
                      {shownPending.text}
                    </div>
                  )}
                  <p
                    role="status"
                    className="flex items-center gap-2 text-xs text-muted-foreground"
                  >
                    <LoaderCircle
                      className="size-3.5 animate-spin motion-reduce:animate-none"
                      aria-hidden="true"
                    />
                    正在生成…按 Esc 停止
                  </p>
                </div>
              )}
            </div>

            <div className="space-y-2 border-t p-3">
              {background && !running && (
                <div
                  role="status"
                  className="flex flex-wrap items-center gap-2 rounded-md border px-3 py-2 text-sm"
                >
                  <span className="min-w-0 flex-1">
                    之前的一条回复仍在后台生成，完成后才能发送新消息。
                  </span>
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => void stopBackground()}
                  >
                    <Square aria-hidden="true" />
                    停止
                  </Button>
                </div>
              )}
              {errorMessage && (
                <div
                  role="alert"
                  className="flex flex-wrap items-center gap-2 rounded-md border border-destructive/40 bg-destructive/5 px-3 py-2 text-sm text-destructive"
                >
                  <span className="min-w-0 flex-1">{errorMessage}</span>
                  {sessionError?.retry && last && !running && (
                    <Button size="sm" variant="outline" onClick={regenerate}>
                      <RefreshCw aria-hidden="true" />
                      {last.role === "user" ? "重试" : "重新生成"}
                    </Button>
                  )}
                </div>
              )}
              <div className="flex items-end gap-2">
                <Textarea
                  ref={inputRef}
                  aria-label="消息"
                  rows={2}
                  className="max-h-48 min-h-16 resize-none"
                  placeholder="输入消息，Enter 发送，Shift+Enter 换行"
                  value={draft}
                  onChange={(event) =>
                    setDraftFor(session.id, event.target.value)
                  }
                  onKeyDown={onComposerKey}
                />
                {/* One element for both actions keeps keyboard focus when it switches. */}
                <Button
                  variant={shownPending ? "outline" : "default"}
                  className="h-10"
                  aria-disabled={
                    shownPending
                      ? false
                      : running || background || busy || !draft.trim()
                  }
                  onClick={shownPending ? stop : send}
                >
                  {shownPending ? (
                    <Square aria-hidden="true" />
                  ) : (
                    <Send aria-hidden="true" />
                  )}
                  {shownPending ? "停止" : "发送"}
                </Button>
              </div>
              <p className="text-xs text-muted-foreground">
                只发送你输入的内容和本会话历史，不附带客户、报价等业务数据；发往{" "}
                {providerLabels[session.provider]}。
              </p>
            </div>
          </>
        )}
      </Card>
    </div>
  );
}

function MessageItem({
  message,
  copied,
  onCopy,
  onRegenerate,
}: {
  message: ChatMessage;
  copied: boolean;
  onCopy: () => void;
  onRegenerate?: () => void;
}) {
  if (message.role === "user")
    return (
      <div className="ml-auto max-w-[85%] rounded-lg bg-secondary px-3 py-2 text-sm leading-6 break-words whitespace-pre-wrap">
        {message.content}
      </div>
    );
  return (
    <article className="space-y-1" aria-label="模型回复">
      <div className="text-sm leading-6 break-words whitespace-pre-wrap">
        {message.content}
      </div>
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
        {message.status === "interrupted" && (
          <Badge variant="outline">已中断</Badge>
        )}
        {message.status === "truncated" && (
          <Badge variant="outline">已达输出上限</Badge>
        )}
        <span>
          {message.provider ? providerLabels[message.provider] : "未知服务"} ·{" "}
          {message.model ?? "未知模型"}
        </span>
        <span>{time(message.createdAt)}</span>
        <span>
          输入 {tokens(message.inputTokens)} · 输出{" "}
          {tokens(message.outputTokens)} tokens
        </span>
        <span className="flex gap-1">
          <Button
            size="xs"
            variant="ghost"
            aria-label={copied ? "已复制" : "复制回复"}
            onClick={onCopy}
          >
            {copied ? (
              <Check aria-hidden="true" />
            ) : (
              <Copy aria-hidden="true" />
            )}
            {copied ? "已复制" : "复制"}
          </Button>
          {onRegenerate && (
            <Button size="xs" variant="ghost" onClick={onRegenerate}>
              <RefreshCw aria-hidden="true" />
              重新生成
            </Button>
          )}
        </span>
      </div>
    </article>
  );
}
