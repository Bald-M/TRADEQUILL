import {
  useCallback,
  useEffect,
  useRef,
  useMemo,
  useState,
  type FormEvent,
} from "react";
import { Dialog } from "radix-ui";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { Button } from "@/components/ui/button";
import {
  useGuardedNavigation,
  useUnsavedChanges,
} from "@/components/ui/unsaved-changes";
import { Checkbox } from "@/components/ui/checkbox";
import { Textarea } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  catalogError,
  type KnowledgeSummary,
  type ProductRecord,
} from "@/lib/catalog";
import {
  answerCopyText,
  deleteKnowledgeAnswer,
  findAnswerSources,
  listKnowledgeAnswers,
  locateAnswerSource,
  referenceKey,
  referenceStateLabels,
  saveKnowledgeAnswer,
  type AnswerGenerationMetadata,
  type AnswerScope,
  type AnswerSource,
  type KnowledgeAnswer,
  type LocatedAnswerSource,
} from "@/lib/knowledge-answers";
import { ErrorNotice, Field } from "./CatalogForms";
import { AnswerGeneration } from "./AnswerGeneration";

type ChosenSource = { source: AnswerSource; quote: string };
type Editor = {
  generation: AnswerGenerationMetadata | null;
  id: number | null;
  revision: number | null;
  requestKey: string;
  question: string;
  body: string;
  scope: AnswerScope;
  chosen: ChosenSource[];
};

function makeEditor(answer?: KnowledgeAnswer): Editor {
  return {
    generation: answer?.generation ?? null,
    id: answer?.id ?? null,
    revision: answer?.revision ?? null,
    requestKey: crypto.randomUUID(),
    question: answer?.question ?? "",
    body: answer?.body ?? "",
    scope: answer
      ? {
          ...answer.scope,
          productIds: [...answer.scope.productIds],
          documentIds: [...answer.scope.documentIds],
        }
      : { productIds: [], documentIds: [], includeGeneral: false },
    chosen:
      answer?.citations.map((citation) => ({
        quote: citation.quote,
        source: {
          ...citation,
          text: citation.quote,
          updatedAt: citation.capturedAt,
        },
      })) ?? [],
  };
}

function QuoteText({ text, quote }: { text: string; quote: string }) {
  const mark = useRef<HTMLElement>(null);
  const at = text.indexOf(quote);
  useEffect(() => {
    mark.current?.scrollIntoView?.({ block: "center" });
  }, [text, quote]);
  return (
    <pre className="whitespace-pre-wrap break-words font-sans text-sm leading-7">
      {at < 0 ? (
        text
      ) : (
        <>
          {text.slice(0, at)}
          <mark ref={mark} className="bg-accent text-accent-foreground">
            {quote}
          </mark>
          {text.slice(at + quote.length)}
        </>
      )}
    </pre>
  );
}

