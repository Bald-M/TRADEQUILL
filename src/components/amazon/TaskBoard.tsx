import {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import { Plus, RefreshCw } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { Input } from "@/components/ui/input";
import { SelectField, type SelectOption } from "@/components/ui/select";
import {
  useGuardedNavigation,
  useUnsavedChanges,
} from "@/components/ui/unsaved-changes";
import {
  STAGES,
  actOnTask,
  actorLabel,
  createSelectionTask,
  errorText,
  estimateQuota,
  exceptionLabels,
  listBoard,
  sourceLabels,
  stageLabels,
  type BoardCard,
  type QuotaEstimate,
  type Source,
  type Stage,
  type TaskAction,
} from "@/lib/amazon-ops";

const BEFORE_DECISION: readonly Stage[] = [
  "pending",
  "screening",
  "pricing",
  "shortlisted",
  "reporting",
  "reviewing",
];

/** 看板列：状态列之后是异常和已取消。暂停的任务留在原状态列。 */
const COLUMNS = [
  ...STAGES.map(([id, label]) => ({ id: id as string, label })),
  { id: "exception", label: "异常" },
  { id: "cancelled", label: "已取消" },
];

function columnOf(card: BoardCard) {
  if (card.hold === "cancelled" || card.hold === "exception") return card.hold;
  return card.status;
}

const ALL = "";
const NONE = "\u0000none";

interface Filters {
  category: string;
  column: string;
  assignee: string;
  agent: string;
}

const noFilters: Filters = {
  category: ALL,
  column: ALL,
  assignee: ALL,
  agent: ALL,
};

function matches(card: BoardCard, filters: Filters) {
  const field = (value: string | null, filter: string) =>
    filter === ALL || (filter === NONE ? value === null : value === filter);
  return (
    (filters.category === ALL ||
      (card.input.source === "category" &&
        card.input.value === filters.category)) &&
    (filters.column === ALL ||
      (filters.column === "paused"
        ? card.hold === "paused"
        : columnOf(card) === filters.column)) &&
    field(card.assignee, filters.assignee) &&
    field(card.agent, filters.agent)
  );
}

function distinct(values: (string | null)[]) {
  return [...new Set(values.filter((v): v is string => v !== null))].sort(
    (a, b) => a.localeCompare(b, "zh-CN"),
  );
}

export function TaskBoard() {
  const [cards, setCards] = useState<BoardCard[] | null>(null);
  const [loadError, setLoadError] = useState("");
  const [loading, setLoading] = useState(false);
  const [creating, setCreating] = useState(false);
  const [filters, setFilters] = useState<Filters>(noFilters);
  // Filters and refresh can unmount a card's open assign form, so they go through the
  // unsaved-input guard like page changes.
  const guard = useGuardedNavigation();
  const createButton = useRef<HTMLButtonElement>(null);
  const focusCreate = useRef(false);

  useEffect(() => {
    if (!creating && focusCreate.current) {
      focusCreate.current = false;
      createButton.current?.focus();
    }
  });

  const load = useCallback(async () => {
    setLoading(true);
    setLoadError("");
    try {
      setCards(await listBoard());
    } catch (error) {
      setLoadError(errorText(error));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const options = useMemo(() => {
    const list = cards ?? [];
    const named = (values: (string | null)[], none: string): SelectOption[] => [
      { value: ALL, label: "全部" },
      { value: NONE, label: none },
      ...distinct(values).map((value) => ({ value, label: value })),
    ];
    return {
      category: [
        { value: ALL, label: "全部" },
        ...distinct(
          list.map((c) =>
            c.input.source === "category" ? c.input.value : null,
          ),
        ).map((value) => ({ value, label: value })),
      ],
      column: [
        { value: ALL, label: "全部" },
        ...COLUMNS.map(({ id, label }) => ({ value: id, label })),
        { value: "paused", label: "已暂停" },
      ],
      assignee: named(
        list.map((c) => c.assignee),
        "未指派",
      ),
      agent: named(
        list.map((c) => c.agent),
        "未指定",
      ),
    };
  }, [cards]);

  const visible = (cards ?? []).filter((card) => matches(card, filters));
  const filtered = Object.values(filters).some((value) => value !== ALL);

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <p className="max-w-2xl text-sm leading-6 text-muted-foreground">
          选品任务按状态分列。人可以新建、指派、暂停、取消和重跑；状态由 Agent
          和平台推进，留 / 砍 /
          待定由人评审决定。团队实时同步尚未接入，这里只显示本机数据。
        </p>
        <div className="flex gap-2">
          <Button
            variant="outline"
            onClick={() => guard(() => void load())}
            disabled={loading}
          >
            <RefreshCw
              aria-hidden="true"
              className={loading ? "animate-spin" : ""}
            />
            刷新
          </Button>
          {!creating && cards !== null && cards.length > 0 && (
            <Button ref={createButton} onClick={() => setCreating(true)}>
              <Plus aria-hidden="true" />
              新建任务
            </Button>
          )}
        </div>
      </div>

      {creating && (
        <CreateTask
          onClose={() => {
            focusCreate.current = true;
            setCreating(false);
          }}
          onCreated={async () => {
            focusCreate.current = true;
            setCreating(false);
            await load();
          }}
        />
      )}

      {cards === null ? (
        loadError ? (
          <div
            role="alert"
            className="space-y-3 rounded-md border border-destructive/30 bg-destructive/10 p-4 text-sm"
          >
            <p>读取任务看板失败：{loadError}</p>
            <Button variant="outline" onClick={() => void load()}>
              重试
            </Button>
          </div>
        ) : (
          <p role="status" className="text-sm text-muted-foreground">
            正在读取任务看板…
          </p>
        )
      ) : cards.length === 0 ? (
        !creating && (
          <div className="space-y-3 rounded-md border border-dashed p-6 text-sm text-muted-foreground">
            <p>
              还没有选品任务。新建一个类目节点、关键词或竞品 ASIN 任务后，Agent
              才能领取。
            </p>
            <Button onClick={() => setCreating(true)}>
              <Plus aria-hidden="true" />
              新建任务
            </Button>
          </div>
        )
      ) : (
        <>
          {loadError && (
            <p role="alert" className="text-sm text-destructive">
              刷新失败：{loadError.replace(/。$/, "")}。下面是上次读取的内容。
            </p>
          )}
          <div
            role="group"
            aria-label="筛选任务"
            className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4"
          >
            {(
              [
                ["category", "类目"],
                ["column", "状态"],
                ["assignee", "负责人"],
                ["agent", "Agent"],
              ] as const
            ).map(([key, label]) => (
              <FilterSelect
                key={key}
                label={label}
                value={filters[key]}
                options={options[key]}
                onChange={(value) =>
                  guard(() =>
                    setFilters((current) => ({ ...current, [key]: value })),
                  )
                }
              />
            ))}
          </div>
          {visible.length === 0 ? (
            <div className="space-y-3 rounded-md border border-dashed p-6 text-sm text-muted-foreground">
              <p>没有符合筛选条件的任务。</p>
              <Button
                variant="outline"
                onClick={() => guard(() => setFilters(noFilters))}
              >
                清除筛选
              </Button>
            </div>
          ) : (
            <Columns cards={visible} filtered={filtered} onChanged={load} />
          )}
        </>
      )}
    </div>
  );
}

function FilterSelect({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: string;
  options: SelectOption[];
  onChange: (value: string) => void;
}) {
  const id = useId();
  return (
    <div className="space-y-1.5">
      <label id={id} className="text-sm font-medium">
        {label}
      </label>
      <SelectField
        aria-labelledby={id}
        value={value}
        options={options}
        onValueChange={onChange}
      />
    </div>
  );
}

function Columns({
  cards,
  filtered,
  onChanged,
}: {
  cards: BoardCard[];
  filtered: boolean;
  onChanged: () => Promise<void>;
}) {
  const columns = COLUMNS.map((column) => ({
    ...column,
    cards: cards.filter((card) => columnOf(card) === column.id),
  })).filter((column) => !filtered || column.cards.length > 0);
  return (
    <div
      role="region"
      aria-label="任务看板"
      tabIndex={0}
      className="-mx-1 overflow-x-auto px-1 pb-2 dark:scheme-dark focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
    >
      <div className="flex gap-3">
        {columns.map((column) => {
          const headingId = `board-column-${column.id}`;
          return (
            <section
              key={column.id}
              aria-labelledby={headingId}
              className="flex w-64 shrink-0 flex-col gap-2 rounded-lg bg-muted/50 p-2"
            >
              <h2
                id={headingId}
                className="flex items-center justify-between px-1 text-sm font-medium"
              >
                {column.label}
                <span className="text-xs font-normal text-muted-foreground">
                  {column.cards.length}
                </span>
              </h2>
              {column.cards.length === 0 ? (
                <p className="px-1 pb-1 text-xs text-muted-foreground">暂无</p>
              ) : (
                <ul className="space-y-2">
                  {column.cards.map((card) => (
                    <li key={card.id}>
                      {/* Keyed by version so a refresh clears a stale card error. */}
                      <TaskCard
                        key={card.version}
                        card={card}
                        onChanged={onChanged}
                      />
                    </li>
                  ))}
                </ul>
              )}
            </section>
          );
        })}
      </div>
    </div>
  );
}

type Confirming = "cancel" | "rerun" | null;

function TaskCard({
  card,
  onChanged,
}: {
  card: BoardCard;
  onChanged: () => Promise<void>;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [confirming, setConfirming] = useState<Confirming>(null);
  const [assigning, setAssigning] = useState(false);
  const triggers = {
    assign: useRef<HTMLButtonElement>(null),
    cancel: useRef<HTMLButtonElement>(null),
    rerun: useRef<HTMLButtonElement>(null),
  };
  const returnTo = useRef<keyof typeof triggers | null>(null);

  // Closing the inline confirm or assign form gives focus back to the button that opened it.
  useEffect(() => {
    if (confirming || assigning || !returnTo.current) return;
    triggers[returnTo.current].current?.focus();
    returnTo.current = null;
  });

  function close() {
    returnTo.current = assigning ? "assign" : confirming;
    setConfirming(null);
    setAssigning(false);
  }

  const closed = card.status === "dropped" || card.status === "finalized";
  const canRerun =
    BEFORE_DECISION.includes(card.status) &&
    (card.status !== "pending" || card.hold !== null);

  async function run(action: TaskAction) {
    setBusy(true);
    setError("");
    try {
      await actOnTask(card, action);
      setConfirming(null);
      setAssigning(false);
      await onChanged();
      return true;
    } catch (failure) {
      setError(errorText(failure));
      return false;
    } finally {
      setBusy(false);
    }
  }

  const label = `${card.title}（${stageLabels[card.status]}）`;

  return (
    <Card className="gap-0 py-0 shadow-none">
      <CardContent className="space-y-2 p-3 text-sm">
        <div className="space-y-1">
          <p className="text-xs text-muted-foreground">
            {card.input.source === "asin" ? "产品" : "任务"} ·{" "}
            {sourceLabels[card.input.source]}
          </p>
          <h3 className="font-medium break-words">{card.input.value}</h3>
        </div>
        <div className="flex flex-wrap gap-1">
          {card.hold === "paused" && <Badge variant="secondary">已暂停</Badge>}
          {card.hold !== null && card.hold !== "paused" && (
            <Badge variant="outline">原状态：{stageLabels[card.status]}</Badge>
          )}
          {card.exception && (
            <Badge variant="destructive">
              {exceptionLabels[card.exception]}
            </Badge>
          )}
          {card.p2Pending > 0 && (
            <Badge variant="destructive">P2 待判定 {card.p2Pending}</Badge>
          )}
          {card.candidates > 0 && (
            <Badge variant="outline">候选 {card.candidates}</Badge>
          )}
        </div>
        {card.holdNote && (
          <p className="text-xs leading-5 break-words">{card.holdNote}</p>
        )}
        <dl className="grid grid-cols-[auto_1fr] gap-x-2 gap-y-0.5 text-xs text-muted-foreground">
          <dt>负责人</dt>
          <dd className="break-words text-foreground">
            {card.assignee ?? "未指派"}
          </dd>
          <dt>Agent</dt>
          <dd className="break-words text-foreground">
            {card.agent ?? "未指定"}
          </dd>
          <dt>最近更新</dt>
          <dd>
            {actorLabel(card.updatedBy)} · {formatTime(card.updatedAt)}
          </dd>
        </dl>

        {error && (
          <p role="alert" className="text-xs leading-5 text-destructive">
            {error}
          </p>
        )}

        {assigning ? (
          <AssignForm
            card={card}
            busy={busy}
            onCancel={close}
            onSave={(assignee, agent) =>
              run({ action: "assign", assignee, agent })
            }
          />
        ) : confirming ? (
          <div className="space-y-2 rounded-md border p-2">
            <p className="text-xs leading-5">
              {confirming === "cancel"
                ? "取消后 Agent 不再领取这个任务，之后可以重跑。"
                : "重跑会把任务放回「待领取」重新开始，已有证据和计算记录保留。"}
            </p>
            <div className="flex flex-wrap gap-2">
              <Button
                size="sm"
                variant={confirming === "cancel" ? "destructive" : "default"}
                disabled={busy}
                onClick={() => void run({ action: confirming })}
              >
                {confirming === "cancel" ? "确认取消" : "确认重跑"}
              </Button>
              <Button
                size="sm"
                variant="outline"
                autoFocus
                disabled={busy}
                onClick={close}
              >
                保留
              </Button>
            </div>
          </div>
        ) : (
          <div
            className="flex flex-wrap gap-1.5"
            aria-label={`操作：${label}`}
            role="group"
          >
            <Button
              size="sm"
              variant="outline"
              ref={triggers.assign}
              disabled={busy}
              onClick={() => setAssigning(true)}
            >
              指派
            </Button>
            {card.hold === null && !closed && (
              <Button
                size="sm"
                variant="outline"
                disabled={busy}
                onClick={() => void run({ action: "pause" })}
              >
                暂停
              </Button>
            )}
            {card.hold === "paused" && (
              <Button
                size="sm"
                variant="outline"
                disabled={busy}
                onClick={() => void run({ action: "resume" })}
              >
                继续
              </Button>
            )}
            {card.hold === "exception" && (
              <Button
                size="sm"
                disabled={busy}
                onClick={() => void run({ action: "resolveException" })}
              >
                已处理
              </Button>
            )}
            {canRerun && (
              <Button
                size="sm"
                variant="outline"
                ref={triggers.rerun}
                disabled={busy}
                onClick={() => setConfirming("rerun")}
              >
                重跑
              </Button>
            )}
            {BEFORE_DECISION.includes(card.status) &&
              card.hold !== "cancelled" && (
                <Button
                  size="sm"
                  variant="ghost"
                  ref={triggers.cancel}
                  disabled={busy}
                  onClick={() => setConfirming("cancel")}
                >
                  取消任务
                </Button>
              )}
          </div>
        )}
      </CardContent>
    </Card>
  );
}

function formatTime(value: string) {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getMonth() + 1}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function AssignForm({
  card,
  busy,
  onCancel,
  onSave,
}: {
  card: BoardCard;
  busy: boolean;
  onCancel: () => void;
  onSave: (assignee: string | null, agent: string | null) => Promise<boolean>;
}) {
  const id = useId();
  const [assignee, setAssignee] = useState(card.assignee ?? "");
  const [agent, setAgent] = useState(card.agent ?? "");
  const dirty =
    assignee.trim() !== (card.assignee ?? "") ||
    agent.trim() !== (card.agent ?? "");
  const save = () => onSave(assignee.trim() || null, agent.trim() || null);
  useUnsavedChanges({ dirty, busy, save, discard: onCancel });
  return (
    <form
      className="space-y-2 rounded-md border p-2"
      onSubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <div className="space-y-1">
        <label htmlFor={`${id}-assignee`} className="text-xs font-medium">
          负责人
        </label>
        <Input
          id={`${id}-assignee`}
          autoFocus
          value={assignee}
          onChange={(event) => setAssignee(event.target.value)}
          placeholder="留空表示未指派"
        />
      </div>
      <div className="space-y-1">
        <label htmlFor={`${id}-agent`} className="text-xs font-medium">
          指定 Agent
        </label>
        <Input
          id={`${id}-agent`}
          value={agent}
          onChange={(event) => setAgent(event.target.value)}
          placeholder="留空表示任意 Agent 可领取"
        />
      </div>
      <div className="flex gap-2">
        <Button size="sm" type="submit" disabled={busy}>
          保存指派
        </Button>
        <Button
          size="sm"
          type="button"
          variant="outline"
          disabled={busy}
          onClick={onCancel}
        >
          取消
        </Button>
      </div>
    </form>
  );
}

const SOURCES: Source[] = ["category", "keyword", "asin"];

const placeholders: Record<Source, string> = {
  category: "例如 Kitchen & Dining › Kitchen Utensils & Gadgets",
  keyword: "例如 silicone baking mat",
  asin: "例如 B0XXXXXXXX",
};

type EstimateState =
  { kind: "loading" } | { kind: "failed"; message: string } | QuotaEstimate;

function CreateTask({
  onClose,
  onCreated,
}: {
  onClose: () => void;
  onCreated: () => Promise<void>;
}) {
  const id = useId();
  const [source, setSource] = useState<Source>("category");
  const [value, setValue] = useState("");
  const [assignee, setAssignee] = useState("");
  const [agent, setAgent] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [fieldError, setFieldError] = useState("");
  const [estimate, setEstimate] = useState<EstimateState>({ kind: "loading" });

  useEffect(() => {
    let current = true;
    setEstimate({ kind: "loading" });
    estimateQuota(source).then(
      (result) => current && setEstimate(result),
      (failure) =>
        current && setEstimate({ kind: "failed", message: errorText(failure) }),
    );
    return () => {
      current = false;
    };
  }, [source]);

  const dirty =
    value.trim() !== "" || assignee.trim() !== "" || agent.trim() !== "";

  async function save() {
    if (!value.trim()) {
      setFieldError(`请填写${sourceLabels[source]}。`);
      return false;
    }
    setBusy(true);
    setError("");
    setFieldError("");
    try {
      await createSelectionTask({
        input: { source, value: value.trim() },
        assignee: assignee.trim() || null,
        agent: agent.trim() || null,
      });
    } catch (failure) {
      setError(errorText(failure));
      setBusy(false);
      return false;
    }
    setBusy(false);
    await onCreated();
    return true;
  }

  useUnsavedChanges({ dirty, busy, save, discard: onClose });

  return (
    <Card className="shadow-none">
      <CardContent>
        <form
          aria-labelledby={`${id}-title`}
          className="space-y-4"
          onSubmit={(event) => {
            event.preventDefault();
            void save();
          }}
        >
          <h2 id={`${id}-title`} className="text-base font-medium">
            新建选品任务
          </h2>
          <fieldset className="space-y-1.5">
            <legend className="text-sm font-medium">从哪里撒网</legend>
            <div className="flex flex-wrap gap-4 pt-1">
              {SOURCES.map((option) => (
                <label key={option} className="flex items-center gap-2 text-sm">
                  <input
                    type="radio"
                    name={`${id}-source`}
                    value={option}
                    checked={source === option}
                    onChange={() => {
                      setSource(option);
                      setFieldError("");
                    }}
                    className="size-4 accent-primary dark:scheme-dark"
                  />
                  {sourceLabels[option]}
                </label>
              ))}
            </div>
          </fieldset>
          <div className="space-y-1.5">
            <label htmlFor={`${id}-value`} className="text-sm font-medium">
              {sourceLabels[source]}
            </label>
            <Input
              id={`${id}-value`}
              autoFocus
              value={value}
              aria-invalid={fieldError ? true : undefined}
              aria-describedby={fieldError ? `${id}-value-error` : undefined}
              placeholder={placeholders[source]}
              onChange={(event) => setValue(event.target.value)}
            />
            {fieldError && (
              <p id={`${id}-value-error`} className="text-sm text-destructive">
                {fieldError}
              </p>
            )}
          </div>
          <div className="grid gap-4 sm:grid-cols-2">
            <div className="space-y-1.5">
              <label htmlFor={`${id}-assignee`} className="text-sm font-medium">
                负责人（可选）
              </label>
              <Input
                id={`${id}-assignee`}
                value={assignee}
                onChange={(event) => setAssignee(event.target.value)}
              />
            </div>
            <div className="space-y-1.5">
              <label htmlFor={`${id}-agent`} className="text-sm font-medium">
                指定 Agent（可选）
              </label>
              <Input
                id={`${id}-agent`}
                value={agent}
                placeholder="留空表示任意 Agent 可领取"
                onChange={(event) => setAgent(event.target.value)}
              />
            </div>
          </div>
          <div
            role="status"
            className="rounded-md bg-muted/50 p-3 text-sm leading-6"
          >
            <QuotaLine estimate={estimate} />
          </div>
          {error && (
            <p role="alert" className="text-sm text-destructive">
              {error}
            </p>
          )}
          <div className="flex gap-2">
            <Button type="submit" disabled={busy}>
              {busy ? "正在创建…" : "创建任务"}
            </Button>
            <Button
              type="button"
              variant="outline"
              disabled={busy}
              onClick={onClose}
            >
              取消
            </Button>
          </div>
        </form>
      </CardContent>
    </Card>
  );
}

function QuotaLine({ estimate }: { estimate: EstimateState }) {
  switch (estimate.kind) {
    case "loading":
      return <span className="text-muted-foreground">正在预估次数消耗…</span>;
    case "failed":
      return <span>无法读取次数预估：{estimate.message}</span>;
    case "unavailable":
      return (
        <span>
          暂无法预估次数消耗：{estimate.reason}
          。负责人在参数表维护预估值后才会显示。
        </span>
      );
    case "ready":
      return (
        <span>
          预估消耗约 <strong>{estimate.units}</strong> 次卖家精灵调用
          <span className="block text-xs text-muted-foreground">
            来自参数表第 {estimate.paramVersion} 版，{estimate.effectiveFrom}
            起生效；实际消耗以运行记录为准。
          </span>
        </span>
      );
  }
}
