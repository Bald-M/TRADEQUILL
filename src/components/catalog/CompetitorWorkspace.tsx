import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { Copy, Plus, Trash2 } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { useUnsavedChanges } from "@/components/ui/unsaved-changes";
import { Card, CardContent } from "@/components/ui/card";
import { DateTimeField } from "@/components/ui/date-time-field";
import { Input, Textarea } from "@/components/ui/input";
import { SelectField } from "@/components/ui/select";
import { catalogError, type ProductRecord } from "@/lib/catalog";
import { localDateValue } from "@/lib/business";
import {
  CURRENCIES,
  cellText,
  deleteCompetitorReport,
  emptySubject,
  evidenceLabels,
  flagLabels,
  getCompetitorProductFacts,
  listCompetitorReports,
  newReport,
  removeAxis,
  reportMarkdown,
  roleLabels,
  generateCompetitorSummary,
  saveCompetitorReport,
  searchDate,
  statusLabels,
  summaryProvenance,
  subjectLabel,
  type Cell,
  type CellStatus,
  type DimensionKind,
  type EvidenceKind,
  type PriceTier,
  type ProductFact,
  type Report,
  type ReportView,
  type CompetitorSummaryPreview,
  type SummaryState,
} from "@/lib/competitors";
import { ErrorNotice, Field } from "./CatalogForms";
import { ModelPreview } from "./AnswerGeneration";
import { CompetitorPage } from "./CompetitorPage";
import { CompetitorSearch } from "./CompetitorSearch";

interface Editor {
  id: number | null;
  revision: number | null;
  requestKey: string;
  report: Report;
  /** The saved summary's state; describes `report.summaryDigest` as opened. */
  summaryState: SummaryState | null;
  savedSummaryDigest: string | null;
}

/** What the model reads; changes here make a saved summary's basis unsaved. */
function summaryInput(report: Report) {
  return JSON.stringify([
    report.title,
    report.subjects,
    report.dimensions,
    report.cells,
  ]);
}

type Position = { subject: number; dimension: number };

const MAX_COMPETITORS = 5;

function blankCell(position: Position, kind: DimensionKind): Cell {
  return {
    ...position,
    status: "known",
    value: "",
    price:
      kind === "price"
        ? {
            amount: "",
            currency: "USD",
            unit: "",
            minQuantity: null,
            terms: "",
          }
        : null,
    evidence: {
      kind: "user-material",
      source: "",
      excerpt: "",
      observedOn: localDateValue(),
    },
  };
}

