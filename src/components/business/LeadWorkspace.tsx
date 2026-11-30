import { useCallback, useEffect, useRef, useState } from "react";
import { LoaderCircle, Search } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { Input, Textarea } from "@/components/ui/input";
import { SelectField } from "@/components/ui/select";
import { Field, ErrorNotice } from "@/components/catalog/CatalogForms";
import { catalogError } from "@/lib/catalog";
import {
  buyerTypeLabels,
  emptyCriteria,
  formatTime,
  getLeadCountries,
  getLeadSearch,
  listLeadCandidates,
  listLeadSearches,
  markLeadCandidate,
  parseExclusions,
  previewLeadQuery,
  searchLeads,
  setLeadCandidateStatus,
  type BuyerType,
  type CandidateStatus,
  type CustomerMatch,
  type LeadCandidate,
  type LeadCriteria,
  type LeadSearch,
  type LeadSearchSummary,
  type ResultGroup,
} from "@/lib/leads";
import { cancelSearchTest, getSearchStatus } from "@/lib/search";

type Readiness =
  | { kind: "loading" }
  | { kind: "ready" }
  | { kind: "blocked"; message: string };

export function LeadWorkspace() {
  const [readiness, setReadiness] = useState<Readiness>({ kind: "loading" });
  const [countries, setCountries] = useState<[string, string][]>([]);
  const [criteria, setCriteria] = useState<LeadCriteria>(emptyCriteria);
  const [exclusionText, setExclusionText] = useState("");
  const [query, setQuery] = useState("");
  const [queryFor, setQueryFor] = useState<string | null>(null);
  const [running, setRunning] = useState(false);
  const [search, setSearch] = useState<LeadSearch | null>(null);
  const [history, setHistory] = useState<LeadSearchSummary[]>([]);
  const [pool, setPool] = useState<LeadCandidate[] | null>(null);
  const [poolTab, setPoolTab] = useState<CandidateStatus>("saved");
  const [poolFilter, setPoolFilter] = useState("");
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const generation = useRef(0);

  const currentCriteria: LeadCriteria = {
    ...criteria,
    exclusions: parseExclusions(exclusionText),
  };
  const criteriaKey = JSON.stringify(currentCriteria);

  const refreshLists = useCallback(async () => {
    const [nextHistory, nextPool] = await Promise.all([
      listLeadSearches(),
      listLeadCandidates(),
    ]);
    setHistory(nextHistory);
    setPool(nextPool);
  }, []);

  useEffect(() => {
    getSearchStatus().then(
      (status) =>
        setReadiness(
          status.settings.enabled && status.credentialStored
            ? { kind: "ready" }
            : {
                kind: "blocked",
                message:
                  "公开搜索未启用或未保存 Brave Search API Key。请先在「设置」中启用并测试连接。线索池仍可查看。",
              },
        ),
      (failure) =>
        setReadiness({ kind: "blocked", message: catalogError(failure) }),
    );
    getLeadCountries().then(setCountries, () => setCountries([]));
    refreshLists().catch((failure) =>
      setError(`线索读取失败：${catalogError(failure)}`),
    );
  }, [refreshLists]);

  const generate = async () => {
    setError("");
    try {
      setQuery(await previewLeadQuery(currentCriteria));
      setQueryFor(criteriaKey);
    } catch (failure) {
      setError(catalogError(failure));
    }
  };

  const run = async (input = { criteria: currentCriteria, query }) => {
    const request = ++generation.current;
    setRunning(true);
    setError("");
    setMessage("");
    try {
      const next = await searchLeads(input);
      if (request !== generation.current) return;
      setSearch(next);
      refreshLists().catch(() => undefined);
    } catch (failure) {
      // Keep the previous results; a failed or cancelled search adds nothing.
      if (request === generation.current)
        setError(`搜索未完成：${catalogError(failure)}`);
    } finally {
      if (request === generation.current) setRunning(false);
    }
  };

  const cancel = async () => {
    await cancelSearchTest().catch(() => false);
  };

  const openSnapshot = async (id: number) => {
    const request = ++generation.current;
    setError("");
    try {
      const next = await getLeadSearch(id);
      if (request === generation.current) setSearch(next);
    } catch (failure) {
      if (request === generation.current) setError(catalogError(failure));
    }
  };

  const mark = async (group: ResultGroup, status: CandidateStatus) => {
    if (!search) return;
    setError("");
    try {
      const candidate = await markLeadCandidate(
        search.id,
        group.domain,
        status,
      );
      setSearch((current) =>
        current && current.id === search.id
          ? {
              ...current,
              groups: current.groups.map((g) =>
                g.domain === group.domain
                  ? { ...g, pool: { candidateId: candidate.id, status } }
                  : g,
              ),
            }
          : current,
      );
      setMessage(
        status === "saved"
          ? `已将 ${group.domain} 保存到线索池（未创建客户）。`
          : `已忽略 ${group.domain}，可在线索池「已忽略」中恢复。`,
      );
      await refreshLists();
    } catch (failure) {
      setError(catalogError(failure));
    }
  };

  const setStatus = async (
    candidate: LeadCandidate,
    status: CandidateStatus,
  ) => {
    setError("");
    try {
      const next = await setLeadCandidateStatus(candidate.id, status);
      setPool((current) =>
        (current ?? []).map((c) => (c.id === next.id ? next : c)),
      );
    } catch (failure) {
      setError(catalogError(failure));
    }
  };

  const countryOptions = [
    { value: "", label: "不限国家" },
    ...countries.map(([code, name]) => ({
      value: code,
      label: `${name}（${code}）`,
    })),
  ];
  const visiblePool = (pool ?? []).filter(
    (c) =>
      c.status === poolTab &&
      `${c.name} ${c.domain}`
        .toLowerCase()
        .includes(poolFilter.trim().toLowerCase()),
  );

  return (
    <div className="space-y-6">
      <p className="rounded-md border bg-muted/40 p-3 text-sm leading-6">
        这里是<strong>公开获客搜索</strong>：只有你确认的搜索语句会发送到 Brave
        Search（远端服务），不发送客户或业务资料。结果是搜索引擎摘要，应用不读取网站正文，也不会自动建立客户。查找已有客户请用「客户档案」。
      </p>
      {readiness.kind === "blocked" && (
        <p role="status" className="text-sm text-muted-foreground">
          {readiness.message}
        </p>
      )}
      <ErrorNotice message={error} />
      {message && (
        <p role="status" className="text-sm text-muted-foreground">
          {message}
        </p>
      )}

      <Card className="shadow-none">
        <CardContent className="space-y-4 p-4">
          <div className="grid gap-4 lg:grid-cols-2">
            <Field
              id="lead-product"
              label="产品或服务"
              hint="建议用目标市场的语言填写，例如 vacuum flask。"
            >
              <Input
                id="lead-product"
                value={criteria.product}
                onChange={(e) =>
                  setCriteria({ ...criteria, product: e.target.value })
                }
              />
            </Field>
            <div className="space-y-1.5">
              <label id="lead-country" className="text-sm font-medium">
                目标国家
              </label>
              <SelectField
                aria-labelledby="lead-country"
                value={criteria.country}
                options={countryOptions}
                onValueChange={(country) =>
                  setCriteria({ ...criteria, country })
                }
              />
            </div>
            <div className="space-y-1.5">
              <label id="lead-buyer" className="text-sm font-medium">
                买家类型
              </label>
              <SelectField
                aria-labelledby="lead-buyer"
                value={criteria.buyerType}
                options={(Object.keys(buyerTypeLabels) as BuyerType[]).map(
                  (value) => ({
                    value,
                    label: buyerTypeLabels[value],
                  }),
                )}
                onValueChange={(value) =>
                  setCriteria({ ...criteria, buyerType: value as BuyerType })
                }
              />
            </div>
            <Field
              id="lead-exclusions"
              label="排除词"
              hint="用逗号分隔，最多 10 个，例如 amazon, alibaba。"
            >
              <Input
                id="lead-exclusions"
                value={exclusionText}
                onChange={(e) => setExclusionText(e.target.value)}
              />
            </Field>
          </div>
          <Button variant="outline" onClick={() => void generate()}>
            生成搜索语句
          </Button>
          {queryFor !== null && (
            <div className="space-y-2">
              <Field
                id="lead-query"
                label="将发送的搜索语句（可修改）"
                hint="实际发送的就是这里的文字；国家筛选按上方选择。每次最多返回 20 条结果，不自动重试。"
              >
                <Textarea
                  id="lead-query"
                  rows={2}
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                />
              </Field>
              {queryFor !== criteriaKey && (
                <p className="text-xs text-muted-foreground">
                  搜索条件已修改，可重新生成语句；当前语句会按原样发送。
                </p>
              )}
              <div className="flex flex-wrap gap-2">
                <Button
                  disabled={
                    readiness.kind !== "ready" || running || !query.trim()
                  }
                  onClick={() => void run()}
                >
                  {running ? (
                    <LoaderCircle
                      className="animate-spin motion-reduce:animate-none"
                      aria-hidden="true"
                    />
                  ) : (
                    <Search aria-hidden="true" />
                  )}
                  {running ? "正在搜索…" : "搜索公开企业"}
                </Button>
                {running && (
                  <Button variant="outline" onClick={() => void cancel()}>
                    取消搜索
                  </Button>
                )}
              </div>
            </div>
          )}
        </CardContent>
      </Card>

      {search && (
        <section aria-labelledby="lead-results" className="space-y-3">
          <div className="flex flex-wrap items-baseline justify-between gap-2">
            <h3 id="lead-results" className="font-medium">
              搜索结果 · {search.groups.length} 个网站
            </h3>
            <p className="text-xs text-muted-foreground">
              「{search.query}」· 检索于 {formatTime(search.retrievedAt)}
              {search.omittedResults > 0 &&
                ` · 另有 ${search.omittedResults} 条结果不安全或超出上限，未显示`}
            </p>
          </div>
          <Button
            variant="ghost"
            size="sm"
            disabled={readiness.kind !== "ready" || running}
            onClick={() =>
              void run({ criteria: search.criteria, query: search.query })
            }
          >
            用相同语句重新搜索
          </Button>
          {search.groups.length === 0 ? (
            <p className="rounded-md border border-dashed p-6 text-sm text-muted-foreground">
              没有搜索结果。可以换一种产品说法、放宽国家或买家类型后重试。
            </p>
          ) : (
            <ul className="space-y-3">
              {search.groups.map((group) => (
                <li key={group.domain}>
                  <ResultCard
                    group={group}
                    onMark={(status) => void mark(group, status)}
                  />
                </li>
              ))}
            </ul>
          )}
        </section>
      )}

      {history.length > 0 && (
        <section aria-labelledby="lead-history" className="space-y-2">
          <h3 id="lead-history" className="font-medium">
            最近搜索（保留 30 次快照）
          </h3>
          <ul className="flex flex-wrap gap-2">
            {history.map((item) => (
              <li key={item.id}>
                <Button
                  variant={search?.id === item.id ? "secondary" : "outline"}
                  size="sm"
                  onClick={() => void openSnapshot(item.id)}
                >
                  {item.query.slice(0, 40)} · {item.domains} 个网站 ·{" "}
                  {formatTime(item.retrievedAt)}
                </Button>
              </li>
            ))}
          </ul>
        </section>
      )}

      <section aria-labelledby="lead-pool" className="space-y-3">
        <h3 id="lead-pool" className="font-medium">
          线索池
        </h3>
        <div className="flex flex-wrap items-end gap-2">
          {(["saved", "ignored"] as const).map((tab) => (
            <Button
              key={tab}
              variant={poolTab === tab ? "default" : "outline"}
              aria-pressed={poolTab === tab}
              size="sm"
              onClick={() => setPoolTab(tab)}
            >
              {tab === "saved" ? "已保存" : "已忽略"}（
              {(pool ?? []).filter((c) => c.status === tab).length}）
            </Button>
          ))}
          <div className="min-w-48 flex-1">
            <Field id="lead-pool-filter" label="检索线索池">
              <Input
                id="lead-pool-filter"
                value={poolFilter}
                onChange={(e) => setPoolFilter(e.target.value)}
              />
            </Field>
          </div>
        </div>
        {pool === null ? (
          !error && (
            <p role="status" className="text-sm text-muted-foreground">
              正在读取线索池…
            </p>
          )
        ) : visiblePool.length === 0 ? (
          <p className="rounded-md border border-dashed p-6 text-sm text-muted-foreground">
            {poolFilter.trim()
              ? "没有符合检索条件的线索。"
              : poolTab === "saved"
                ? "还没有保存的线索。在搜索结果中选择「保存到线索池」。"
                : "没有已忽略的线索。"}
          </p>
        ) : (
          <ul className="space-y-3">
            {visiblePool.map((candidate) => (
              <li key={candidate.id}>
                <Card className="shadow-none">
                  <CardContent className="space-y-2 p-4 text-sm">
                    <div className="flex flex-wrap items-start justify-between gap-2">
                      <div className="min-w-0">
                        <p className="break-words font-medium">
                          {candidate.name}
                        </p>
                        <p className="break-all text-xs text-muted-foreground">
                          {candidate.domain} · {candidate.evidence.length}{" "}
                          条来源 · 更新于 {formatTime(candidate.updatedAt)}
                        </p>
                      </div>
                      <Button
                        variant="outline"
                        size="sm"
                        onClick={() =>
                          void setStatus(
                            candidate,
                            candidate.status === "saved" ? "ignored" : "saved",
                          )
                        }
                      >
                        {candidate.status === "saved" ? "忽略" : "恢复到已保存"}
                      </Button>
                    </div>
                    <Matches matches={candidate.customerMatches} />
                    {candidate.evidence.slice(0, 3).map((e) => (
                      <div key={e.url} className="border-l-2 pl-3">
                        <p className="break-words">{e.title}</p>
                        <p className="break-all text-xs text-muted-foreground">
                          {e.url}
                        </p>
                        <p className="break-words text-xs leading-5 text-muted-foreground">
                          搜索摘要（未读取网站）：{e.description || "无摘要"}
                        </p>
                        <p className="text-xs text-muted-foreground">
                          「{e.query}」· {formatTime(e.retrievedAt)}
                        </p>
                      </div>
                    ))}
                  </CardContent>
                </Card>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}

function Matches({ matches }: { matches: CustomerMatch[] }) {
  if (matches.length === 0) return null;
  return (
    <div
      role="note"
      className="rounded-md border bg-accent p-2 text-xs leading-5 text-accent-foreground"
    >
      <p className="font-medium">可能是已有客户（不会自动合并）：</p>
      <ul>
        {matches.map((m) => (
          <li key={m.customerId}>
            {m.customerName}——{m.reasons.join("；")}
          </li>
        ))}
      </ul>
    </div>
  );
}

function ResultCard({
  group,
  onMark,
}: {
  group: ResultGroup;
  onMark: (status: CandidateStatus) => void;
}) {
  return (
    <Card className="shadow-none">
      <CardContent className="space-y-2 p-4 text-sm">
        <div className="flex flex-wrap items-start justify-between gap-2">
          <p className="break-all font-medium">{group.domain}</p>
          {group.pool && (
            <Badge variant="outline">
              {group.pool.status === "saved" ? "已在线索池" : "已忽略"}
            </Badge>
          )}
        </div>
        <Matches matches={group.customerMatches} />
        {group.results.map((r) => (
          <div key={r.url} className="border-l-2 pl-3">
            <p className="break-words">{r.title}</p>
            <p className="break-all text-xs text-muted-foreground">{r.url}</p>
            <p className="break-words text-xs leading-5 text-muted-foreground">
              搜索摘要（未读取网站）：{r.description || "无摘要"}
            </p>
          </div>
        ))}
        <div className="flex flex-wrap gap-2">
          {group.pool?.status !== "saved" && (
            <Button size="sm" variant="outline" onClick={() => onMark("saved")}>
              {group.pool?.status === "ignored"
                ? "恢复并保存到线索池"
                : "保存到线索池"}
            </Button>
          )}
          {group.pool?.status !== "ignored" && (
            <Button size="sm" variant="ghost" onClick={() => onMark("ignored")}>
              忽略
            </Button>
          )}
        </div>
      </CardContent>
    </Card>
  );
}
