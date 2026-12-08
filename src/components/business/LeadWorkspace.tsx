import { useCallback, useEffect, useRef, useState } from "react";
import { LoaderCircle, Search } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { Input, Textarea } from "@/components/ui/input";
import { SelectField } from "@/components/ui/select";
import { ModelPreview } from "@/components/catalog/AnswerGeneration";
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
  parseLeadRequest,
  previewLeadQuery,
  searchLeads,
  setLeadCandidateStatus,
  type BuyerType,
  type CandidateStatus,
  type CustomerMatch,
  type LeadCandidate,
  type LeadCriteria,
  type LeadQueryPreview,
  type LeadSearch,
  type LeadSearchSummary,
  type ResultGroup,
  gradeLabels,
  listLeadReviews,
  priorityLabels,
  type Grade,
  type LeadReview,
  type Priority,
} from "@/lib/leads";
import { cancelSearchTest, getSearchStatus } from "@/lib/search";
import {
  useGuardedNavigation,
  useUnsavedChanges,
} from "@/components/ui/unsaved-changes";
import { LeadEvaluation } from "./LeadEvaluation";

type Readiness =
  | { kind: "loading" }
  | { kind: "ready" }
  | { kind: "blocked"; message: string };

export function LeadWorkspace() {
  const guard = useGuardedNavigation();
  const [readiness, setReadiness] = useState<Readiness>({ kind: "loading" });
  const [countries, setCountries] = useState<[string, string][]>([]);
  const [criteria, setCriteria] = useState<LeadCriteria>(emptyCriteria);
  const [exclusionText, setExclusionText] = useState("");
  // Parts of an adopted request that no condition covers.
  const [unresolved, setUnresolved] = useState<string[]>([]);
  const [query, setQuery] = useState("");
  const [queryFor, setQueryFor] = useState<string | null>(null);
  // The conditions the shown query was generated from; these are what a search sends.
  const [queryCriteria, setQueryCriteria] = useState<LeadCriteria | null>(null);
  const [running, setRunning] = useState(false);
  // A search started before this view mounted (e.g. after switching sections).
  const [background, setBackground] = useState(false);
  const [busyDomain, setBusyDomain] = useState<string | null>(null);
  const [search, setSearch] = useState<LeadSearch | null>(null);
  const [history, setHistory] = useState<LeadSearchSummary[]>([]);
  const [pool, setPool] = useState<LeadCandidate[] | null>(null);
  const [poolTab, setPoolTab] = useState<CandidateStatus>("saved");
  const [poolFilter, setPoolFilter] = useState("");
  const [reviews, setReviews] = useState<Map<number, LeadReview>>(new Map());
  const [reviewsLoaded, setReviewsLoaded] = useState(false);
  const [reviewsError, setReviewsError] = useState("");
  const [gradeFilter, setGradeFilter] = useState<
    Grade | "none" | "pending" | ""
  >("");
  const [priorityFilter, setPriorityFilter] = useState<Priority | "">("");
  const [profileProduct, setProfileProduct] = useState("");
  const [profileCountry, setProfileCountry] = useState("");
  const [profileBuyer, setProfileBuyer] = useState<BuyerType | "">("");
  const [expanded, setExpanded] = useState<number | null>(null);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const searchRequest = useRef(0);
  const viewRequest = useRef(0);
  const writing = useRef(false);
  useUnsavedChanges({
    dirty: false,
    busy: busyDomain !== null,
    save: async () => true,
  });

  const currentCriteria: LeadCriteria = {
    ...criteria,
    exclusions: parseExclusions(exclusionText),
  };
  const criteriaKey = JSON.stringify(currentCriteria);

  const listRequest = useRef(0);
  const refreshLists = useCallback(async () => {
    const request = ++listRequest.current;
    const [nextHistory, nextPool, nextReviews] = await Promise.all([
      listLeadSearches(),
      listLeadCandidates(),
      // Evaluations are secondary: a failure must not hide the pool itself.
      listLeadReviews().then(
        (value) => ({ value, error: "" }),
        (failure) => ({ value: null, error: catalogError(failure) }),
      ),
    ]);
    // A slower, older refresh must not replace newer lists or a just-saved evaluation.
    if (request !== listRequest.current) return;
    setHistory(nextHistory);
    setPool(nextPool);
    setReviewsLoaded(nextReviews.value !== null);
    setReviewsError(nextReviews.error);
    if (nextReviews.value)
      setReviews(new Map(nextReviews.value.map((r) => [r.candidateId, r])));
  }, []);

  useEffect(() => {
    getSearchStatus().then(
      (status) => {
        setBackground(status.testRunning);
        setReadiness(
          status.settings.enabled && status.credentialStored
            ? { kind: "ready" }
            : {
                kind: "blocked",
                message:
                  "公开搜索未启用或未保存 Brave Search API Key。请先在「设置」中启用并测试连接。线索池仍可查看。",
              },
        );
      },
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
      setQueryCriteria(currentCriteria);
    } catch (failure) {
      setError(catalogError(failure));
    }
  };

  const run = async (input: { criteria: LeadCriteria; query: string }) => {
    const request = ++searchRequest.current;
    const view = viewRequest.current;
    setRunning(true);
    setError("");
    setMessage("");
    try {
      const next = await searchLeads(input);
      // Show it unless the user opened another search meanwhile; it is in this run's list either way.
      if (view === viewRequest.current) setSearch(next);
    } catch (failure) {
      // Keep the previous results; a failed or cancelled search adds nothing.
      setError(`搜索未完成：${catalogError(failure)}`);
    } finally {
      if (request === searchRequest.current) setRunning(false);
      refreshLists().catch(() => undefined);
    }
  };

  const checkBackground = async () => {
    const status = await getSearchStatus().catch(() => null);
    if (status) setBackground(status.testRunning);
  };

  const cancel = async () => {
    await cancelSearchTest().catch(() => false);
    if (background) await checkBackground();
  };

  const openSnapshot = async (id: number) => {
    const request = ++viewRequest.current;
    setError("");
    try {
      const next = await getLeadSearch(id);
      if (request === viewRequest.current) setSearch(next);
    } catch (failure) {
      if (request === viewRequest.current) setError(catalogError(failure));
    }
  };

  const patchResults = (domain: string, pool: ResultGroup["pool"]) =>
    setSearch((current) =>
      current
        ? {
            ...current,
            groups: current.groups.map((g) =>
              g.domain === domain ? { ...g, pool } : g,
            ),
          }
        : current,
    );

  const mark = async (
    group: ResultGroup,
    status: CandidateStatus,
    name?: string,
  ) => {
    if (!search || writing.current) return;
    writing.current = true;
    setBusyDomain(group.domain);
    setError("");
    try {
      const candidate = await markLeadCandidate(
        search.id,
        group.domain,
        status,
        name,
      );
      patchResults(group.domain, {
        candidateId: candidate.id,
        status,
        name: candidate.name,
      });
      setMessage(
        status === "saved"
          ? `已将 ${group.domain} 保存到线索池（未创建客户）。`
          : `已忽略 ${group.domain}，可在线索池「已忽略」中恢复。`,
      );
    } catch (failure) {
      setError(catalogError(failure));
      return;
    } finally {
      // Keep edits locked until the refreshed status can no longer unmount them.
      await refreshLists().catch((failure) =>
        setError(`线索池刷新失败：${catalogError(failure)}`),
      );
      writing.current = false;
      setBusyDomain(null);
    }
  };

  const setStatus = async (
    candidate: LeadCandidate,
    status: CandidateStatus,
    name?: string,
  ) => {
    if (writing.current) return;
    writing.current = true;
    setBusyDomain(candidate.domain);
    setError("");
    try {
      const next = await setLeadCandidateStatus(candidate.id, status, name);
      if (next.status !== "saved" && expanded === next.id) setExpanded(null);
      setPool((current) =>
        (current ?? []).map((c) => (c.id === next.id ? next : c)),
      );
      patchResults(next.domain, {
        candidateId: next.id,
        status: next.status,
        name: next.name,
      });
    } catch (failure) {
      setError(catalogError(failure));
    } finally {
      writing.current = false;
      setBusyDomain(null);
    }
  };

  const countryOptions = [
    { value: "", label: "不限国家" },
    ...countries.map(([code, name]) => ({
      value: code,
      label: `${name}（${code}）`,
    })),
  ];
  const visiblePool = (pool ?? []).filter((c) => {
    const review = reviews.get(c.id);
    const profile =
      reviewsLoaded && !review?.evaluationError
        ? (review?.evaluation?.profile ?? c.searchProfile)
        : null;
    const assessment = review?.evaluation?.assessment;
    const grade = assessment?.grade;
    const pending =
      Boolean(review?.evaluationError) ||
      Boolean(
        assessment?.findings.some(
          (f) => f.status === "unknown" || f.status === "conflict",
        ),
      );
    // The lead being evaluated stays visible even if the result no longer fits the filter.
    if (c.id === expanded && c.status === poolTab) return true;
    return (
      c.status === poolTab &&
      (reviewsLoaded ||
        !(
          gradeFilter ||
          priorityFilter ||
          profileProduct.trim() ||
          profileCountry ||
          profileBuyer
        )) &&
      `${c.name} ${c.domain}`
        .toLowerCase()
        .includes(poolFilter.trim().toLowerCase()) &&
      (gradeFilter === "" ||
        (gradeFilter === "none"
          ? !grade && !review?.evaluationError
          : gradeFilter === "pending"
            ? pending
            : grade === gradeFilter)) &&
      (priorityFilter === "" ||
        (review?.review?.priority ?? "normal") === priorityFilter) &&
      (!profileProduct.trim() ||
        profile?.product
          .toLowerCase()
          .includes(profileProduct.trim().toLowerCase())) &&
      (profileCountry === "" ||
        profile?.country ===
          (profileCountry === "any" ? "" : profileCountry)) &&
      (profileBuyer === "" || profile?.buyerType === profileBuyer)
    );
  });
  const unreadableReviews = [...reviews.values()].filter(
    (review) => review.evaluationError,
  ).length;
  const filtering = Boolean(
    poolFilter.trim() ||
    gradeFilter ||
    priorityFilter ||
    profileProduct.trim() ||
    profileCountry ||
    profileBuyer,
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
      {background && !running && (
        <div
          role="status"
          className="flex flex-wrap items-center gap-2 text-sm"
        >
          <span>之前发起的一次搜索仍在进行；结束后会出现在最近搜索中。</span>
          <Button variant="outline" size="sm" onClick={() => void cancel()}>
            取消那次搜索
          </Button>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => void checkBackground()}
          >
            刷新状态
          </Button>
        </div>
      )}
      <ErrorNotice message={error} />
      {message && (
        <p role="status" className="text-sm text-muted-foreground">
          {message}
        </p>
      )}

      <LeadRequest
        onEdit={() => setUnresolved([])}
        onAdopt={({ criteria: next, unresolved: rest }) => {
          // Conditions the request does not state keep what the user already chose.
          setCriteria((current) => ({
            ...current,
            product: next.product,
            country: next.country || current.country,
            buyerType:
              next.buyerType === "any" ? current.buyerType : next.buyerType,
          }));
          if (next.exclusions.length)
            setExclusionText(next.exclusions.join(", "));
          setUnresolved(rest);
        }}
      />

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
          {unresolved.length > 0 && (
            <p role="status" className="break-words text-sm">
              描述中未放进条件的内容：{unresolved.join("、")}
              。搜索不会包含这些要求，可自行修改条件或语句。
            </p>
          )}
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
              <p className="text-xs text-muted-foreground">
                国家参数：
                {queryCriteria?.country
                  ? (countries.find(
                      ([code]) => code === queryCriteria.country,
                    )?.[1] ?? queryCriteria.country) +
                    `（${queryCriteria.country}）`
                  : "不限"}
                ，按生成语句时的条件发送。
              </p>
              {queryFor !== criteriaKey && (
                <p className="text-xs text-muted-foreground">
                  搜索条件已修改但未重新生成；搜索仍按上面的语句和国家参数发送。
                </p>
              )}
              <div className="flex flex-wrap gap-2">
                <Button
                  disabled={
                    readiness.kind !== "ready" ||
                    running ||
                    background ||
                    !query.trim() ||
                    !queryCriteria
                  }
                  onClick={() =>
                    queryCriteria &&
                    void run({ criteria: queryCriteria, query })
                  }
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
              {search.excludedResults > 0 &&
                ` · 另有 ${search.excludedResults} 条结果含排除词，已去掉`}
            </p>
          </div>
          <Button
            variant="ghost"
            size="sm"
            disabled={readiness.kind !== "ready" || running || background}
            onClick={() =>
              void run({ criteria: search.criteria, query: search.query })
            }
          >
            用相同语句重新搜索
          </Button>
          <p className="text-xs leading-5 text-muted-foreground">
            搜索结果只在本次运行中临时显示，不写入本地数据库，退出后清空。保存线索只记录你确认的企业名称、网站域名和这次的搜索条件；请打开网页核实后，在「评估与转为客户」里补充来源。
          </p>
          {search.groups.length === 0 ? (
            <p className="rounded-md border border-dashed p-6 text-sm text-muted-foreground">
              没有搜索结果。可以换一种产品说法、放宽国家或买家类型后重试。
            </p>
          ) : (
            <ul className="space-y-3">
              {search.groups.map((group) => (
                <li key={`${search.id}-${group.domain}`}>
                  <ResultCard
                    group={group}
                    busy={busyDomain !== null}
                    onMark={(status, name) => {
                      const action = () => void mark(group, status, name);
                      if (
                        status === "ignored" &&
                        group.pool?.candidateId === expanded
                      )
                        guard(action);
                      else action();
                    }}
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
            本次运行的搜索（最多 30 次，不保存，退出后清空）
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
              onClick={() => {
                if (tab !== poolTab)
                  guard(() => {
                    setExpanded(null);
                    setPoolTab(tab);
                  });
              }}
            >
              {tab === "saved" ? "已保存" : "已忽略"}（
              {(pool ?? []).filter((c) => c.status === tab).length}）
            </Button>
          ))}
          <div className="min-w-36 space-y-1.5">
            <label id="lead-grade-filter" className="text-sm font-medium">
              评估分级
            </label>
            <SelectField
              aria-labelledby="lead-grade-filter"
              value={gradeFilter}
              options={[
                { value: "", label: "全部" },
                ...(Object.keys(gradeLabels) as Grade[]).map((value) => ({
                  value,
                  label: gradeLabels[value],
                })),
                { value: "pending", label: "有待核实项" },
                { value: "none", label: "未评估" },
              ]}
              onValueChange={(value) =>
                setGradeFilter(value as Grade | "none" | "pending" | "")
              }
            />
          </div>
          <div className="min-w-36 space-y-1.5">
            <label id="lead-priority-filter" className="text-sm font-medium">
              人工优先级
            </label>
            <SelectField
              aria-labelledby="lead-priority-filter"
              value={priorityFilter}
              options={[
                { value: "", label: "全部" },
                ...(Object.keys(priorityLabels) as Priority[]).map((value) => ({
                  value,
                  label: priorityLabels[value],
                })),
              ]}
              onValueChange={(value) =>
                setPriorityFilter(value as Priority | "")
              }
            />
          </div>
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
        <div className="grid gap-3 lg:grid-cols-3">
          <Field id="lead-profile-product-filter" label="按目标产品筛选">
            <Input
              id="lead-profile-product-filter"
              value={profileProduct}
              onChange={(e) => setProfileProduct(e.target.value)}
            />
          </Field>
          <div className="space-y-1.5">
            <label
              id="lead-profile-country-filter"
              className="text-sm font-medium"
            >
              按目标国家筛选
            </label>
            <SelectField
              aria-labelledby="lead-profile-country-filter"
              value={profileCountry}
              options={[
                { value: "", label: "全部目标国家" },
                { value: "any", label: "不限国家的画像" },
                ...countries.map(([value, name]) => ({
                  value,
                  label: `${name}（${value}）`,
                })),
              ]}
              onValueChange={setProfileCountry}
            />
          </div>
          <div className="space-y-1.5">
            <label
              id="lead-profile-buyer-filter"
              className="text-sm font-medium"
            >
              按目标买家类型筛选
            </label>
            <SelectField
              aria-labelledby="lead-profile-buyer-filter"
              value={profileBuyer}
              options={[
                { value: "", label: "全部目标买家类型" },
                ...(Object.keys(buyerTypeLabels) as BuyerType[]).map(
                  (value) => ({ value, label: buyerTypeLabels[value] }),
                ),
              ]}
              onValueChange={(value) =>
                setProfileBuyer(value as BuyerType | "")
              }
            />
          </div>
        </div>
        <p className="text-xs leading-5 text-muted-foreground">
          按最近一次已保存评估的画像筛选（包括已过期评估）；未评估时使用保存线索时的搜索目标。两者都没有时不猜测画像，启用目标筛选后不匹配。这是搜索或评估的目标，不代表企业实际产品、所在国家或买家身份。正在编辑的线索保持显示，收起后应用筛选。
        </p>
        {reviewsLoaded && unreadableReviews > 0 && (
          <p role="status" className="text-sm">
            有 {unreadableReviews}{" "}
            条已有评估无法读取，目标条件筛选不会用搜索目标替代。可清除目标筛选或选择「有待核实项」，重新确认画像并评估；原记录和人工复核保留。
          </p>
        )}
        {reviewsError && (
          <div
            role="alert"
            className="space-y-2 rounded-md border border-destructive/30 p-3 text-sm"
          >
            <p>
              评估信息读取失败：{reviewsError}
              。评估状态尚未确认，分级、优先级和目标条件筛选暂不可用；不会改用搜索目标替代已保存的评估。线索仍可查看。
            </p>
            <Button
              size="sm"
              variant="outline"
              onClick={() =>
                void refreshLists().catch((failure) =>
                  setError(catalogError(failure)),
                )
              }
            >
              重试读取线索与评估
            </Button>
          </div>
        )}
        {pool === null ? (
          !error && (
            <p role="status" className="text-sm text-muted-foreground">
              正在读取线索池…
            </p>
          )
        ) : visiblePool.length === 0 ? (
          <p className="rounded-md border border-dashed p-6 text-sm text-muted-foreground">
            {filtering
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
                          {candidate.domain} · {candidate.manualSources.length}{" "}
                          条人工来源 · 更新于 {formatTime(candidate.updatedAt)}
                        </p>
                      </div>
                      {!needsName(candidate) && (
                        <Button
                          variant="outline"
                          size="sm"
                          disabled={busyDomain !== null}
                          onClick={() =>
                            guard(
                              () =>
                                void setStatus(
                                  candidate,
                                  candidate.status === "saved"
                                    ? "ignored"
                                    : "saved",
                                ),
                            )
                          }
                        >
                          {candidate.status === "saved"
                            ? "忽略"
                            : "恢复到已保存"}
                        </Button>
                      )}
                    </div>
                    {needsName(candidate) && (
                      <RestoreWithName
                        candidate={candidate}
                        busy={busyDomain !== null}
                        onRestore={(name) =>
                          guard(() => void setStatus(candidate, "saved", name))
                        }
                      />
                    )}
                    <ReviewSummary review={reviews.get(candidate.id)} />
                    <Matches matches={candidate.customerMatches} />
                    {candidate.status === "saved" && (
                      <Button
                        variant="ghost"
                        size="sm"
                        aria-expanded={expanded === candidate.id}
                        disabled={!reviewsLoaded && expanded !== candidate.id}
                        onClick={() =>
                          guard(() =>
                            setExpanded(
                              expanded === candidate.id ? null : candidate.id,
                            ),
                          )
                        }
                      >
                        {expanded === candidate.id
                          ? "收起评估"
                          : "评估与转为客户"}
                      </Button>
                    )}
                    {expanded === candidate.id &&
                      candidate.status === "saved" && (
                        <LeadEvaluation
                          candidate={candidate}
                          blocked={busyDomain !== null || !reviewsLoaded}
                          review={reviews.get(candidate.id) ?? null}
                          countries={countries}
                          onCandidate={(next) =>
                            setPool(
                              (current) =>
                                current?.map((c) =>
                                  c.id === next.id ? next : c,
                                ) ?? null,
                            )
                          }
                          onChanged={(next) =>
                            setReviews((current) =>
                              new Map(current).set(next.candidateId, next),
                            )
                          }
                        />
                      )}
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

/** An ignored site still named after its domain has no confirmed name yet. */
function needsName(candidate: LeadCandidate) {
  return candidate.status === "ignored" && candidate.name === candidate.domain;
}

function RestoreWithName({
  candidate,
  busy,
  onRestore,
}: {
  candidate: LeadCandidate;
  busy: boolean;
  onRestore: (name: string) => void;
}) {
  const [name, setName] = useState("");
  const id = `lead-restore-name-${candidate.id}`;
  return (
    <div className="flex flex-wrap items-end gap-2">
      <Field
        id={id}
        label="企业名称（恢复前确认）"
        hint="忽略时以域名作为名称，恢复到已保存前请填写核实后的企业名称。"
      >
        <Input
          id={id}
          value={name}
          maxLength={120}
          onChange={(e) => setName(e.target.value)}
        />
      </Field>
      <Button
        variant="outline"
        size="sm"
        disabled={busy || !name.trim()}
        onClick={() => onRestore(name)}
      >
        恢复到已保存
      </Button>
    </div>
  );
}

function ResultCard({
  group,
  busy,
  onMark,
}: {
  group: ResultGroup;
  busy: boolean;
  onMark: (status: CandidateStatus, name?: string) => void;
}) {
  // A lead needs a name the user confirms before it is saved: a new site, or one
  // ignored earlier (named after its domain). It starts from the first result title.
  const [name, setName] = useState(group.suggestedName);
  const isNew =
    !group.directory &&
    (!group.pool ||
      (group.pool.status === "ignored" && group.pool.name === group.domain));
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
        {group.directory && (
          <p className="text-xs text-muted-foreground">
            平台或目录网站：可能列出多家企业，不能作为单个企业保存。请从具体企业官网的结果保存。
          </p>
        )}
        {group.results.map((r, index) => (
          <div key={index} className="border-l-2 pl-3">
            <p className="break-words">{r.title}</p>
            <p className="break-all text-xs text-muted-foreground">{r.url}</p>
            <p className="break-words text-xs leading-5 text-muted-foreground">
              搜索摘要（未读取网站）：{r.description || "无摘要"}
            </p>
          </div>
        ))}
        {isNew && (
          <Field
            id={`lead-name-${group.domain}`}
            label="企业名称（保存前确认）"
            hint="默认取第一条结果的标题，请改成核实后的企业名称。只保存名称、域名和搜索条件，不保存搜索结果。"
          >
            <Input
              id={`lead-name-${group.domain}`}
              value={name}
              maxLength={120}
              onChange={(e) => setName(e.target.value)}
            />
          </Field>
        )}
        <div className="flex flex-wrap gap-2">
          {!group.directory && group.pool?.status !== "saved" && (
            <Button
              size="sm"
              variant="outline"
              disabled={busy || (isNew && !name.trim())}
              onClick={() => onMark("saved", isNew ? name : undefined)}
            >
              {group.pool?.status === "ignored"
                ? "恢复并保存到线索池"
                : "保存到线索池"}
            </Button>
          )}
          {!group.directory && group.pool?.status !== "ignored" && (
            <Button
              size="sm"
              variant="ghost"
              disabled={busy}
              onClick={() => onMark("ignored")}
            >
              忽略
            </Button>
          )}
        </div>
      </CardContent>
    </Card>
  );
}

/** Rule grade and the human decision, shown side by side and never merged. */
function ReviewSummary({ review }: { review: LeadReview | undefined }) {
  if (!review) return null;
  const assessment = review.evaluation?.assessment;
  return (
    <p className="flex flex-wrap gap-2 text-xs">
      {review.evaluationError && (
        <span role="status">{review.evaluationError}</span>
      )}
      {assessment && (
        <Badge variant="outline">
          规则：{gradeLabels[assessment.grade]} · 匹配 {assessment.matchScore} ·
          证据 {assessment.evidenceScore}
          {review.evaluation?.stale ? " · 已过期" : ""}
        </Badge>
      )}
      {review.review && review.review.priority !== "normal" && (
        <Badge variant="outline">
          人工：{priorityLabels[review.review.priority]}
        </Badge>
      )}
      {review.link && <Badge variant="secondary">已转为客户</Badge>}
    </p>
  );
}

const noCatalogVersion = {};
const ignoreBusy = () => undefined;

/** Optional: let the model read the search conditions out of a plain-language request. */
function LeadRequest({
  onEdit,
  onAdopt,
}: {
  onEdit: () => void;
  onAdopt: (preview: LeadQueryPreview) => void;
}) {
  const [request, setRequest] = useState("");
  return (
    <details className="rounded-md border p-3">
      <summary className="cursor-pointer text-sm font-medium">
        用一句话描述要找的客户（可选，由模型整理条件）
      </summary>
      <div className="mt-3 space-y-3">
        <Field
          id="lead-request"
          label="需求描述"
          hint={`${[...request].length}/500 字符。请勿写入客户资料；产品和排除词会原样取用，不翻译，请用目标市场的语言写。`}
        >
          <Textarea
            id="lead-request"
            rows={3}
            value={request}
            onChange={(e) => {
              setRequest(e.target.value);
              onEdit();
            }}
          />
        </Field>
        <ModelPreview
          // Changing the request cancels a running reading and drops its preview.
          contextKey={request}
          catalogVersion={noCatalogVersion}
          disabled={false}
          canReview={request.trim() !== "" && [...request].length <= 500}
          intro="可选：让已配置的模型把上面的描述整理成搜索条件。只发送这段描述和可选国家列表，不发送客户、线索或其他业务资料，不发起搜索。模型不写搜索语句，语句仍由平台按条件生成并先给你看。"
          scope={
            <p className="whitespace-pre-wrap break-words">
              将发送描述：{request.trim()}
            </p>
          }
          limits="最多 500 字符描述、8192 输出 token（含推理模型的推理部分）、90 秒，不自动重试。产品和排除词须是你原话中的文字；国家和买家类型须在可选范围内并指明依据的原话，否则整个结果被拒绝。平台不能判断原话是否被理解正确，请逐项核对。"
          sendLabel="发送描述并整理条件"
          kept="表单未更改"
          target="搜索条件"
          adoptLabel="填入搜索条件"
          adoptedMessage="已填入下方搜索条件，未从原话确定的保留原有选择，可继续修改。尚未生成语句或发起搜索。"
          successMessage="已核对产品、排除词和依据都来自你的原话。请检查国家、买家类型和未能放进条件的内容。"
          request={(expectedSettings) =>
            parseLeadRequest({ request, expectedSettings })
          }
          onBusy={ignoreBusy}
          onAdopt={onAdopt}
        />
      </div>
    </details>
  );
}
