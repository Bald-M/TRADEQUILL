import { useEffect, useRef, useState } from "react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input, Textarea } from "@/components/ui/input";
import { DateTimeField } from "@/components/ui/date-time-field";
import { SelectField } from "@/components/ui/select";
import { ErrorNotice, Field } from "@/components/catalog/CatalogForms";
import { ModelPreview } from "@/components/catalog/AnswerGeneration";
import { useUnsavedChanges } from "@/components/ui/unsaved-changes";
import { catalogError } from "@/lib/catalog";
import {
  addLeadSource,
  buyerTypeLabels,
  convertLead,
  evaluateLead,
  formatTime,
  clearLeadBrief,
  deleteLeadSource,
  generateLeadBrief,
  getLeadDefaultProfile,
  getLeadRules,
  gradeLabels,
  previewLeadConversion,
  priorityLabels,
  saveLeadBrief,
  saveLeadReview,
  statusLabels,
  type BuyerType,
  type ConversionPreview,
  type CustomerDraft,
  type LeadCandidate,
  type LeadCriteria,
  type LeadBriefPreview,
  type LeadReview,
  type LeadSourceChange,
  type LeadSourceInput,
  type Priority,
  type RuleSet,
} from "@/lib/leads";

/** Evaluation, human review and customer conversion for one saved lead. */
export function LeadEvaluation({
  candidate,
  blocked = false,
  review,
  countries,
  onCandidate,
  onChanged,
}: {
  candidate: LeadCandidate;
  blocked?: boolean;
  review: LeadReview | null;
  countries: [string, string][];
  onCandidate: (candidate: LeadCandidate) => void;
  onChanged: (review: LeadReview) => void;
}) {
  const [profile, setProfile] = useState<LeadCriteria | null>(
    review?.evaluation?.profile ??
      (review?.evaluationError
        ? { product: "", country: "", buyerType: "any", exclusions: [] }
        : null),
  );
  const [rules, setRules] = useState<RuleSet | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [priority, setPriority] = useState<Priority>(
    review?.review?.priority ?? "normal",
  );
  const [reason, setReason] = useState(review?.review?.reason ?? "");
  const [note, setNote] = useState(review?.review?.note ?? "");
  const [modelBusy, setModelBusy] = useState(false);
  const [preview, setPreview] = useState<ConversionPreview | null>(null);
  const [draft, setDraft] = useState<CustomerDraft | null>(null);
  const request = useRef(0);

  useEffect(() => {
    if (profile) return;
    getLeadDefaultProfile(candidate.id).then(
      (found) =>
        setProfile(
          found ?? {
            product: "",
            country: "",
            buyerType: "any",
            exclusions: [],
          },
        ),
      () =>
        setProfile({
          product: "",
          country: "",
          buyerType: "any",
          exclusions: [],
        }),
    );
  }, [candidate.id, profile]);

  const evaluation = review?.evaluation ?? null;
  const assessment = evaluation?.assessment ?? null;
  const link = review?.link ?? preview?.link ?? null;

  const act = async (label: string, work: () => Promise<LeadReview>) => {
    const current = ++request.current;
    setBusy(true);
    setError("");
    setMessage("");
    try {
      const next = await work();
      if (current !== request.current) return false;
      onChanged(next);
      setMessage(label);
      return true;
    } catch (failure) {
      if (current === request.current) setError(catalogError(failure));
    } finally {
      if (current === request.current) setBusy(false);
    }
    return false;
  };

  const openPreview = async () => {
    const current = ++request.current;
    setBusy(true);
    setError("");
    try {
      const next = await previewLeadConversion(candidate.id);
      if (current !== request.current) return;
      setPreview(next);
      setDraft(next.draft);
    } catch (failure) {
      if (current === request.current) setError(catalogError(failure));
    } finally {
      if (current === request.current) setBusy(false);
    }
  };

  const savedReview = review?.review;
  const resetReview = () => {
    setPriority(savedReview?.priority ?? "normal");
    setReason(savedReview?.reason ?? "");
    setNote(savedReview?.note ?? "");
  };
  const saveReview = () =>
    act("人工复核已保存。", async () => {
      const next = await saveLeadReview(candidate.id, {
        priority,
        reason,
        note,
      });
      setPriority(next.review?.priority ?? "normal");
      setReason(next.review?.reason ?? "");
      setNote(next.review?.note ?? "");
      return next;
    });
  useUnsavedChanges({
    dirty:
      priority !== (savedReview?.priority ?? "normal") ||
      reason !== (savedReview?.reason ?? "") ||
      note !== (savedReview?.note ?? ""),
    busy: busy || modelBusy,
    save: saveReview,
    discard: resetReview,
  });
  useUnsavedChanges({
    dirty:
      !link &&
      draft !== null &&
      preview !== null &&
      JSON.stringify(draft) !== JSON.stringify(preview.draft),
    busy,
    // Customer creation always requires its own explicit confirmation, even on navigation.
    save: async () => {
      setError("请先核对转客户预览并点击「确认创建客户」，或选择放弃并离开。");
      return false;
    },
    discard: () => setDraft(preview?.draft ?? null),
  });

  const profileChanged =
    profile !== null &&
    evaluation !== null &&
    (profile.product.trim() !== evaluation.profile.product ||
      profile.country !== evaluation.profile.country ||
      profile.buyerType !== evaluation.profile.buyerType);

  return (
    <fieldset
      disabled={blocked}
      className="min-w-0 space-y-4 rounded-md border bg-muted/30 p-3 text-sm"
    >
      <ErrorNotice message={error} />
      <ErrorNotice message={review?.evaluationError ?? ""} />
      {message && (
        <p role="status" className="text-muted-foreground">
          {message}
        </p>
      )}

      <fieldset
        disabled={busy || modelBusy}
        aria-label="目标客户画像"
        className="space-y-3"
      >
        <p className="font-medium">目标客户画像</p>
        {profile ? (
          <div className="grid gap-3 lg:grid-cols-3">
            <Field id={`eval-${candidate.id}-product`} label="产品或服务">
              <Input
                id={`eval-${candidate.id}-product`}
                value={profile.product}
                onChange={(e) =>
                  setProfile({ ...profile, product: e.target.value })
                }
              />
            </Field>
            <div className="space-y-1.5">
              <label
                id={`eval-${candidate.id}-country`}
                className="text-sm font-medium"
              >
                目标国家
              </label>
              <SelectField
                aria-labelledby={`eval-${candidate.id}-country`}
                value={profile.country}
                options={[
                  { value: "", label: "不限国家" },
                  ...countries.map(([code, name]) => ({
                    value: code,
                    label: `${name}（${code}）`,
                  })),
                ]}
                onValueChange={(country) => setProfile({ ...profile, country })}
              />
            </div>
            <div className="space-y-1.5">
              <label
                id={`eval-${candidate.id}-buyer`}
                className="text-sm font-medium"
              >
                买家类型
              </label>
              <SelectField
                aria-labelledby={`eval-${candidate.id}-buyer`}
                value={profile.buyerType}
                options={(Object.keys(buyerTypeLabels) as BuyerType[]).map(
                  (value) => ({
                    value,
                    label: buyerTypeLabels[value],
                  }),
                )}
                onValueChange={(value) =>
                  setProfile({ ...profile, buyerType: value as BuyerType })
                }
              />
            </div>
          </div>
        ) : (
          <p role="status" className="text-muted-foreground">
            正在读取默认画像…
          </p>
        )}
        <div className="flex flex-wrap gap-2">
          <Button
            size="sm"
            disabled={busy || !profile?.product.trim()}
            onClick={() =>
              profile &&
              void act("已按规则评估；人工优先级和备注不受影响。", () =>
                evaluateLead(candidate.id, profile),
              )
            }
          >
            {assessment ? "重新评估" : "按规则评估"}
          </Button>
          <Button
            size="sm"
            variant="ghost"
            onClick={() =>
              rules
                ? setRules(null)
                : void getLeadRules().then(setRules, (f) =>
                    setError(catalogError(f)),
                  )
            }
          >
            {rules ? "收起评估规则" : "查看评估规则"}
          </Button>
        </div>
        {rules && (
          <div className="space-y-1 text-xs leading-5 text-muted-foreground">
            <p>规则版本：{rules.version}</p>
            <p>
              权重：
              {rules.weights
                .map(([, label, weight]) => `${label} ${weight}`)
                .join("，")}
            </p>
            <p>分级：{rules.thresholds.join("；")}</p>
            <p>缺失项：{rules.missing}</p>
            <p>评估只看企业业务匹配，不是成交概率，也不是信用评分。</p>
          </div>
        )}
      </fieldset>

      <ManualSources
        candidate={candidate}
        busy={busy || modelBusy}
        change={(label, work) =>
          act(label, async () => {
            const next = await work();
            onCandidate(next.candidate);
            return next.review;
          })
        }
      />

      {assessment && evaluation && (
        <section aria-label="评估结果" className="space-y-2">
          <div className="flex flex-wrap items-center gap-2">
            <Badge>{gradeLabels[assessment.grade]}</Badge>
            <span>
              商业匹配度{" "}
              {assessment.grade === "needs-verification"
                ? "—（证据不足，无法判断）"
                : `${assessment.matchScore}/100`}
            </span>
            <span>证据充分度 {assessment.evidenceScore}/100</span>
            <span className="text-xs text-muted-foreground">
              {assessment.ruleVersion} · 评估于{" "}
              {formatTime(evaluation.evaluatedAt)}
            </span>
          </div>
          {evaluation.stale && (
            <p role="status" className="text-xs">
              评估已过期：证据或规则在评估后有变化，请重新评估。
            </p>
          )}
          {profileChanged && (
            <p role="status" className="text-xs">
              画像已修改，下面仍是按原画像得出的结果，请重新评估。
            </p>
          )}
          <ul className="space-y-2">
            {assessment.findings.map((f) => (
              <li key={f.dimension} className="border-l-2 pl-3">
                <p>
                  <span className="font-medium">{f.label}</span>（权重{" "}
                  {f.weight}）：
                  {statusLabels[f.status]}——{f.explanation}
                </p>
                {f.citations.map((c, index) => (
                  <p
                    key={index}
                    className="break-words text-xs text-muted-foreground"
                  >
                    {c.manual ? "人工补充来源" : "来源"}：{c.title}｜
                    <span className="break-all">{c.url || "无网址"}</span>｜
                    {formatTime(c.retrievedAt)}｜摘录：{c.excerpt}
                  </p>
                ))}
              </li>
            ))}
          </ul>
          {assessment.conflicts.length > 0 && (
            <div>
              <p className="font-medium">矛盾（未自动取舍）：</p>
              <ul className="list-disc pl-5">
                {assessment.conflicts.map((c) => (
                  <li key={c}>{c}</li>
                ))}
              </ul>
            </div>
          )}
          {assessment.nextSteps.length > 0 && (
            <div>
              <p className="font-medium">下一步核实建议：</p>
              <ul className="list-disc pl-5">
                {assessment.nextSteps.map((s) => (
                  <li key={s}>{s}</li>
                ))}
              </ul>
            </div>
          )}
        </section>
      )}

      <fieldset
        disabled={busy || modelBusy}
        aria-label="人工复核"
        className="space-y-2"
      >
        <p className="font-medium">人工复核（与规则结果分开保存）</p>
        <div className="grid gap-3 lg:grid-cols-2">
          <div className="space-y-1.5">
            <label
              id={`review-${candidate.id}-priority`}
              className="text-sm font-medium"
            >
              人工优先级
            </label>
            <SelectField
              aria-labelledby={`review-${candidate.id}-priority`}
              value={priority}
              options={(Object.keys(priorityLabels) as Priority[]).map(
                (value) => ({
                  value,
                  label: priorityLabels[value],
                }),
              )}
              onValueChange={(value) => setPriority(value as Priority)}
            />
          </div>
          <Field
            id={`review-${candidate.id}-reason`}
            label="调整理由"
            hint="优先级不是「正常」时必填。"
          >
            <Input
              id={`review-${candidate.id}-reason`}
              value={reason}
              onChange={(e) => setReason(e.target.value)}
            />
          </Field>
        </div>
        <Field id={`review-${candidate.id}-note`} label="人工备注">
          <Textarea
            id={`review-${candidate.id}-note`}
            rows={2}
            value={note}
            onChange={(e) => setNote(e.target.value)}
          />
        </Field>
        <Button
          size="sm"
          variant="outline"
          disabled={busy || modelBusy}
          onClick={() => void saveReview()}
        >
          保存人工复核
        </Button>
      </fieldset>

      {review?.evaluation && (
        <LeadBrief
          candidateId={candidate.id}
          sourceCount={candidate.manualSources.length}
          review={review}
          busy={busy}
          modelBusy={modelBusy}
          onBusy={setModelBusy}
          act={act}
        />
      )}

      <fieldset
        disabled={busy || modelBusy}
        aria-label="转为客户"
        className="space-y-2"
      >
        <p className="font-medium">转为客户</p>
        {link ? (
          <p role="status">
            已{link.mode === "created" ? "创建" : "关联"}客户：
            {link.customerName}（{formatTime(link.linkedAt)}
            ）。线索与客户的关联已保存。
          </p>
        ) : !preview || !draft ? (
          <Button
            size="sm"
            variant="outline"
            disabled={busy}
            onClick={() => void openPreview()}
          >
            预览转为客户
          </Button>
        ) : (
          <div className="space-y-3">
            <p className="text-xs leading-5 text-muted-foreground">
              只会写入下面这些字段；不会创建询盘、改跟进阶段或发送消息。没有真实联系人时姓名保留「联系人未知」，可改为真实姓名。
            </p>
            {preview.duplicates.length > 0 && (
              <div
                role="note"
                className="space-y-1 rounded-md border bg-accent p-2 text-xs"
              >
                <p className="font-medium">可能已是客户，可直接关联：</p>
                {preview.duplicates.map((d) => (
                  <div
                    key={d.customerId}
                    className="flex flex-wrap items-center gap-2"
                  >
                    <span>
                      {d.customerName}——{d.reasons.join("；")}
                    </span>
                    <Button
                      size="sm"
                      variant="outline"
                      disabled={busy}
                      onClick={() =>
                        void act("已关联已有客户，客户资料未改动。", () =>
                          convertLead(candidate.id, {
                            mode: "link",
                            customerId: d.customerId,
                          }),
                        )
                      }
                    >
                      关联此客户
                    </Button>
                  </div>
                ))}
              </div>
            )}
            <div className="grid gap-3 lg:grid-cols-2">
              {(
                [
                  ["name", "客户姓名"],
                  ["company", "公司名称"],
                  ["country", "国家或地区"],
                  ["email", "电子邮箱"],
                  ["phone", "联系电话"],
                  ["source", "客户来源"],
                ] as const
              ).map(([key, label]) => (
                <Field
                  key={key}
                  id={`convert-${candidate.id}-${key}`}
                  label={label}
                >
                  <Input
                    id={`convert-${candidate.id}-${key}`}
                    value={draft[key]}
                    onChange={(e) =>
                      setDraft({ ...draft, [key]: e.target.value })
                    }
                  />
                </Field>
              ))}
            </div>
            <Field id={`convert-${candidate.id}-notes`} label="客户备注">
              <Textarea
                id={`convert-${candidate.id}-notes`}
                rows={2}
                value={draft.notes}
                onChange={(e) => setDraft({ ...draft, notes: e.target.value })}
              />
            </Field>
            <Button
              size="sm"
              disabled={busy}
              onClick={() =>
                void act("已创建客户并保留与线索的关联。", () =>
                  convertLead(candidate.id, {
                    mode: "create",
                    customer: draft,
                  }),
                )
              }
            >
              确认创建客户
            </Button>
          </div>
        )}
      </fieldset>
    </fieldset>
  );
}

