import { useEffect, useRef, useState } from "react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input, Textarea } from "@/components/ui/input";
import { SelectField } from "@/components/ui/select";
import { ErrorNotice, Field } from "@/components/catalog/CatalogForms";
import { catalogError } from "@/lib/catalog";
import {
  buyerTypeLabels,
  convertLead,
  evaluateLead,
  formatTime,
  getLeadDefaultProfile,
  getLeadRules,
  gradeLabels,
  previewLeadConversion,
  priorityLabels,
  saveLeadReview,
  statusLabels,
  type BuyerType,
  type ConversionPreview,
  type CustomerDraft,
  type LeadCandidate,
  type LeadCriteria,
  type LeadReview,
  type Priority,
  type RuleSet,
} from "@/lib/leads";

/** Evaluation, human review and customer conversion for one saved lead. */
export function LeadEvaluation({
  candidate,
  review,
  countries,
  onChanged,
}: {
  candidate: LeadCandidate;
  review: LeadReview | null;
  countries: [string, string][];
  onChanged: (review: LeadReview) => void;
}) {
  const [profile, setProfile] = useState<LeadCriteria | null>(
    review?.evaluation?.profile ?? null,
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
      if (current !== request.current) return;
      onChanged(next);
      setMessage(label);
    } catch (failure) {
      if (current === request.current) setError(catalogError(failure));
    } finally {
      if (current === request.current) setBusy(false);
    }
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

  const profileChanged =
    profile !== null &&
    evaluation !== null &&
    (profile.product.trim() !== evaluation.profile.product ||
      profile.country !== evaluation.profile.country ||
      profile.buyerType !== evaluation.profile.buyerType);

  return (
    <div className="space-y-4 rounded-md border bg-muted/30 p-3 text-sm">
      <ErrorNotice message={error} />
      {message && (
        <p role="status" className="text-muted-foreground">
          {message}
        </p>
      )}

      <section aria-label="目标客户画像" className="space-y-3">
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
      </section>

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
                    来源：{c.title}｜<span className="break-all">{c.url}</span>
                    ｜{formatTime(c.retrievedAt)}｜摘录：{c.excerpt}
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

      <section aria-label="人工复核" className="space-y-2">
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
          disabled={busy}
          onClick={() =>
            void act("人工复核已保存。", () =>
              saveLeadReview(candidate.id, { priority, reason, note }),
            )
          }
        >
          保存人工复核
        </Button>
      </section>

      <section aria-label="转为客户" className="space-y-2">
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
      </section>
    </div>
  );
}