export function AnswerWorkspace({
  products,
  documents,
  onEditing,
}: {
  products: ProductRecord[];
  documents: KnowledgeSummary[];
  onEditing: (editing: boolean) => void;
}) {
  const [answers, setAnswers] = useState<KnowledgeAnswer[]>([]);
  const [loading, setLoading] = useState(true);
  const [editor, setEditor] = useState<Editor | null>(null);
  const [sources, setSources] = useState<AnswerSource[] | null>(null);
  const [reachedLimit, setReachedLimit] = useState(false);
  const [busy, setBusy] = useState<
    "finding" | "saving" | "deleting" | "copying" | "generating" | null
  >(null);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [refreshPending, setRefreshPending] = useState(false);
  const [expanded, setExpanded] = useState<number | null>(null);
  const [deleteId, setDeleteId] = useState<number | null>(null);
  const [popup, setPopup] = useState<{
    loading: boolean;
    data: LocatedAnswerSource | null;
    error: string;
  } | null>(null);
  const operation = useRef(false);
  const findGeneration = useRef(0);
  const historyGeneration = useRef(0);
  const popupGeneration = useRef(0);
  const popupTrigger = useRef<HTMLElement | null>(null);
  const popupClose = useRef<HTMLButtonElement>(null);
  const questionInput = useRef<HTMLTextAreaElement>(null);
  const bodyInput = useRef<HTMLTextAreaElement>(null);
  const editorTrigger = useRef<HTMLElement | null>(null);
  const editorWasOpen = useRef(false);
  const messageElement = useRef<HTMLParagraphElement>(null);
  const guard = useGuardedNavigation();
  const editorInitial = useRef("");

  const catalogVersion = useMemo(() => ({}), [products, documents]);
  const modelBusy = useCallback((value: boolean) => {
    operation.current = value;
    setBusy(value ? "generating" : null);
  }, []);

  useEffect(() => {
    onEditing(editor !== null);
  }, [editor, onEditing]);
  useUnsavedChanges({
    dirty: editor !== null && JSON.stringify(editor) !== editorInitial.current,
    busy: editor !== null && busy !== null,
    save: () => persist(),
  });
  useEffect(() => () => onEditing(false), [onEditing]);
  useEffect(() => {
    if (editor) questionInput.current?.focus();
    else if (editorWasOpen.current) {
      const trigger = editorTrigger.current;
      if (trigger?.isConnected && !trigger.hasAttribute("disabled"))
        trigger.focus();
      else messageElement.current?.focus();
    }
    editorWasOpen.current = editor !== null;
  }, [editor?.id, editor !== null]);

  const refresh = useCallback(async () => {
    const id = ++historyGeneration.current;
    setLoading(true);
    try {
      const records = await listKnowledgeAnswers();
      if (id === historyGeneration.current) {
        setAnswers(records);
        setRefreshPending(false);
        return records;
      }
      return null;
    } catch (failure) {
      if (id === historyGeneration.current) throw failure;
      return null;
    } finally {
      if (id === historyGeneration.current) setLoading(false);
    }
  }, []);

  // Catalog replacement invalidates reads, while typing and busy-state changes must not restart them.
  useEffect(() => {
    findGeneration.current += 1;
    if (busy === "finding") {
      operation.current = false;
      setBusy(null);
    }
    setPopup(null);
    setSources(null);
    if (editor)
      setMessage("资料已刷新；草稿和引用快照保留，保存时将重新校验原文。");
    void refresh().catch((failure) =>
      setError(`问答列表读取失败：${catalogError(failure)}`),
    );
    return () => {
      historyGeneration.current += 1;
      findGeneration.current += 1;
      popupGeneration.current += 1;
    };
  }, [products, documents, refresh]);

  const changeScope = (patch: Partial<Pick<Editor, "question" | "scope">>) => {
    findGeneration.current += 1;
    setSources(null);
    setEditor((current) =>
      current ? { ...current, ...patch, chosen: [] } : null,
    );
    setError("");
    setMessage(
      "问题或范围已变化，引用已清除；答案草稿保留，请重新查找并核对来源。",
    );
  };

  const closeEditor = () => {
    findGeneration.current += 1;
    operation.current = false;
    setBusy(null);
    setEditor(null);
    setSources(null);
    setError("");
    setMessage("");
  };

  const startEditor = (answer?: KnowledgeAnswer, trigger?: HTMLElement) => {
    editorTrigger.current = trigger ?? null;
    findGeneration.current += 1;
    const next = makeEditor(answer);
    editorInitial.current = JSON.stringify(next);
    setEditor(next);
    setSources(null);
    setError("");
    setMessage("");
    setDeleteId(null);
  };

  const find = async () => {
    if (!editor || operation.current) return;
    operation.current = true;
    const id = ++findGeneration.current;
    setBusy("finding");
    setError("");
    try {
      const found = await findAnswerSources(editor.question, editor.scope);
      if (id === findGeneration.current) {
        setSources(found.sources);
        setReachedLimit(found.reachedLimit);
        setMessage("查找完成。请核对原文后勾选引用；答案草稿未被替换。");
      }
    } catch (failure) {
      if (id === findGeneration.current)
        setError(`本地取材失败：${catalogError(failure)}`);
    } finally {
      if (id === findGeneration.current) {
        operation.current = false;
        setBusy(null);
      }
    }
  };

  const choose = (source: AnswerSource, checked: boolean) => {
    const key = referenceKey(source.reference);
    setEditor((current) =>
      current
        ? {
            ...current,
            chosen: checked
              ? [...current.chosen, { source, quote: source.text }]
              : current.chosen.filter(
                  (item) => referenceKey(item.source.reference) !== key,
                ),
          }
        : null,
    );
  };

  const refreshAfterMutation = async (success: string) => {
    setRefreshPending(true);
    setMessage(success);
    try {
      await refresh();
      return true;
    } catch (failure) {
      setError(
        `${success}列表刷新失败：${catalogError(failure)}。请只重试刷新。`,
      );
      return false;
    }
  };

  const save = (event: FormEvent) => {
    event.preventDefault();
    void persist();
  };

  const persist = async () => {
    if (!editor || operation.current) return false;
    if (!canSave) {
      setError("请填写问题和答案正文，选择产品并勾选带摘录的引用后再保存。");
      return false;
    }
    operation.current = true;
    setBusy("saving");
    setError("");
    try {
      const saved = await saveKnowledgeAnswer({
        generation: editor.generation,
        id: editor.id,
        expectedRevision: editor.revision,
        requestKey: editor.requestKey,
        question: editor.question,
        body: editor.body,
        scope: editor.scope,
        citations: editor.chosen.map(({ source, quote }) => ({
          reference: source.reference,
          fingerprint: source.fingerprint,
          quote,
        })),
      });
      findGeneration.current += 1;
      setAnswers((current) => [
        saved,
        ...current.filter((answer) => answer.id !== saved.id),
      ]);
      setEditor(null);
      setSources(null);
      setExpanded(saved.id);
      return await refreshAfterMutation("问答草稿已保存。");
    } catch (failure) {
      setError(`保存失败，草稿已保留：${catalogError(failure)}`);
      return false;
    } finally {
      operation.current = false;
      setBusy(null);
    }
  };

  const remove = async (id: number) => {
    if (operation.current) return;
    operation.current = true;
    setBusy("deleting");
    setError("");
    try {
      await deleteKnowledgeAnswer(id);
      setAnswers((current) => current.filter((answer) => answer.id !== id));
      setDeleteId(null);
      await refreshAfterMutation("问答草稿已删除，产品和资料保留。");
    } catch (failure) {
      setError(`删除失败，问答仍保留：${catalogError(failure)}`);
    } finally {
      operation.current = false;
      setBusy(null);
    }
  };

  const copy = async (answer: KnowledgeAnswer) => {
    if (operation.current || editor) return;
    operation.current = true;
    setBusy("copying");
    setError("");
    setMessage("");
    try {
      const records = await refresh();
      if (!records) return;
      const latest = records.find((record) => record.id === answer.id);
      if (!latest) throw new Error("问答已删除或列表已变化，请刷新后重试。");
      await writeText(answerCopyText(latest));
      setMessage("已核对引用状态并复制草稿，请再次核对后使用。");
    } catch (failure) {
      setError(`复制失败：${catalogError(failure)}`);
    } finally {
      operation.current = false;
      setBusy(null);
    }
  };

  const showSource = async (
    answer: KnowledgeAnswer,
    index: number,
    trigger: HTMLElement,
  ) => {
    const id = ++popupGeneration.current;
    popupTrigger.current = trigger;
    setPopup({ loading: true, data: null, error: "" });
    try {
      const data = await locateAnswerSource(answer.id, index);
      if (id === popupGeneration.current)
        setPopup({ loading: false, data, error: "" });
    } catch (failure) {
      if (id === popupGeneration.current)
        setPopup({ loading: false, data: null, error: catalogError(failure) });
    }
  };

  const visibleDocuments = editor
    ? documents.filter(
        (document) =>
          editor.scope.documentIds.includes(document.id) ||
          (document.productId !== null
            ? editor.scope.productIds.includes(document.productId)
            : editor.scope.includeGeneral),
      )
    : [];
  const missingProducts =
    editor?.scope.productIds.filter(
      (id) => !products.some((p) => p.id === id),
    ) ?? [];
  const missingDocuments =
    editor?.scope.documentIds.filter(
      (id) => !documents.some((d) => d.id === id),
    ) ?? [];
  const appendChosenQuotes = () => {
    if (!editor) return;
    const body = [
      editor.body,
      ...editor.chosen.map(
        (item, index) => `${item.quote}\n[${index + 1}] ${item.source.title}`,
      ),
    ]
      .filter(Boolean)
      .join("\n\n");
    if (body.length > 12000) {
      setError("追加会超过 12000 字符，草稿未更改。请先缩短正文或引用。");
      return;
    }
    setEditor((current) => (current ? { ...current, body } : null));
  };

  const canSave =
    editor &&
    editor.question.trim() &&
    editor.body.trim() &&
    editor.scope.productIds.length > 0 &&
    editor.chosen.length > 0 &&
    editor.chosen.every((item) => item.quote.trim());

  return (
    <div className="space-y-5">
      <Card className="shadow-none">
        <CardHeader>
          <CardTitle>产品知识问答草稿</CardTitle>
          <CardDescription className="leading-6">
            选择产品、查找并引用实际原文，再整理答案。本地查找当前不调用模型或联网；可选模型只接收你确认发送的片段，输出需人工核对。
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-3">
          <p className="text-xs leading-6 text-muted-foreground">
            产品字段是结构化事实来源；资料摘要可能不完整或互相冲突。当前只取已确认、对外可用的资料，内部备注、客户和供应商成本不在取材范围。
          </p>
          <div className="flex flex-wrap gap-2">
            <Button
              disabled={busy !== null || refreshPending}
              onClick={(event) => {
                const trigger = event.currentTarget;
                if (!editor || editor.id !== null)
                  guard(() => startEditor(undefined, trigger));
              }}
            >
              新建问答草稿
            </Button>
            <Button
              variant="outline"
              disabled={loading || busy !== null || editor !== null}
              onClick={() => {
                setError("");
                void refresh().catch((failure) =>
                  setError(catalogError(failure)),
                );
              }}
            >
              {loading
                ? "读取问答中…"
                : refreshPending
                  ? "重试刷新问答列表"
                  : "刷新问答列表"}
            </Button>
          </div>
        </CardContent>
      </Card>
      <ErrorNotice message={error} />
      {message && (
        <p
          ref={messageElement}
          tabIndex={-1}
          role="status"
          className="text-sm text-muted-foreground"
        >
          {message}
        </p>
      )}
      {editor && (
        <Card className="shadow-none">
          <CardHeader>
            <CardTitle>
              {editor.id === null ? "新建人工草稿" : "编辑人工草稿"}
            </CardTitle>
          </CardHeader>
          <CardContent>
            <form onSubmit={save} className="space-y-5">
              <fieldset disabled={busy !== null} className="min-w-0 space-y-2">
                <legend className="mb-2 text-sm font-medium">
                  选定产品（1–10 个）
                </legend>
                <div className="max-h-40 space-y-2 overflow-auto rounded-md border p-3">
                  {products.length === 0 && (
                    <p className="text-sm text-muted-foreground">
                      还没有产品，请取消草稿后先创建产品档案。
                    </p>
                  )}
                  {products.map((product) => (
                    <label
                      key={product.id}
                      className="flex items-start gap-2 break-words text-sm"
                    >
                      <Checkbox
                        checked={editor.scope.productIds.includes(product.id)}
                        disabled={
                          (product.archived ||
                            editor.scope.productIds.length >= 10) &&
                          !editor.scope.productIds.includes(product.id)
                        }
                        onChange={(event) =>
                          changeScope({
                            scope: {
                              ...editor.scope,
                              productIds: event.target.checked
                                ? [...editor.scope.productIds, product.id]
                                : editor.scope.productIds.filter(
                                    (id) => id !== product.id,
                                  ),
                            },
                          })
                        }
                      />
                      <span className="min-w-0 break-words">
                        {product.name} · {product.sku}
                        {product.archived && "（已归档）"}
                      </span>
                    </label>
                  ))}
                  {missingProducts.map((id) => (
                    <label key={id} className="flex items-center gap-2 text-sm">
                      <Checkbox
                        checked
                        onChange={() =>
                          changeScope({
                            scope: {
                              ...editor.scope,
                              productIds: editor.scope.productIds.filter(
                                (value) => value !== id,
                              ),
                            },
                          })
                        }
                      />
                      产品 #{id}（已不可用，请移除）
                    </label>
                  ))}
                </div>
              </fieldset>
              <fieldset disabled={busy !== null} className="min-w-0 space-y-2">
                <legend className="mb-2 text-sm font-medium">
                  知识资料范围
                </legend>
                <label className="flex items-center gap-2 text-sm">
                  <Checkbox
                    checked={editor.scope.includeGeneral}
                    onChange={(event) =>
                      changeScope({
                        scope: {
                          ...editor.scope,
                          includeGeneral: event.target.checked,
                        },
                      })
                    }
                  />
                  包括通用资料
                </label>
                <p className="text-xs leading-5 text-muted-foreground">
                  未勾选具体资料时，取所选产品下符合条件的当前资料；勾选后只取这些资料。产品字段仍保留。
                </p>
                <div className="max-h-40 space-y-2 overflow-auto rounded-md border p-3">
                  {visibleDocuments.map((document) => {
                    const selected = editor.scope.documentIds.includes(
                      document.id,
                    );
                    const inScope =
                      document.productId !== null
                        ? editor.scope.productIds.includes(document.productId)
                        : editor.scope.includeGeneral;
                    const unavailable =
                      !inScope ||
                      document.archived ||
                      document.deleted ||
                      document.status !== "confirmed" ||
                      document.visibility !== "public";
                    return (
                      <label
                        key={document.id}
                        className="flex items-start gap-2 text-sm"
                      >
                        <Checkbox
                          checked={selected}
                          disabled={unavailable && !selected}
                          onChange={(event) =>
                            changeScope({
                              scope: {
                                ...editor.scope,
                                documentIds: event.target.checked
                                  ? [...editor.scope.documentIds, document.id]
                                  : editor.scope.documentIds.filter(
                                      (id) => id !== document.id,
                                    ),
                              },
                            })
                          }
                        />
                        <span className="min-w-0 break-words">
                          {document.title} · v{document.version}
                          {unavailable && "（当前不能用于取材）"}
                        </span>
                      </label>
                    );
                  })}
                  {missingDocuments.map((id) => (
                    <label key={id} className="flex items-center gap-2 text-sm">
                      <Checkbox
                        checked
                        onChange={() =>
                          changeScope({
                            scope: {
                              ...editor.scope,
                              documentIds: editor.scope.documentIds.filter(
                                (value) => value !== id,
                              ),
                            },
                          })
                        }
                      />
                      资料 #{id}（已不可用，请移除）
                    </label>
                  ))}
                  {visibleDocuments.length === 0 &&
                    missingDocuments.length === 0 && (
                      <p className="text-sm text-muted-foreground">
                        所选范围没有知识资料，可以先引用产品字段。
                      </p>
                    )}
                </div>
              </fieldset>
              <Field
                id="answer-question"
                label="问题或取材关键词"
                hint="最多 500 字符。查找只匹配本地字段和资料，不代表已经回答了问题。"
              >
                <Textarea
                  id="answer-question"
                  ref={questionInput}
                  maxLength={500}
                  disabled={busy !== null}
                  value={editor.question}
                  onChange={(event) =>
                    changeScope({ question: event.target.value })
                  }
                />
              </Field>
              <Button
                type="button"
                variant="outline"
                disabled={
                  busy !== null ||
                  !editor.question.trim() ||
                  editor.scope.productIds.length === 0
                }
                onClick={() => void find()}
              >
                {busy === "finding" ? "正在本地查找…" : "本地查找来源"}
              </Button>
              {sources !== null && (
                <section className="space-y-3" aria-label="可引用来源">
                  <h3 className="text-sm font-medium">
                    取材片段 · {sources.length} 条
                  </h3>
                  {sources.length === 0 && (
                    <p className="rounded-md border border-dashed p-4 text-sm text-muted-foreground">
                      选定范围内没有匹配片段。请补充资料或调整关键词，不把无结果当作产品事实。
                    </p>
                  )}
                  {reachedLimit && (
                    <p className="text-sm text-muted-foreground">
                      仅显示前 40 个片段，请缩小关键词或资料范围。
                    </p>
                  )}
                  {sources.map((source) => {
                    const key = referenceKey(source.reference);
                    const chosen = editor.chosen.some(
                      (item) => referenceKey(item.source.reference) === key,
                    );
                    return (
                      <div
                        key={key}
                        className="space-y-2 rounded-md border p-3 text-sm"
                      >
                        <label className="flex items-start gap-2 font-medium">
                          <Checkbox
                            checked={chosen}
                            disabled={
                              busy !== null ||
                              (!chosen && editor.chosen.length >= 12)
                            }
                            onChange={(event) =>
                              choose(source, event.target.checked)
                            }
                          />
                          <span className="min-w-0 break-words">
                            引用 {source.title}
                          </span>
                        </label>
                        <p className="whitespace-pre-wrap break-words leading-6">
                          {source.text}
                        </p>
                        <p className="break-words text-xs text-muted-foreground">
                          {source.source || "未填写来源说明"} ·{" "}
                          {source.updatedAt}
                        </p>
                        {source.conflictNote && (
                          <p className="text-sm">
                            待核对说明：{source.conflictNote}
                          </p>
                        )}
                      </div>
                    );
                  })}
                </section>
              )}
              <section className="space-y-3" aria-label="已选引用">
                <h3 className="text-sm font-medium">
                  已选引用 · {editor.chosen.length}/12
                </h3>
                {editor.chosen.map((item, index) => (
                  <div
                    key={referenceKey(item.source.reference)}
                    className="min-w-0 space-y-2 break-words rounded-md border p-3"
                  >
                    <Field
                      id={`answer-quote-${index}`}
                      label={`[${index + 1}] ${item.source.title}`}
                      hint="仅可缩短原文，不可改写。解释请写在答案草稿。"
                    >
                      <Textarea
                        id={`answer-quote-${index}`}
                        maxLength={1000}
                        disabled={busy !== null}
                        value={item.quote}
                        onChange={(event) =>
                          setEditor((current) =>
                            current
                              ? {
                                  ...current,
                                  chosen: current.chosen.map((chosen, at) =>
                                    at === index
                                      ? { ...chosen, quote: event.target.value }
                                      : chosen,
                                  ),
                                }
                              : null,
                          )
                        }
                      />
                    </Field>
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      disabled={busy !== null}
                      onClick={() => choose(item.source, false)}
                    >
                      移除此引用
                    </Button>
                  </div>
                ))}
                <Button
                  type="button"
                  variant="outline"
                  disabled={busy !== null || editor.chosen.length === 0}
                  onClick={appendChosenQuotes}
                >
                  将所选原文追加到草稿
                </Button>
              </section>
              <AnswerGeneration
                context={{
                  question: editor.question,
                  scope: editor.scope,
                  citations: editor.chosen.map(({ source, quote }) => ({
                    reference: source.reference,
                    fingerprint: source.fingerprint,
                    quote,
                  })),
                }}
                catalogVersion={catalogVersion}
                // Its own request must not disable the button that started it.
                disabled={busy !== null && busy !== "generating"}
                onBusy={modelBusy}
                onAdopt={(preview) => {
                  setEditor((current) =>
                    current
                      ? {
                          ...current,
                          body: preview.body,
                          generation: preview.generation,
                        }
                      : null,
                  );
                  bodyInput.current?.focus();
                }}
              />
              {editor.generation && (
                <p className="break-words text-xs text-muted-foreground">
                  包含模型辅助内容：{editor.generation.model} · 生成时间{" "}
                  {editor.generation.generatedAt}
                  ；后续人工修改不会被重新生成覆盖。
                </p>
              )}
              <Field
                id="answer-body"
                label="答案草稿（人工编辑）"
                hint="最多 12000 字符。可人工编写或明确采用模型预览；保存只校验引用原文，不认证正文事实或商业承诺。"
              >
                <Textarea
                  id="answer-body"
                  ref={bodyInput}
                  rows={7}
                  maxLength={12000}
                  disabled={busy !== null}
                  value={editor.body}
                  onChange={(event) =>
                    setEditor((current) =>
                      current ? { ...current, body: event.target.value } : null,
                    )
                  }
                />
              </Field>
              <p className="text-xs leading-6 text-muted-foreground">
                保存为独立本地问答记录。删除原资料后引用失效，已保存的正文与引用快照仍保留，需另行删除问答。最多
                200 份、合计 5 MiB；不会自动清理。
              </p>
              <div className="flex flex-wrap gap-2">
                <Button type="submit" disabled={busy !== null || !canSave}>
                  {busy === "saving" ? "正在保存草稿…" : "保存问答草稿"}
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  disabled={busy === "saving"}
                  onClick={closeEditor}
                >
                  取消编辑
                </Button>
              </div>
            </form>
          </CardContent>
        </Card>
      )}
      <section className="space-y-3" aria-label="已保存问答">
        <h2 className="text-base font-semibold">
          已保存人工草稿 · {answers.length}
        </h2>
        {loading && (
          <p role="status" className="text-sm text-muted-foreground">
            正在读取问答…
          </p>
        )}
        {!loading && answers.length === 0 && (
          <p className="rounded-md border border-dashed p-5 text-sm text-muted-foreground">
            还没有问答草稿。选择产品和实际来源后可保存第一份。
          </p>
        )}
        {answers.map((answer) => (
          <Card key={answer.id} className="shadow-none">
            <CardContent className="space-y-3 p-4">
              <div className="flex flex-wrap items-start justify-between gap-2">
                <h3 className="min-w-0 flex-1 break-words text-sm font-medium">
                  {answer.question}
                </h3>
                <Badge variant="outline">
                  {answer.generation ? "模型辅助、人工核对草稿" : "人工草稿"} ·
                  修订 {answer.revision}
                </Badge>
              </div>
              <p className="text-xs text-muted-foreground">
                保存时间 {answer.updatedAt} · {answer.citations.length} 个引用
              </p>
              {answer.generation && (
                <p className="break-words text-xs text-muted-foreground">
                  模型 {answer.generation.model}（服务返回{" "}
                  {answer.generation.reportedModel ?? "未提供"}）· 生成时间{" "}
                  {answer.generation.generatedAt} · 后续编辑仍需核对引用
                </p>
              )}
              {answer.referenceStates.some((state) => state !== "current") && (
                <p className="text-sm">
                  存在失效或过期引用，请重新核对后使用。
                </p>
              )}
              <div className="flex flex-wrap gap-2">
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() =>
                    setExpanded(expanded === answer.id ? null : answer.id)
                  }
                >
                  {expanded === answer.id ? "收起正文与引用" : "查看正文与引用"}
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={busy !== null || refreshPending}
                  onClick={(event) => {
                    const trigger = event.currentTarget;
                    if (editor?.id !== answer.id)
                      guard(() => startEditor(answer, trigger));
                  }}
                >
                  编辑草稿
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={editor !== null || busy !== null || loading}
                  onClick={() => void copy(answer)}
                >
                  {busy === "copying" ? "复制中…" : "复制答案和引用"}
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={editor !== null || busy !== null || refreshPending}
                  onClick={() => setDeleteId(answer.id)}
                >
                  删除问答
                </Button>
              </div>
              {expanded === answer.id && (
                <div className="space-y-3">
                  <p className="whitespace-pre-wrap break-words text-sm leading-7">
                    {answer.body}
                  </p>
                  {answer.citations.map((citation, index) => (
                    <div
                      key={index}
                      className="space-y-2 rounded-md border p-3 text-sm"
                    >
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="min-w-0 break-words font-medium">
                          [{index + 1}] {citation.title}
                        </span>
                        <Badge variant="outline">
                          {referenceStateLabels[answer.referenceStates[index]]}
                        </Badge>
                      </div>
                      <p className="whitespace-pre-wrap break-words leading-6">
                        {citation.quote}
                      </p>
                      {citation.conflictNote && (
                        <p>待核对说明：{citation.conflictNote}</p>
                      )}
                      <p className="break-words text-xs text-muted-foreground">
                        {citation.source || "未填写来源说明"} · 保存时核对{" "}
                        {citation.capturedAt}
                      </p>
                      <Button
                        variant="outline"
                        size="sm"
                        onClick={(event) =>
                          void showSource(answer, index, event.currentTarget)
                        }
                      >
                        定位引用原文 [{index + 1}]
                      </Button>
                    </div>
                  ))}
                  <p className="text-xs leading-6 text-muted-foreground">
                    问答是独立的人工核对记录。删除来源不会清除这些已保存文字，引用会标记失效；可另行删除本问答。
                  </p>
                </div>
              )}
              {deleteId === answer.id && (
                <div className="space-y-2 rounded-md border border-destructive/30 p-3 text-sm">
                  <p>
                    永久删除这份问答的正文和引用快照？产品、知识资料与其他业务记录保留。
                  </p>
                  <div className="flex flex-wrap gap-2">
                    <Button
                      variant="destructive"
                      disabled={busy !== null}
                      onClick={() => void remove(answer.id)}
                    >
                      确认删除问答
                    </Button>
                    <Button
                      variant="outline"
                      disabled={busy !== null}
                      onClick={() => setDeleteId(null)}
                    >
                      取消删除
                    </Button>
                  </div>
                </div>
              )}
            </CardContent>
          </Card>
        ))}
      </section>
      <Dialog.Root
        open={popup !== null}
        onOpenChange={(open) => {
          if (!open) {
            popupGeneration.current += 1;
            setPopup(null);
          }
        }}
      >
        <Dialog.Portal>
          <Dialog.Overlay className="fixed inset-0 z-50 bg-black/50" />
          <Dialog.Content
            className="fixed left-1/2 top-1/2 z-50 max-h-[calc(100dvh-3rem)] w-[calc(100vw-3rem)] max-w-3xl -translate-x-1/2 -translate-y-1/2 flex flex-col gap-4 overflow-hidden rounded-lg border bg-background p-5 shadow-lg"
            onOpenAutoFocus={(event) => {
              event.preventDefault();
              popupClose.current?.focus();
            }}
            onCloseAutoFocus={(event) => {
              event.preventDefault();
              popupTrigger.current?.focus();
            }}
          >
            <Dialog.Title className="text-base font-semibold">
              引用原文
            </Dialog.Title>
            <Dialog.Description className="text-sm text-muted-foreground">
              核对实际来源。已删除内容不可读取；旧版本和字段变化会明确标记。
            </Dialog.Description>
            <Dialog.Close asChild>
              <Button ref={popupClose} variant="outline">
                关闭原文
              </Button>
            </Dialog.Close>
            <div className="min-h-0 space-y-4 overflow-auto">
              {popup?.loading && (
                <p role="status" className="text-sm">
                  正在读取引用原文…
                </p>
              )}
              {popup?.error && (
                <p role="alert" className="text-sm text-destructive">
                  {popup.error}
                </p>
              )}
              {popup?.data && (
                <>
                  <p className="break-words text-sm font-medium">
                    {popup.data.title} ·{" "}
                    {referenceStateLabels[popup.data.state]}
                  </p>
                  {popup.data.state !== "current" && (
                    <p className="text-sm">
                      此引用不能直接当作当前有效事实。产品字段变化时下方显示当前字段；旧资料版本显示所引历史页。
                    </p>
                  )}
                  <p className="whitespace-pre-wrap break-words rounded-md border p-3 text-sm">
                    保存时引用：{popup.data.quote}
                  </p>
                  {popup.data.text === null ? (
                    <p className="text-sm">
                      原始内容已不存在。保存的问答快照独立保留，可另行删除。
                    </p>
                  ) : (
                    <QuoteText
                      text={popup.data.text}
                      quote={popup.data.quote}
                    />
                  )}
                </>
              )}
            </div>
          </Dialog.Content>
        </Dialog.Portal>
      </Dialog.Root>
    </div>
  );
}