const emptySource: LeadSourceInput = {
  title: "",
  url: "",
  excerpt: "",
  observedOn: "",
};

/** Sources the user found elsewhere; the rules read them, models never do. */
function ManualSources({
  candidate,
  busy,
  change,
}: {
  candidate: LeadCandidate;
  busy: boolean;
  change: (
    label: string,
    work: () => Promise<LeadSourceChange>,
  ) => Promise<boolean>;
}) {
  const [draft, setDraft] = useState(emptySource);
  const [deleting, setDeleting] = useState("");
  const [kept, setKept] = useState("");
  const [saving, setSaving] = useState(false);
  const summary = useRef<HTMLElement>(null);
  const id = `source-${candidate.id}`;

  const save = async () => {
    let saved = false;
    setSaving(true);
    await change("补充来源已保存，请重新评估。", async () => {
      const next = await addLeadSource(candidate.id, draft);
      saved = true;
      // Keep anything typed while the save was running.
      setDraft((current) => (current === draft ? emptySource : current));
      summary.current?.focus();
      return next;
    });
    setSaving(false);
    return saved;
  };
  useUnsavedChanges({
    dirty: JSON.stringify(draft) !== JSON.stringify(emptySource),
    busy: saving,
    save,
  });
  return (
    <section aria-label="人工补充来源" className="space-y-2">
      <p className="font-medium">人工补充来源</p>
      <p className="text-xs leading-5 text-muted-foreground">
        搜索结果不保存，线索的证据只来自这里：补充你打开网页或其他资料核实到的内容（官网、展会名录、名片等），参与规则评估并标明出处。规则按整词匹配，摘录请照抄原文；来自企业官网域名的来源才算「可核验」。平台不打开网址；生成模型核实要点时会发送这些来源。
      </p>
      {candidate.manualSources.map((s) => {
        const key = JSON.stringify(s);
        return (
          <div key={key} className="space-y-1 border-l-2 pl-3">
            <p className="break-words">{s.title}</p>
            <p className="break-all text-xs text-muted-foreground">
              {s.url || "无网址"} · {s.retrievedAt}
            </p>
            <p className="whitespace-pre-wrap break-words text-xs leading-5 text-muted-foreground">
              摘录：{s.description}
            </p>
            {deleting === key ? (
              <div className="flex flex-wrap gap-2">
                <Button
                  size="sm"
                  variant="destructive"
                  disabled={busy}
                  onClick={() =>
                    void change("补充来源已删除。", async () => {
                      const next = await deleteLeadSource(candidate.id, s);
                      setDeleting("");
                      summary.current?.focus();
                      return next;
                    })
                  }
                >
                  确认删除这条来源
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  autoFocus
                  onClick={() => {
                    setDeleting("");
                    setKept(key);
                  }}
                >
                  保留
                </Button>
              </div>
            ) : (
              <Button
                size="sm"
                variant="ghost"
                disabled={busy}
                // Back from the confirmation, focus returns here.
                autoFocus={kept === key}
                aria-label={`删除补充来源：${s.title}`}
                onClick={() => setDeleting(key)}
              >
                删除
              </Button>
            )}
          </div>
        );
      })}
      <details className="rounded-md border p-3">
        <summary ref={summary} className="cursor-pointer text-sm font-medium">
          补充一条来源
        </summary>
        <fieldset disabled={busy || saving} className="mt-3 space-y-3">
          <div className="grid gap-3 lg:grid-cols-3">
            <Field id={`${id}-title`} label="来源名称">
              <Input
                id={`${id}-title`}
                value={draft.title}
                onChange={(e) => setDraft({ ...draft, title: e.target.value })}
              />
            </Field>
            <Field id={`${id}-url`} label="来源网址（可选）">
              <Input
                id={`${id}-url`}
                value={draft.url}
                onChange={(e) => setDraft({ ...draft, url: e.target.value })}
              />
            </Field>
            <Field id={`${id}-date`} label="看到的日期">
              <DateTimeField
                id={`${id}-date`}
                label="看到的日期"
                value={draft.observedOn}
                onChange={(observedOn) => setDraft({ ...draft, observedOn })}
              />
            </Field>
          </div>
          <Field
            id={`${id}-excerpt`}
            label="原文摘录"
            hint="最多 1000 字符；请勿填写客户隐私。"
          >
            <Textarea
              id={`${id}-excerpt`}
              rows={3}
              value={draft.excerpt}
              onChange={(e) => setDraft({ ...draft, excerpt: e.target.value })}
            />
          </Field>
          <Button
            size="sm"
            variant="outline"
            disabled={
              busy ||
              !draft.title.trim() ||
              !draft.excerpt.trim() ||
              !draft.observedOn
            }
            onClick={() => void save()}
          >
            保存补充来源
          </Button>
        </fieldset>
      </details>
    </section>
  );
}

