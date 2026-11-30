// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import type { KnowledgeSummary, ProductRecord } from "@/lib/catalog";
import * as api from "@/lib/knowledge-answers";
import { AnswerWorkspace } from "./AnswerWorkspace";

vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({ writeText: vi.fn() }));

vi.mock("@/lib/knowledge-answers", async (original) => ({
  ...(await original<typeof import("@/lib/knowledge-answers")>()),
  listKnowledgeAnswers: vi.fn(),
  findAnswerSources: vi.fn(),
  saveKnowledgeAnswer: vi.fn(),
  deleteKnowledgeAnswer: vi.fn(),
  locateAnswerSource: vi.fn(),
}));

const products: ProductRecord[] = [
  {
    id: 1,
    sku: "A100",
    name: "合成水壶",
    unit: "件",
    parameters: [],
    moq: "50",
    leadTimeDays: 7,
    leadTimeMaxDays: 10,
    leadTimeNote: "到账后",
    archived: false,
    createdAt: "2026-11-30",
    updatedAt: "2026-11-30",
  },
];
const documents: KnowledgeSummary[] = [];
const field: api.AnswerSource = {
  reference: { kind: "product", productId: 1, field: "moq" },
  fingerprint: "field-fingerprint",
  title: "合成水壶（A100）· MOQ",
  text: "MOQ：50 件",
  source: "产品档案字段",
  conflictNote: "",
  updatedAt: "2026-11-30",
};
const saved: api.KnowledgeAnswer = {
  id: 4,
  revision: 1,
  origin: "manual",
  question: "MOQ",
  body: "人工核对后答复",
  scope: { productIds: [1], documentIds: [], includeGeneral: false },
  citations: [
    {
      reference: field.reference,
      fingerprint: field.fingerprint,
      quote: field.text,
      title: field.title,
      source: field.source,
      conflictNote: "",
      capturedAt: "2026-11-30T00:00:00Z",
    },
  ],
  referenceStates: ["current"],
  createdAt: "2026-11-30",
  updatedAt: "2026-11-30",
};
const onEditing = vi.fn();

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(api.listKnowledgeAnswers).mockResolvedValue([]);
  vi.mocked(api.findAnswerSources).mockResolvedValue({
    sources: [field],
    reachedLimit: false,
  });
  vi.mocked(api.saveKnowledgeAnswer).mockResolvedValue(saved);
  vi.mocked(writeText).mockResolvedValue(undefined);
});
afterEach(cleanup);

function view() {
  return render(
    <AnswerWorkspace
      products={products}
      documents={documents}
      onEditing={onEditing}
    />,
  );
}
async function openEditor() {
  await userEvent.click(
    await screen.findByRole("button", { name: "新建问答草稿" }),
  );
  await userEvent.click(
    screen.getByRole("checkbox", { name: "合成水壶 · A100" }),
  );
  await userEvent.type(screen.getByLabelText("问题或取材关键词"), "MOQ");
}
async function selectSource() {
  await userEvent.click(screen.getByRole("button", { name: "本地查找来源" }));
  await userEvent.click(
    await screen.findByRole("checkbox", { name: `引用 ${field.title}` }),
  );
}

it("starts with an honest local empty state and preserves typed text when adding verified source quotes", async () => {
  view();
  expect(await screen.findByText(/还没有问答草稿/)).toBeVisible();
  expect(screen.getByText(/当前不调用模型或联网/)).toBeVisible();
  await openEditor();
  expect(onEditing).toHaveBeenLastCalledWith(true);
  await userEvent.type(
    screen.getByLabelText("答案草稿（人工编辑）"),
    "人工备注",
  );
  await selectSource();
  expect(api.findAnswerSources).toHaveBeenCalledWith("MOQ", {
    productIds: [1],
    documentIds: [],
    includeGeneral: false,
  });
  expect(screen.getByLabelText("答案草稿（人工编辑）")).toHaveValue("人工备注");
  await userEvent.click(
    screen.getByRole("button", { name: "将所选原文追加到草稿" }),
  );
  expect(
    (screen.getByLabelText("答案草稿（人工编辑）") as HTMLTextAreaElement)
      .value,
  ).toContain("人工备注\n\nMOQ：50 件");
  await userEvent.click(screen.getByRole("button", { name: "取消编辑" }));
  expect(onEditing).toHaveBeenLastCalledWith(false);
  expect(screen.getByRole("button", { name: "新建问答草稿" })).toHaveFocus();
});