export function CompetitorWorkspace({
  products,
  onEditing,
}: {
  products: ProductRecord[];
  onEditing: (editing: boolean) => void;
}) {
  const [reports, setReports] = useState<ReportView[] | null>(null);
  const [editor, setEditor] = useState<Editor | null>(null);
  const [selected, setSelected] = useState<Position | null>(null);
  const [facts, setFacts] = useState<ProductFact[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [deleteId, setDeleteId] = useState<number | null>(null);
  const [modelBusy, setModelBusy] = useState(false);
  const factsRequest = useRef(0);
  const editorInitial = useRef("");
  const editorInitialInput = useRef("");

  useEffect(() => {
    onEditing(editor !== null);
  }, [editor, onEditing]);
  const dirty =
    editor !== null && JSON.stringify(editor.report) !== editorInitial.current;
  const inputDirty =
    editor !== null &&
    summaryInput(editor.report) !== editorInitialInput.current;
  useUnsavedChanges({
    dirty,
    busy: editor !== null && (busy || modelBusy),
    save: () => save(),
  });
  useEffect(() => () => onEditing(false), [onEditing]);

  const listRequest = useRef(0);
  const refresh = useCallback(async () => {
    const request = ++listRequest.current;
    const next = await listCompetitorReports();
    // A slower, older response must not replace a newer list.
    if (request === listRequest.current) setReports(next);
  }, []);

  useEffect(() => {
    refresh().catch((failure) =>
      setError(`竞品报告读取失败：${catalogError(failure)}`),
    );
  }, [refresh]);

  const ownProductId =
    editor?.report.subjects.find((s) => s.role === "own")?.productId ?? null;
  useEffect(() => {
    const request = ++factsRequest.current;
    setFacts([]);
    if (ownProductId === null) return;
    getCompetitorProductFacts(ownProductId).then(
      (next) => {
        if (request === factsRequest.current) setFacts(next);
      },
      (failure) => {
        if (request === factsRequest.current)
          setError(`产品档案读取失败：${catalogError(failure)}`);
      },
    );
  }, [ownProductId]);

  const open = (view: ReportView | null) => {
    setError("");
    setMessage("");
    setSelected(null);
    const report = view ? structuredClone(view.report) : newReport();
    editorInitial.current = JSON.stringify(report);
    editorInitialInput.current = summaryInput(report);
    setEditor(
      view
        ? {
            id: view.id,
            revision: view.revision,
            requestKey: crypto.randomUUID(),
            report,
            summaryState: view.summaryState,
            savedSummaryDigest: view.report.summaryDigest ?? null,
          }
        : {
            id: null,
            revision: null,
            requestKey: crypto.randomUUID(),
            report,
            summaryState: null,
            savedSummaryDigest: null,
          },
    );
  };

  const update = (change: (report: Report) => Report) =>
    setEditor((current) =>
      current ? { ...current, report: change(current.report) } : current,
    );

  const save = async () => {
    if (!editor || busy) return false;
    setBusy(true);
    setError("");
    setMessage("");
    let saved: ReportView;
    try {
      saved = await saveCompetitorReport({
        id: editor.id,
        expectedRevision: editor.revision,
        requestKey: editor.requestKey,
        report: editor.report,
      });
    } catch (failure) {
      setError(`保存失败，报告内容已保留：${catalogError(failure)}`);
      setBusy(false);
      return false;
    }
    setEditor(null);
    setSelected(null);
    setReports((current) => [
      saved,
      ...(current ?? []).filter((r) => r.id !== saved.id),
    ]);
    setMessage("竞品报告已保存到本机。");
    setBusy(false);
    try {
      await refresh();
      return true;
    } catch (failure) {
      setError(
        `已保存，但列表刷新失败：${catalogError(failure)}。请只重试刷新。`,
      );
      return false;
    }
  };

  const remove = async (id: number) => {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      await deleteCompetitorReport(id);
      setReports((current) => (current ?? []).filter((r) => r.id !== id));
      setDeleteId(null);
      setMessage("竞品报告已删除；产品档案和资料不受影响。");
    } catch (failure) {
      setError(`删除失败，报告仍保留：${catalogError(failure)}`);
    } finally {
      setBusy(false);
    }
  };

  const copy = async (view: ReportView) => {
    setError("");
    try {
      await writeText(reportMarkdown(view));
      setMessage("已复制 Markdown 表格。");
    } catch (failure) {
      setError(`复制失败：${catalogError(failure)}`);
    }
  };

  if (editor) {
    return (
      <ReportEditor
        editor={editor}
        inputDirty={inputDirty}
        onModelBusy={setModelBusy}
        products={products}
        facts={facts}
        selected={selected}
        busy={busy}
        error={error}
        onSelect={setSelected}
        update={update}
        onSave={() => void save()}
        onCancel={() => {
          setEditor(null);
          setSelected(null);
          setError("");
        }}
      />
    );
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <p className="max-w-2xl text-sm leading-6 text-muted-foreground">
          手动整理本方产品与竞品的同口径对比，每个已知内容都附来源、摘录和日期。填写网址不会自动访问；网页读取、公开搜索和模型总结均需单独发起。
        </p>
        <Button onClick={() => open(null)}>
          <Plus aria-hidden="true" />
          新建竞品报告
        </Button>
      </div>
      <ErrorNotice message={error} />
      {message && (
        <p role="status" className="text-sm text-muted-foreground">
          {message}
        </p>
      )}
      {reports === null ? (
        !error && (
          <p role="status" className="text-sm text-muted-foreground">
            正在读取竞品报告…
          </p>
        )
      ) : reports.length === 0 ? (
        <p className="rounded-md border border-dashed p-6 text-sm text-muted-foreground">
          还没有竞品报告。新建后填写本方产品、竞品和对比项。
        </p>
      ) : (
        <ul className="space-y-3">
          {reports.map((view) => {
            const flagged = view.cellFlags.filter((f) => f !== "ok").length;
            return (
              <li key={view.id}>
                <Card className="shadow-none">
                  <CardContent className="space-y-3 p-4">
                    <div className="flex flex-wrap items-start justify-between gap-2">
                      <div className="min-w-0">
                        <h3 className="break-words font-medium">
                          {view.report.title}
                        </h3>
                        <p className="mt-1 break-words text-xs text-muted-foreground">
                          {view.report.subjects.map(subjectLabel).join(" · ")}
                          {" · "}更新于{" "}
                          {view.updatedAt.slice(0, 16).replace("T", " ")}
                        </p>
                      </div>
                      {flagged > 0 && (
                        <Badge variant="outline">{flagged} 项需复核</Badge>
                      )}
                    </div>
                    <ReportChecks view={view} />
                    <div className="flex flex-wrap gap-2">
                      <Button
                        variant="outline"
                        size="sm"
                        onClick={() => open(view)}
                      >
                        打开编辑
                      </Button>
                      <Button
                        variant="ghost"
                        size="sm"
                        onClick={() => void copy(view)}
                      >
                        <Copy aria-hidden="true" />
                        复制 Markdown
                      </Button>
                      <Button
                        variant="ghost"
                        size="sm"
                        onClick={() => setDeleteId(view.id)}
                      >
                        <Trash2 aria-hidden="true" />
                        删除
                      </Button>
                    </div>
                    {deleteId === view.id && (
                      <div
                        role="alertdialog"
                        aria-label="确认删除竞品报告"
                        className="space-y-2 rounded-md border border-destructive/30 bg-destructive/10 p-3 text-sm"
                      >
                        <p>
                          永久删除这份竞品报告？产品档案、知识资料和其他业务记录保留。
                        </p>
                        <div className="flex gap-2">
                          <Button
                            variant="destructive"
                            size="sm"
                            disabled={busy}
                            onClick={() => void remove(view.id)}
                          >
                            确认删除报告
                          </Button>
                          <Button
                            variant="outline"
                            size="sm"
                            onClick={() => setDeleteId(null)}
                          >
                            取消删除
                          </Button>
                        </div>
                      </div>
                    )}
                  </CardContent>
                </Card>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

function ReportEditor({
  editor,
  inputDirty,
  onModelBusy,
  products,
  facts,
  selected,
  busy,
  error,
  onSelect,
  update,
  onSave,
  onCancel,
}: {
  editor: Editor;
  inputDirty: boolean;
  onModelBusy: (busy: boolean) => void;
  products: ProductRecord[];
  facts: ProductFact[];
  selected: Position | null;
  busy: boolean;
  error: string;
  onSelect: (position: Position | null) => void;
  update: (change: (report: Report) => Report) => void;
  onSave: () => void;
  onCancel: () => void;
}) {
  const { report } = editor;
  const competitors = report.subjects.filter((s) => s.role !== "own").length;
  const cellAt = (p: Position) =>
    report.cells.findIndex(
      (c) => c.subject === p.subject && c.dimension === p.dimension,
    );
  const productOptions = [
    { value: "", label: "不关联产品档案" },
    // Keep a linked product visible even after it was archived.
    ...products
      .filter(
        (p) => !p.archived || report.subjects.some((s) => s.productId === p.id),
      )
      .map((p) => ({
        value: String(p.id),
        label: `${p.sku} · ${p.name}${p.archived ? "（已归档）" : ""}`,
      })),
  ];

  const setSubject = (
    index: number,
    patch: Partial<Report["subjects"][number]>,
  ) =>
    update((r) => ({
      ...r,
      subjects: r.subjects.map((s, i) =>
        i === index ? { ...s, ...patch } : s,
      ),
    }));

  const setCell = (position: Position, cell: Cell | null) =>
    update((r) => {
      const rest = r.cells.filter(
        (c) =>
          !(
            c.subject === position.subject && c.dimension === position.dimension
          ),
      );
      return { ...r, cells: cell ? [...rest, cell] : rest };
    });

  return (
    // Inputs are locked while saving so nothing typed meanwhile is silently dropped.
    <fieldset disabled={busy} className="min-w-0 space-y-6">
      <ErrorNotice message={error} />
      <Field id="competitor-title" label="报告标题">
        <Input
          id="competitor-title"
          value={report.title}
          onChange={(e) => update((r) => ({ ...r, title: e.target.value }))}
        />
      </Field>

      <section aria-labelledby="competitor-subjects" className="space-y-3">
        <h3 id="competitor-subjects" className="font-medium">
          对比对象
        </h3>
        <p className="text-xs leading-5 text-muted-foreground">
          同名企业或相似型号请填写型号和企业区分；填写网址不会自动访问，网页读取需在单元格中单独发起。
        </p>
        {report.subjects.map((subject, index) => (
          <fieldset key={index} className="space-y-3 rounded-md border p-3">
            <legend className="px-1 text-sm font-medium">
              {roleLabels[subject.role]} {subject.role === "own" ? "" : index}
            </legend>
            <div className="grid gap-3 lg:grid-cols-2">
              {subject.role === "own" ? (
                <div className="space-y-1.5">
                  <label
                    id={`subject-${index}-product`}
                    className="text-sm font-medium"
                  >
                    产品档案（可选）
                  </label>
                  <SelectField
                    aria-labelledby={`subject-${index}-product`}
                    value={
                      subject.productId === null
                        ? ""
                        : String(subject.productId)
                    }
                    options={productOptions}
                    onValueChange={(value) => {
                      const product = products.find(
                        (p) => String(p.id) === value,
                      );
                      setSubject(index, {
                        productId: product ? product.id : null,
                        name:
                          product && !subject.name
                            ? product.name
                            : subject.name,
                        model:
                          product && !subject.model
                            ? product.sku
                            : subject.model,
                      });
                    }}
                  />
                </div>
              ) : (
                <div className="space-y-1.5">
                  <label
                    id={`subject-${index}-role`}
                    className="text-sm font-medium"
                  >
                    类型
                  </label>
                  <SelectField
                    aria-labelledby={`subject-${index}-role`}
                    value={subject.role}
                    options={[
                      { value: "direct", label: roleLabels.direct },
                      { value: "reference", label: roleLabels.reference },
                    ]}
                    onValueChange={(value) =>
                      setSubject(index, {
                        role: value as "direct" | "reference",
                      })
                    }
                  />
                </div>
              )}
              <Field id={`subject-${index}-name`} label="名称">
                <Input
                  id={`subject-${index}-name`}
                  value={subject.name}
                  onChange={(e) => setSubject(index, { name: e.target.value })}
                />
              </Field>
              <Field id={`subject-${index}-model`} label="型号">
                <Input
                  id={`subject-${index}-model`}
                  value={subject.model}
                  onChange={(e) => setSubject(index, { model: e.target.value })}
                />
              </Field>
              <Field id={`subject-${index}-company`} label="企业">
                <Input
                  id={`subject-${index}-company`}
                  value={subject.company}
                  onChange={(e) =>
                    setSubject(index, { company: e.target.value })
                  }
                />
              </Field>
              {subject.role !== "own" && (
                <Field
                  id={`subject-${index}-website`}
                  label="公开网址（仅记录）"
                >
                  <Input
                    id={`subject-${index}-website`}
                    value={subject.website}
                    inputMode="url"
                    onChange={(e) =>
                      setSubject(index, { website: e.target.value })
                    }
                  />
                </Field>
              )}
            </div>
            {subject.role !== "own" && (
              <SearchDetails label="公开搜索：确认企业和网址">
                <CompetitorSearch
                  subject={subject}
                  disabled={busy}
                  onSetWebsite={(website) => setSubject(index, { website })}
                />
              </SearchDetails>
            )}
            {subject.role !== "own" && competitors > 1 && (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => {
                  onSelect(null);
                  update((r) => removeAxis(r, "subject", index));
                }}
              >
                移除此对象及其单元格
              </Button>
            )}
          </fieldset>
        ))}
        <Button
          variant="outline"
          disabled={competitors >= MAX_COMPETITORS}
          onClick={() =>
            update((r) => ({
              ...r,
              subjects: [...r.subjects, emptySubject("direct")],
            }))
          }
        >
          <Plus aria-hidden="true" />
          添加竞品（最多 {MAX_COMPETITORS} 个）
        </Button>
      </section>

      <section aria-labelledby="competitor-dimensions" className="space-y-3">
        <h3 id="competitor-dimensions" className="font-medium">
          对比项
        </h3>
        {report.dimensions.map((dimension, index) => (
          <div key={index} className="flex flex-wrap items-end gap-2">
            <div className="min-w-48 flex-1">
              <Field id={`dimension-${index}`} label={`对比项 ${index + 1}`}>
                <Input
                  id={`dimension-${index}`}
                  value={dimension.label}
                  onChange={(e) =>
                    update((r) => ({
                      ...r,
                      dimensions: r.dimensions.map((d, i) =>
                        i === index ? { ...d, label: e.target.value } : d,
                      ),
                    }))
                  }
                />
              </Field>
            </div>
            <Badge variant="outline">
              {dimension.kind === "price" ? "价格项" : "文本项"}
            </Badge>
            <Button
              variant="ghost"
              size="sm"
              disabled={report.dimensions.length <= 1}
              aria-label={`移除对比项 ${dimension.label || index + 1}`}
              onClick={() => {
                onSelect(null);
                update((r) => removeAxis(r, "dimension", index));
              }}
            >
              <Trash2 aria-hidden="true" />
            </Button>
          </div>
        ))}
        <div className="flex flex-wrap gap-2">
          {(["text", "price"] as const).map((kind) => (
            <Button
              key={kind}
              variant="outline"
              size="sm"
              disabled={report.dimensions.length >= 30}
              onClick={() =>
                update((r) => ({
                  ...r,
                  dimensions: [...r.dimensions, { label: "", kind }],
                }))
              }
            >
              <Plus aria-hidden="true" />
              {kind === "text" ? "添加文本项" : "添加价格项"}
            </Button>
          ))}
        </div>
      </section>

      <section aria-labelledby="competitor-grid" className="space-y-3">
        <h3 id="competitor-grid" className="font-medium">
          对比表
        </h3>
        <p className="text-xs leading-5 text-muted-foreground">
          选择单元格填写。已知内容必须附来源；查不到请标「未知」，不要估填。价格可比性在保存后由平台按币种、单位、条件和起订量核对，不做高低排名。
        </p>
        <div className="overflow-x-auto">
          <table className="w-full min-w-[640px] border-collapse text-sm">
            <thead>
              <tr>
                <th scope="col" className="border p-2 text-left font-medium">
                  对比项
                </th>
                {report.subjects.map((s, i) => (
                  <th
                    key={i}
                    scope="col"
                    className="border p-2 text-left font-medium"
                  >
                    <span className="break-words">{subjectLabel(s)}</span>
                    <span className="block text-xs font-normal text-muted-foreground">
                      {roleLabels[s.role]}
                    </span>
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {report.dimensions.map((d, di) => (
                <tr key={di}>
                  <th scope="row" className="border p-2 text-left font-normal">
                    {d.label || "未命名"}
                  </th>
                  {report.subjects.map((_, si) => {
                    const position = { subject: si, dimension: di };
                    const cell = report.cells[cellAt(position)];
                    const active =
                      selected?.subject === si && selected.dimension === di;
                    return (
                      <td key={si} className="border p-1 align-top">
                        <button
                          type="button"
                          aria-pressed={active}
                          className={`w-full rounded p-1 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring ${
                            active ? "bg-accent" : "hover:bg-muted"
                          } ${cell ? "" : "text-muted-foreground"}`}
                          onClick={() => onSelect(position)}
                        >
                          <span className="block break-words">
                            {cellText(cell)}
                          </span>
                          {cell?.evidence && (
                            <span className="block text-xs text-muted-foreground">
                              {evidenceLabels[cell.evidence.kind]} ·{" "}
                              {cell.evidence.observedOn}
                            </span>
                          )}
                        </button>
                      </td>
                    );
                  })}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        {selected &&
          report.subjects[selected.subject] &&
          report.dimensions[selected.dimension] && (
            <CellEditor
              key={`${selected.subject}-${selected.dimension}`}
              disabled={busy}
              onSetWebsite={(website) =>
                setSubject(selected.subject, { website })
              }
              report={report}
              position={selected}
              cell={report.cells[cellAt(selected)] ?? null}
              facts={facts}
              onChange={(cell) => setCell(selected, cell)}
              onClose={() => onSelect(null)}
            />
          )}
      </section>

      <Field
        id="competitor-summary"
        label={
          report.summaryGeneration
            ? "差异摘要（模型辅助起草，需人工核对）"
            : "差异摘要（人工撰写）"
        }
        hint="写有证据的相同点、差异点和定位建议；营销自述和已核实事实请分开说明。"
      >
        <Textarea
          id="competitor-summary"
          rows={5}
          value={report.summary}
          onChange={(e) => update((r) => ({ ...r, summary: e.target.value }))}
        />
      </Field>
      {report.summaryGeneration && (
        <div className="space-y-2 text-xs text-muted-foreground">
          <p className="break-words">
            模型 {report.summaryGeneration.model}（服务返回{" "}
            {report.summaryGeneration.reportedModel ?? "未提供"}）· 生成于{" "}
            {report.summaryGeneration.generatedAt} ·{" "}
            {report.summaryDigest === editor.savedSummaryDigest
              ? summaryProvenance(editor.summaryState)
              : "本次采用，保存后显示是否经人工修改"}
          </p>
          {report.summaryDigest === editor.savedSummaryDigest &&
            editor.summaryState?.outdated && (
              <p role="status" className="text-foreground">
                生成总结后单元格已有改动，摘要中的结论可能已不成立。请核对，或保存后重新生成。
              </p>
            )}
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() =>
              update((r) => ({
                ...r,
                summaryGeneration: null,
                summaryBasis: null,
                summaryDigest: null,
              }))
            }
          >
            清除模型标记（摘要改为人工撰写）
          </Button>
        </div>
      )}
      <SummaryGeneration
        editor={editor}
        inputDirty={inputDirty}
        busy={busy}
        onBusy={onModelBusy}
        onAdopt={(preview) =>
          update((r) => ({
            ...r,
            summary: preview.body,
            summaryGeneration: preview.generation,
            summaryBasis: preview.basis,
            summaryDigest: preview.bodyDigest,
          }))
        }
      />
      <Field id="competitor-questions" label="待核实问题">
        <Textarea
          id="competitor-questions"
          rows={3}
          value={report.openQuestions}
          onChange={(e) =>
            update((r) => ({ ...r, openQuestions: e.target.value }))
          }
        />
      </Field>

      <div className="flex flex-wrap gap-2">
        <Button disabled={busy} onClick={onSave}>
          {busy ? "正在保存…" : "保存报告"}
        </Button>
        <Button variant="outline" disabled={busy} onClick={onCancel}>
          取消
        </Button>
        <p className="w-full text-xs text-muted-foreground">
          取消会放弃本次未保存的修改。保存不会改变产品档案或报价。
        </p>
      </div>
    </fieldset>
  );
}

const noCatalogVersion = {};

/** Optional model summary of the saved revision; offered only when nothing is unsaved. */
function SummaryGeneration({
  editor,
  inputDirty,
  busy,
  onBusy,
  onAdopt,
}: {
  editor: Editor;
  inputDirty: boolean;
  busy: boolean;
  onBusy: (busy: boolean) => void;
  onAdopt: (preview: CompetitorSummaryPreview) => void;
}) {
  const { id, revision } = editor;
  if (id === null || revision === null) {
    return (
      <p className="text-xs leading-6 text-muted-foreground">
        保存报告后，可以让模型根据已保存的单元格起草差异总结。
      </p>
    );
  }
  const known = editor.report.cells.filter((c) => c.status === "known").length;
  return (
    <ModelPreview
      // Editing the report changes the key, which cancels a running request.
      contextKey={`${id}:${revision}:${inputDirty}`}
      catalogVersion={noCatalogVersion}
      disabled={busy || inputDirty}
      canReview={!inputDirty && known > 0}
      intro={
        inputDirty
          ? "标题、对象、对比项或单元格有未保存的修改。模型只总结已保存的报告，请先保存再生成。"
          : "可选：让已配置的模型根据已保存的单元格起草差异总结。发送：报告标题；对象名称、型号、企业与角色；已知单元格的内容、证据类型、日期及过期/档案变化标记；未知单元格的名称；平台的价格可比性结论与原因。不发送网址、来源名称与摘录、产品档案编号、差异摘要或其他业务资料，不调用搜索。"
      }
      scope={
        <p>
          将发送已保存版本（第 {revision} 版）中的 {known}{" "}
          个已知单元格及未知项列表。
        </p>
      }
      limits="最多 48 KiB 上下文、8192 输出 token（含推理模型的推理部分）、90 秒，不自动重试。每条结论和矛盾须引用单元格，数字须出自所引单元格；提到份额、销量、客户、排名，或对平台未判定可比的价格分高低的，整个结果被拒绝。"
      sendLabel="发送已保存报告并生成总结预览"
      kept="报告未更改"
      target="差异摘要"
      successMessage="已校验每条结论引用的单元格和数字。证据类型、过期来源和价格可比性由平台标注；结论仍需人工核对，报告未更改。"
      request={(expectedSettings) =>
        generateCompetitorSummary({
          id,
          expectedRevision: revision,
          expectedSettings,
        })
      }
      onBusy={onBusy}
      onAdopt={onAdopt}
    />
  );
}

/** Mounts its content only while open, so nothing is read for closed panels. */
function SearchDetails({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  return (
    <details
      className="space-y-2"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer text-sm font-medium">{label}</summary>
      {open && children}
    </details>
  );
}

function CellEditor({
  disabled,
  onSetWebsite,
  report,
  position,
  cell,
  facts,
  onChange,
  onClose,
}: {
  disabled: boolean;
  onSetWebsite: (url: string) => void;
  report: Report;
  position: Position;
  cell: Cell | null;
  facts: ProductFact[];
  onChange: (cell: Cell | null) => void;
  onClose: () => void;
}) {
  const subject = report.subjects[position.subject];
  const dimension = report.dimensions[position.dimension];
  const id = `cell-${position.subject}-${position.dimension}`;
  const status: CellStatus | "" = cell?.status ?? "";
  const archiveAllowed = subject.role === "own" && subject.productId !== null;
  const evidenceOptions = (Object.keys(evidenceLabels) as EvidenceKind[])
    .filter(
      (kind) =>
        (kind !== "product-archive" ||
          (archiveAllowed && dimension.kind === "text")) &&
        // Snippets come from a saved search, so they cannot be chosen by hand.
        (kind !== "search-snippet" ||
          cell?.evidence?.kind === "search-snippet") &&
        // Page quotes come from a page that was read.
        (kind !== "web-page" || cell?.evidence?.kind === "web-page"),
    )
    .map((value) => ({ value, label: evidenceLabels[value] }));

  const set = (patch: Partial<Cell>) => cell && onChange({ ...cell, ...patch });

  return (
    <div
      role="group"
      aria-label={`编辑 ${subjectLabel(subject)} · ${dimension.label}`}
      className="space-y-3 rounded-md border bg-muted/30 p-3"
    >
      <p className="text-sm font-medium">
        {subjectLabel(subject)} · {dimension.label || "未命名"}
      </p>
      <div className="space-y-1.5">
        <label id={`${id}-status`} className="text-sm font-medium">
          状态
        </label>
        <SelectField
          aria-labelledby={`${id}-status`}
          value={status}
          options={[
            { value: "", label: "未填写" },
            ...(Object.keys(statusLabels) as CellStatus[]).map((value) => ({
              value,
              label: statusLabels[value],
            })),
          ]}
          onValueChange={(value) => {
            if (!value) onChange(null);
            else if (value === "known")
              onChange(blankCell(position, dimension.kind));
            else
              onChange({
                ...position,
                status: value as CellStatus,
                value: "",
                price: null,
                evidence: null,
              });
          }}
        />
      </div>
      {cell?.status === "known" && subject.role !== "own" && (
        <SearchDetails label="从公开搜索引用">
          <CompetitorSearch
            subject={subject}
            disabled={disabled}
            replacesSource={
              cell.evidence?.kind !== "search-snippet" &&
              (cell.evidence?.source.trim() ?? "") !== ""
            }
            onSetWebsite={onSetWebsite}
            onCite={(result, snapshot) =>
              set({
                evidence: {
                  kind: "search-snippet",
                  source: result.url,
                  excerpt: result.description || result.title,
                  observedOn: searchDate(snapshot.retrievedAt),
                  searchId: snapshot.id,
                },
              })
            }
          />
        </SearchDetails>
      )}
      {cell?.status === "known" && subject.role !== "own" && (
        <SearchDetails label="从网页正文引用">
          <CompetitorPage
            subject={subject}
            website={subject.website}
            disabled={disabled}
            replacesSource={
              cell.evidence?.kind !== "web-page" &&
              (cell.evidence?.source.trim() ?? "") !== ""
            }
            onCite={(page, excerpt) =>
              set({
                evidence: {
                  kind: "web-page",
                  source: page.url,
                  excerpt,
                  observedOn: searchDate(page.retrievedAt),
                  pageId: page.id,
                },
              })
            }
          />
        </SearchDetails>
      )}
      {cell?.status === "known" && (
        <>
          {archiveAllowed && dimension.kind === "text" && facts.length > 0 && (
            <div className="space-y-1.5">
              <p className="text-sm font-medium">从产品档案带入</p>
              <div className="flex flex-wrap gap-2">
                {facts.map((fact) => (
                  <Button
                    key={`${fact.label}-${fact.value}`}
                    variant="outline"
                    size="sm"
                    onClick={() =>
                      onChange({
                        ...cell,
                        value:
                          dimension.kind === "text" ? fact.value : cell.value,
                        evidence: {
                          kind: "product-archive",
                          source: `产品档案 · ${fact.label}`,
                          excerpt: fact.value,
                          observedOn: localDateValue(),
                        },
                      })
                    }
                  >
                    {fact.label}：{fact.value}
                  </Button>
                ))}
              </div>
            </div>
          )}
          {cell.price ? (
            <div className="grid gap-3 lg:grid-cols-2">
              <Field id={`${id}-amount`} label="金额">
                <Input
                  id={`${id}-amount`}
                  inputMode="decimal"
                  value={cell.price.amount}
                  onChange={(e) =>
                    set({ price: { ...cell.price!, amount: e.target.value } })
                  }
                />
              </Field>
              <div className="space-y-1.5">
                <label id={`${id}-currency`} className="text-sm font-medium">
                  币种
                </label>
                <SelectField
                  aria-labelledby={`${id}-currency`}
                  value={cell.price.currency}
                  options={CURRENCIES.map((c) => ({ value: c, label: c }))}
                  onValueChange={(value) =>
                    set({ price: { ...cell.price!, currency: value } })
                  }
                />
              </div>
              <Field
                id={`${id}-unit`}
                label="计价单位"
                hint="例如 pcs、set、kg"
              >
                <Input
                  id={`${id}-unit`}
                  value={cell.price.unit}
                  onChange={(e) =>
                    set({ price: { ...cell.price!, unit: e.target.value } })
                  }
                />
              </Field>
              <Field id={`${id}-quantity`} label="起订数量（留空表示未知）">
                <Input
                  id={`${id}-quantity`}
                  inputMode="numeric"
                  value={cell.price.minQuantity ?? ""}
                  onChange={(e) => {
                    const digits = e.target.value.replace(/\D/g, "");
                    set({
                      price: {
                        ...cell.price!,
                        minQuantity: digits ? Number(digits) : null,
                      },
                    });
                  }}
                />
              </Field>
              <Field
                id={`${id}-terms`}
                label="贸易、含税与运费条件"
                hint="例如 FOB Ningbo，不含税"
              >
                <Input
                  id={`${id}-terms`}
                  value={cell.price.terms}
                  onChange={(e) =>
                    set({ price: { ...cell.price!, terms: e.target.value } })
                  }
                />
              </Field>
              <PriceTiers
                id={id}
                tiers={cell.price.tiers ?? []}
                onChange={(tiers) =>
                  set({
                    price: {
                      ...cell.price!,
                      // Removing the last tier restores the original form.
                      tiers: tiers.length ? tiers : undefined,
                    },
                  })
                }
              />
            </div>
          ) : (
            <Field id={`${id}-value`} label="内容">
              <Textarea
                id={`${id}-value`}
                rows={2}
                value={cell.value}
                onChange={(e) =>
                  set({
                    value: e.target.value,
                    // Editing an archive fact makes it the user's own text, no longer the archive.
                    evidence:
                      cell.evidence?.kind === "product-archive" &&
                      e.target.value !== cell.evidence.excerpt
                        ? { ...cell.evidence, kind: "user-material" }
                        : cell.evidence,
                  })
                }
              />
            </Field>
          )}
          <div className="grid gap-3 lg:grid-cols-2">
            <div className="space-y-1.5">
              <label id={`${id}-kind`} className="text-sm font-medium">
                证据类型
              </label>
              <SelectField
                aria-labelledby={`${id}-kind`}
                value={cell.evidence!.kind}
                options={evidenceOptions}
                onValueChange={(value) =>
                  set({
                    evidence: {
                      ...cell.evidence!,
                      kind: value as EvidenceKind,
                    },
                  })
                }
              />
            </div>
            <Field id={`${id}-date`} label="来源日期">
              <DateTimeField
                id={`${id}-date`}
                label="来源日期"
                value={cell.evidence!.observedOn}
                onChange={(value) =>
                  set({ evidence: { ...cell.evidence!, observedOn: value } })
                }
                required
              />
            </Field>
            <Field id={`${id}-source`} label="来源（标题或网址）">
              <Input
                id={`${id}-source`}
                value={cell.evidence!.source}
                onChange={(e) =>
                  set({
                    evidence: { ...cell.evidence!, source: e.target.value },
                  })
                }
              />
            </Field>
          </div>
          <Field
            id={`${id}-excerpt`}
            label="来源摘录"
            hint="粘贴支持该内容的原文片段。"
          >
            <Textarea
              id={`${id}-excerpt`}
              rows={2}
              value={cell.evidence!.excerpt}
              onChange={(e) =>
                set({
                  evidence: { ...cell.evidence!, excerpt: e.target.value },
                })
              }
            />
          </Field>
        </>
      )}
      <Button variant="ghost" size="sm" onClick={onClose}>
        完成此单元格
      </Button>
    </div>
  );
}

/** Higher quantity tiers in the same currency, unit and terms as the first price. */
function PriceTiers({
  id,
  tiers,
  onChange,
}: {
  id: string;
  tiers: PriceTier[];
  onChange: (tiers: PriceTier[]) => void;
}) {
  const add = useRef<HTMLButtonElement>(null);
  const full = tiers.length >= 9;
  const update = (index: number, change: Partial<PriceTier>) =>
    onChange(tiers.map((t, i) => (i === index ? { ...t, ...change } : t)));
  return (
    <fieldset className="space-y-2 lg:col-span-2">
      <legend className="text-sm font-medium">数量阶梯价（可选）</legend>
      <p className="text-xs leading-5 text-muted-foreground">
        上面是第一档。数量需逐档增大，币种、单位和条件与第一档相同；来源中没有的档位不要填写。
      </p>
      {tiers.map((tier, index) => (
        <div
          key={index}
          className="grid items-end gap-3 sm:grid-cols-[1fr_1fr_auto]"
        >
          <Field
            id={`${id}-tier-${index}-quantity`}
            label={`第 ${index + 2} 档起订数量`}
          >
            <Input
              id={`${id}-tier-${index}-quantity`}
              inputMode="numeric"
              value={tier.minQuantity || ""}
              onChange={(e) =>
                update(index, {
                  minQuantity: Number(e.target.value.replace(/\D/g, "")),
                })
              }
            />
          </Field>
          <Field
            id={`${id}-tier-${index}-amount`}
            label={`第 ${index + 2} 档金额`}
          >
            <Input
              id={`${id}-tier-${index}-amount`}
              inputMode="decimal"
              value={tier.amount}
              onChange={(e) => update(index, { amount: e.target.value })}
            />
          </Field>
          <Button
            type="button"
            size="sm"
            variant="ghost"
            onClick={() => {
              onChange(tiers.filter((_, i) => i !== index));
              add.current?.focus();
            }}
          >
            删除第 {index + 2} 档
          </Button>
        </div>
      ))}
      <Button
        ref={add}
        type="button"
        size="sm"
        variant="outline"
        className="aria-disabled:pointer-events-none aria-disabled:opacity-50"
        aria-disabled={full || undefined}
        onClick={() => {
          if (!full) onChange([...tiers, { minQuantity: 0, amount: "" }]);
        }}
      >
        添加一档
      </Button>
    </fieldset>
  );
}

/** Platform-computed checks for a saved report: price comparability and cells to re-verify. */
function ReportChecks({ view }: { view: ReportView }) {
  const { report } = view;
  const flagged = report.cells
    .map((cell, index) => ({ cell, flag: view.cellFlags[index] }))
    .filter(({ flag }) => flag && flag !== "ok");
  if (view.priceChecks.length === 0 && flagged.length === 0) return null;
  return (
    <ul className="space-y-1 text-sm">
      {view.priceChecks.map((check) => (
        <li key={`price-${check.dimension}`}>
          <span className="font-medium">
            {report.dimensions[check.dimension]?.label}：
          </span>
          {check.comparable
            ? "条件一致，可直接对照（平台不做高低排名）"
            : `不可直接比较。${check.reasons.join("")}`}
        </li>
      ))}
      {flagged.map(({ cell, flag }) => (
        <li
          key={`flag-${cell.subject}-${cell.dimension}`}
          className="text-muted-foreground"
        >
          需复核：{subjectLabel(report.subjects[cell.subject])} ·{" "}
          {report.dimensions[cell.dimension]?.label}——
          {flagLabels[flag as Exclude<typeof flag, "ok">]}
        </li>
      ))}
    </ul>
  );
}