const noCatalogVersion = {};

type Adopted = {
  generation: LeadBriefPreview["generation"];
  evaluatedAt: string;
  adoptedDigest: string;
};

/**
 * Optional model brief for the current evaluation, kept apart from the human note
 * and never part of the rule score or the human priority.
 */
function LeadBrief({
  candidateId,
  sourceCount,
  review,
  busy,
  modelBusy,
  onBusy,
  act,
}: {
  candidateId: number;
  sourceCount: number;
  review: LeadReview;
  busy: boolean;
  /** A brief is being generated; saving or clearing waits for it. */
  modelBusy: boolean;
  onBusy: (busy: boolean) => void;
  act: (label: string, work: () => Promise<LeadReview>) => Promise<boolean>;
}) {
  const saved = review.brief;
  const [adopted, setAdopted] = useState<Adopted | null>(null);
  const [text, setText] = useState(saved?.body ?? "");
  // A save or clear refreshes the saved brief; show it instead of an old draft.
  useEffect(() => {
    setAdopted(null);
    setText(saved?.body ?? "");
  }, [saved?.body, saved?.updatedAt]);

  const evaluation = review.evaluation;
  const shown = adopted ?? saved;
  const changed = adopted !== null || text !== (saved?.body ?? "");
  const save = async () => {
    if (!shown) return false;
    return act("模型核实要点已保存。", () =>
      saveLeadBrief(candidateId, {
        body: text,
        generation: shown.generation,
        evaluatedAt: shown.evaluatedAt,
        adoptedDigest: adopted?.adoptedDigest ?? null,
      }),
    );
  };
  useUnsavedChanges({
    dirty: changed,
    busy: busy || modelBusy,
    save,
    discard: () => {
      setAdopted(null);
      setText(saved?.body ?? "");
    },
  });
  if (!evaluation) return null;

  return (
    <section aria-label="模型核实要点" className="space-y-2">
      <p className="font-medium">
        模型核实要点（模型辅助，与规则评分和人工复核分开保存）
      </p>
      {shown && (
        <div className="space-y-2">
          <p className="break-words text-xs text-muted-foreground">
            模型 {shown.generation.model}（服务返回{" "}
            {shown.generation.reportedModel ?? "未提供"}）· 生成于{" "}
            {formatTime(shown.generation.generatedAt)} · 依据{" "}
            {formatTime(shown.evaluatedAt)} 的评估
            {adopted
              ? " · 本次采用，尚未保存"
              : saved?.edited
                ? " · 采用后已经人工修改"
                : " · 采用后未经人工修改"}
          </p>
          {!adopted && saved?.outdated && (
            <p role="status" className="text-sm">
              线索已重新评估，或证据、规则已变化；这份核实要点基于旧的评估，请核对或重新生成。
            </p>
          )}
          <Textarea
            aria-label="模型核实要点内容"
            disabled={busy || modelBusy}
            rows={8}
            value={text}
            onChange={(e) => setText(e.target.value)}
          />
          <div className="flex flex-wrap gap-2">
            <Button
              size="sm"
              variant="outline"
              disabled={busy || modelBusy || !changed || !text.trim()}
              onClick={() => void save()}
            >
              保存核实要点
            </Button>
            {adopted ? (
              <Button
                size="sm"
                variant="ghost"
                disabled={busy}
                onClick={() => {
                  setAdopted(null);
                  setText(saved?.body ?? "");
                }}
              >
                放弃本次采用
              </Button>
            ) : (
              <Button
                size="sm"
                variant="ghost"
                disabled={busy || modelBusy}
                onClick={() =>
                  void act("模型核实要点已清除。", () =>
                    clearLeadBrief(candidateId),
                  )
                }
              >
                清除核实要点
              </Button>
            )}
          </div>
        </div>
      )}
      {evaluation.stale ? (
        <p className="text-xs leading-6 text-muted-foreground">
          证据或规则已变化，请重新评估后再生成模型核实要点。
        </p>
      ) : (
        <ModelPreview
          contextKey={`${candidateId}:${evaluation.evaluatedAt}`}
          catalogVersion={noCatalogVersion}
          disabled={busy}
          canReview
          intro="可选：让已配置的模型根据这条线索的人工补充来源，列出来源摘录提到的内容、来源之间的不一致和下一步核实事项。发送：线索名称与网站域名、评估用的产品/国家/买家类型、各维度的规则结论（不含分数、分级和权重）、最新 40 条以内人工补充来源的名称、网址、摘录和日期。不发送人工优先级、理由、备注、客户资料或其他线索，不访问网站，不调用搜索。模型不打分，也不替你决定是否跟进。"
          scope={
            <p>
              将发送这条线索最近一次评估（{formatTime(evaluation.evaluatedAt)}
              ）所用的画像，以及 {sourceCount} 条人工补充来源中最新的{" "}
              {Math.min(sourceCount, 40)} 条。
            </p>
          }
          limits="最多 48 KiB 上下文、8192 输出 token（含推理模型的推理部分）、90 秒，不自动重试。平台检查：观察须逐字摘录所引来源，数字须出自来源；来源里没有的联系方式或链接、成交概率/信用/评分之类判断、是否跟进之类决定，都会使整个结果被拒绝。平台不检查模型对来源的理解是否正确。"
          sendLabel="发送人工来源并生成核实要点"
          kept="已保存的核实要点未更改"
          target="模型核实要点"
          adoptLabel={
            saved ? "采用并替换上方的核实要点（保存后生效）" : "采用为核实要点"
          }
          adoptedMessage="已采用到上方的模型核实要点，可编辑后点「保存核实要点」；人工备注不受影响。"
          successMessage="已检查摘录、数字、联系方式、链接和评分/决定措辞。内容仍需人工核对，规则评分与人工优先级不变。"
          request={(expectedSettings) =>
            generateLeadBrief({
              candidateId,
              expectedEvaluatedAt: evaluation.evaluatedAt,
              expectedSettings,
            })
          }
          onBusy={onBusy}
          onAdopt={(preview) => {
            setAdopted({
              generation: preview.generation,
              evaluatedAt: evaluation.evaluatedAt,
              adoptedDigest: preview.bodyDigest,
            });
            setText(preview.body);
          }}
        />
      )}
    </section>
  );
}