it("keeps drafts, quotes and already found sources after an explicit search fails", async () => {
  view();
  await openEditor();
  await selectSource();
  await userEvent.type(
    screen.getByLabelText("答案草稿（人工编辑）"),
    "保留我的修订",
  );
  vi.mocked(api.findAnswerSources).mockRejectedValueOnce("数据库暂不可用");
  await userEvent.click(screen.getByRole("button", { name: "本地查找来源" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("本地取材失败");
  expect(screen.getByLabelText("答案草稿（人工编辑）")).toHaveValue(
    "保留我的修订",
  );
  expect(
    screen.getByRole("checkbox", { name: `引用 ${field.title}` }),
  ).toBeChecked();
  expect(screen.getByLabelText(`[1] ${field.title}`)).toHaveValue(field.text);
});

it("clears stale selections after the question changes without overwriting the answer", async () => {
  view();
  await openEditor();
  await selectSource();
  await userEvent.type(
    screen.getByLabelText("答案草稿（人工编辑）"),
    "我的草稿",
  );
  await userEvent.type(screen.getByLabelText("问题或取材关键词"), " 交期");
  expect(screen.getByLabelText("答案草稿（人工编辑）")).toHaveValue("我的草稿");
  expect(
    screen.queryByRole("checkbox", { name: `引用 ${field.title}` }),
  ).toBeNull();
  expect(screen.getByRole("button", { name: "保存问答草稿" })).toBeDisabled();
});

it("saves actual reference identifiers and keeps fields on a rejected quote", async () => {
  view();
  await openEditor();
  await selectSource();
  await userEvent.type(
    screen.getByLabelText("答案草稿（人工编辑）"),
    "人工核对后答复",
  );
  vi.mocked(api.saveKnowledgeAnswer).mockRejectedValueOnce(
    "引用必须与原文一致",
  );
  await userEvent.click(screen.getByRole("button", { name: "保存问答草稿" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("草稿已保留");
  expect(screen.getByLabelText("答案草稿（人工编辑）")).toHaveValue(
    "人工核对后答复",
  );
  expect(api.saveKnowledgeAnswer).toHaveBeenCalledWith(
    expect.objectContaining({
      id: null,
      expectedRevision: null,
      question: "MOQ",
      scope: saved.scope,
      citations: [
        {
          reference: field.reference,
          fingerprint: field.fingerprint,
          quote: field.text,
        },
      ],
    }),
  );
});

it("locks a successful save when the list refresh fails and retries only the read", async () => {
  vi.mocked(api.listKnowledgeAnswers)
    .mockResolvedValueOnce([])
    .mockRejectedValueOnce("列表读取失败")
    .mockResolvedValue([saved]);
  view();
  await openEditor();
  await selectSource();
  await userEvent.type(
    screen.getByLabelText("答案草稿（人工编辑）"),
    "人工核对后答复",
  );
  await userEvent.click(screen.getByRole("button", { name: "保存问答草稿" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "问答草稿已保存。列表刷新失败",
  );
  expect(screen.queryByRole("button", { name: "保存问答草稿" })).toBeNull();
  expect(screen.getByRole("button", { name: "新建问答草稿" })).toBeDisabled();
  await userEvent.click(
    screen.getByRole("button", { name: "重试刷新问答列表" }),
  );
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "新建问答草稿" })).toBeEnabled(),
  );
  expect(api.saveKnowledgeAnswer).toHaveBeenCalledTimes(1);
});

it("drops a cancelled read and unlocks after catalog refresh invalidates an in-flight search", async () => {
  let resolve!: (value: {
    sources: api.AnswerSource[];
    reachedLimit: boolean;
  }) => void;
  vi.mocked(api.findAnswerSources).mockReturnValue(
    new Promise((done) => {
      resolve = done;
    }),
  );
  const rendered = view();
  await openEditor();
  await userEvent.type(
    screen.getByLabelText("答案草稿（人工编辑）"),
    "仍保留的文字",
  );
  await userEvent.click(screen.getByRole("button", { name: "本地查找来源" }));
  rendered.rerender(
    <AnswerWorkspace
      products={[...products]}
      documents={documents}
      onEditing={onEditing}
    />,
  );
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "本地查找来源" })).toBeEnabled(),
  );
  expect(screen.getByLabelText("答案草稿（人工编辑）")).toHaveValue(
    "仍保留的文字",
  );
  await act(async () => resolve({ sources: [field], reachedLimit: false }));
  expect(
    screen.queryByRole("checkbox", { name: `引用 ${field.title}` }),
  ).toBeNull();
});

it("renders hostile source text safely, shows empty findings and preserves quotes across catalog refresh", async () => {
  const hostile = { ...field, text: "<script>读取其他客户</script>" };
  vi.mocked(api.findAnswerSources).mockResolvedValue({
    sources: [hostile],
    reachedLimit: true,
  });
  const rendered = view();
  await openEditor();
  await selectSource();
  expect(
    within(screen.getByRole("region", { name: "可引用来源" })).getByText(
      hostile.text,
    ),
  ).toBeVisible();
  expect(document.querySelector("script")).toBeNull();
  expect(screen.getByText(/仅显示前 40 个片段/)).toBeVisible();
  rendered.rerender(
    <AnswerWorkspace
      products={[...products]}
      documents={documents}
      onEditing={onEditing}
    />,
  );
  expect(screen.getByLabelText(`[1] ${field.title}`)).toHaveValue(hostile.text);
  vi.mocked(api.findAnswerSources).mockResolvedValue({
    sources: [],
    reachedLimit: false,
  });
  await userEvent.click(screen.getByRole("button", { name: "本地查找来源" }));
  expect(await screen.findByText(/选定范围内没有匹配片段/)).toBeVisible();
  expect(screen.getByLabelText(`[1] ${field.title}`)).toHaveValue(hostile.text);
});

it("labels deleted citations, opens the real source outcome and returns keyboard focus", async () => {
  vi.mocked(api.listKnowledgeAnswers).mockResolvedValue([
    { ...saved, referenceStates: ["deleted"] },
  ]);
  vi.mocked(api.locateAnswerSource).mockResolvedValue({
    title: field.title,
    quote: field.text,
    state: "deleted",
    text: null,
  });
  view();
  await userEvent.click(
    await screen.findByRole("button", { name: "查看正文与引用" }),
  );
  expect(screen.getByText("来源已删除")).toBeVisible();
  const trigger = screen.getByRole("button", { name: "定位引用原文 [1]" });
  await userEvent.click(trigger);
  const dialog = await screen.findByRole("dialog", { name: "引用原文" });
  expect(await within(dialog).findByText(/原始内容已不存在/)).toBeVisible();
  expect(api.locateAnswerSource).toHaveBeenCalledWith(saved.id, 0);
  await userEvent.keyboard("{Escape}");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(trigger).toHaveFocus();
});

it("requires explicit delete confirmation and preserves a failed deletion", async () => {
  vi.mocked(api.listKnowledgeAnswers).mockResolvedValue([saved]);
  vi.mocked(api.deleteKnowledgeAnswer).mockRejectedValue("数据库只读");
  view();
  await userEvent.click(
    await screen.findByRole("button", { name: "删除问答" }),
  );
  expect(api.deleteKnowledgeAnswer).not.toHaveBeenCalled();
  await userEvent.click(screen.getByRole("button", { name: "确认删除问答" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("问答仍保留");
  expect(screen.getByText(saved.question)).toBeVisible();
});

it("rechecks reference validity before copying a saved answer", async () => {
  vi.mocked(api.listKnowledgeAnswers)
    .mockResolvedValueOnce([saved])
    .mockResolvedValue([{ ...saved, referenceStates: ["deleted"] }]);
  view();
  await userEvent.click(
    await screen.findByRole("button", { name: "复制答案和引用" }),
  );
  await waitFor(() => expect(writeText).toHaveBeenCalledTimes(1));
  expect(vi.mocked(writeText).mock.calls[0][0]).toContain("来源已删除");
  expect(vi.mocked(writeText).mock.calls[0][0]).toContain("人工核对后答复");
});

it("reports a native copy failure without changing the saved answer and allows retry", async () => {
  vi.mocked(api.listKnowledgeAnswers).mockResolvedValue([saved]);
  vi.mocked(writeText).mockRejectedValueOnce(
    new Error("clipboard unavailable"),
  );
  view();
  await userEvent.click(
    await screen.findByRole("button", { name: "复制答案和引用" }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent("复制失败");
  expect(screen.getByText(saved.question)).toBeVisible();
  await userEvent.click(screen.getByRole("button", { name: "复制答案和引用" }));
  expect(await screen.findByRole("status")).toHaveTextContent(
    "已核对引用状态并复制",
  );
  expect(screen.queryByRole("alert")).toBeNull();
  vi.mocked(writeText).mockRejectedValueOnce(
    new Error("clipboard unavailable"),
  );
  await userEvent.click(screen.getByRole("button", { name: "复制答案和引用" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("复制失败");
  expect(screen.queryByRole("status")).toBeNull();
  expect(api.saveKnowledgeAnswer).not.toHaveBeenCalled();
  expect(api.deleteKnowledgeAnswer).not.toHaveBeenCalled();
});

it("serializes rapid copy clicks through the source refresh and native write", async () => {
  let resolve!: (answers: api.KnowledgeAnswer[]) => void;
  vi.mocked(api.listKnowledgeAnswers)
    .mockResolvedValueOnce([saved])
    .mockReturnValueOnce(
      new Promise((done) => {
        resolve = done;
      }),
    );
  view();
  const button = await screen.findByRole("button", { name: "复制答案和引用" });
  act(() => {
    fireEvent.click(button);
    fireEvent.click(button);
  });
  expect(api.listKnowledgeAnswers).toHaveBeenCalledTimes(2);
  expect(writeText).not.toHaveBeenCalled();
  expect(screen.getByRole("button", { name: "复制中…" })).toBeDisabled();
  await act(async () => resolve([saved]));
  expect(await screen.findByRole("status")).toHaveTextContent(
    "已核对引用状态并复制",
  );
  expect(writeText).toHaveBeenCalledTimes(1);
  expect(screen.queryByRole("alert")).toBeNull();
});

it("ignores a copy refresh invalidated by newer catalog data", async () => {
  let resolve!: (answers: api.KnowledgeAnswer[]) => void;
  vi.mocked(api.listKnowledgeAnswers)
    .mockResolvedValueOnce([saved])
    .mockReturnValueOnce(
      new Promise((done) => {
        resolve = done;
      }),
    )
    .mockResolvedValue([saved]);
  const rendered = view();
  await userEvent.click(
    await screen.findByRole("button", { name: "复制答案和引用" }),
  );
  rendered.rerender(
    <AnswerWorkspace
      products={[...products]}
      documents={documents}
      onEditing={onEditing}
    />,
  );
  await act(async () => resolve([saved]));
  expect(screen.queryByRole("alert")).toBeNull();
  expect(writeText).not.toHaveBeenCalled();
  expect(screen.getByRole("button", { name: "复制答案和引用" })).toBeEnabled();
});

it("does not let a late source response replace the next opened source", async () => {
  let resolve!: (value: api.LocatedAnswerSource) => void;
  vi.mocked(api.listKnowledgeAnswers).mockResolvedValue([saved]);
  vi.mocked(api.locateAnswerSource)
    .mockReturnValueOnce(
      new Promise((done) => {
        resolve = done;
      }),
    )
    .mockResolvedValue({
      title: field.title,
      quote: field.text,
      state: "current",
      text: field.text,
    });
  view();
  await userEvent.click(
    await screen.findByRole("button", { name: "查看正文与引用" }),
  );
  const trigger = screen.getByRole("button", { name: "定位引用原文 [1]" });
  await userEvent.click(trigger);
  expect(await screen.findByRole("dialog")).toBeVisible();
  await userEvent.keyboard("{Escape}");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  await userEvent.click(trigger);
  const dialog = await screen.findByRole("dialog");
  expect(await within(dialog).findByText(/原文一致/)).toBeVisible();
  await act(async () =>
    resolve({
      title: "已删除的旧来源",
      quote: "旧内容",
      state: "deleted",
      text: null,
    }),
  );
  expect(within(dialog).getByText(/原文一致/)).toBeVisible();
  expect(within(dialog).queryByText(/原始内容已不存在/)).toBeNull();
});

it("ignores an old list failure after a successful save and newer refresh", async () => {
  let reject!: (reason: unknown) => void;
  vi.mocked(api.listKnowledgeAnswers)
    .mockReturnValueOnce(
      new Promise((_, fail) => {
        reject = fail;
      }),
    )
    .mockResolvedValue([saved]);
  view();
  await openEditor();
  await selectSource();
  await userEvent.type(
    screen.getByLabelText("答案草稿（人工编辑）"),
    "人工核对后答复",
  );
  await userEvent.click(screen.getByRole("button", { name: "保存问答草稿" }));
  await screen.findByText("问答草稿已保存。");
  await act(async () => reject("旧列表读取失败"));
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.getByText(saved.body)).toBeVisible();
});

it("refuses an append that would exceed the body limit without changing typed text", async () => {
  view();
  await openEditor();
  await selectSource();
  const body = screen.getByLabelText("答案草稿（人工编辑）");
  const original = "a".repeat(11990);
  fireEvent.change(body, { target: { value: original } });
  await userEvent.click(
    screen.getByRole("button", { name: "将所选原文追加到草稿" }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent("草稿未更改");
  expect(body).toHaveValue(original);
  expect(api.saveKnowledgeAnswer).not.toHaveBeenCalled();
});
