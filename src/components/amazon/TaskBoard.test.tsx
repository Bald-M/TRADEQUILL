// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import * as api from "@/lib/amazon-ops";
import type { BoardCard } from "@/lib/amazon-ops";
import { chooseSelectOption } from "@/test/select";
import { TaskBoard } from "./TaskBoard";

vi.mock("@/lib/amazon-ops", async (original) => ({
  ...(await original<typeof import("@/lib/amazon-ops")>()),
  listBoard: vi.fn(),
  estimateQuota: vi.fn(),
  createSelectionTask: vi.fn(),
  actOnTask: vi.fn(),
}));

function card(overrides: Partial<BoardCard> = {}): BoardCard {
  return {
    id: "t1",
    title: "类目节点：Kitchen",
    input: { source: "category", value: "Kitchen" },
    status: "pending",
    hold: null,
    exception: null,
    holdNote: null,
    assignee: null,
    agent: null,
    version: 1,
    updatedBy: "human:local",
    updatedAt: "2026-12-10T08:00:00.000Z",
    candidates: 0,
    p2Pending: 0,
    ...overrides,
  };
}

function column(name: string) {
  return screen
    .getByRole("region", { name: "任务看板" })
    .querySelector(
      `section[aria-labelledby="board-column-${name}"]`,
    ) as HTMLElement;
}

beforeEach(() => {
  vi.mocked(api.estimateQuota).mockResolvedValue({
    kind: "unavailable",
    reason: "2026-12-10 没有已生效的参数 selection.quotaEstimate/category",
  });
});
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});

it("shows loading, then a failure with retry, then the empty board", async () => {
  const user = userEvent.setup();
  vi.mocked(api.listBoard)
    .mockRejectedValueOnce("运营数据操作失败，请重试。")
    .mockResolvedValueOnce([]);
  render(<TaskBoard />);
  expect(screen.getByRole("status")).toHaveTextContent("正在读取任务看板");
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "读取任务看板失败：运营数据操作失败",
  );
  await user.click(screen.getByRole("button", { name: "重试" }));
  expect(await screen.findByText(/还没有选品任务/)).toBeInTheDocument();
});

it("keeps the last board when a refresh fails, without doubling the full stop", async () => {
  const user = userEvent.setup();
  vi.mocked(api.listBoard)
    .mockResolvedValueOnce([card({ id: "a" })])
    .mockRejectedValueOnce("运营数据操作失败，请重试。");
  render(<TaskBoard />);
  await screen.findByRole("region", { name: "任务看板" });
  await user.click(screen.getByRole("button", { name: "刷新" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    /^刷新失败：运营数据操作失败，请重试。下面是上次读取的内容。$/,
  );
  expect(screen.getByRole("region", { name: "任务看板" })).toBeInTheDocument();
});

it("lays tasks out by status, with exceptions and cancellations in their own columns", async () => {
  vi.mocked(api.listBoard).mockResolvedValue([
    card({ id: "a", input: { source: "keyword", value: "baking mat" } }),
    card({ id: "b", status: "screening", hold: "paused", p2Pending: 2 }),
    card({
      id: "c",
      status: "pricing",
      hold: "exception",
      exception: "rateExpired",
      holdNote: "头程报价已过期",
      input: { source: "asin", value: "B0ABC12345" },
    }),
    card({ id: "d", status: "reviewing", hold: "cancelled" }),
    card({ id: "e", status: "kept" }),
  ]);
  render(<TaskBoard />);
  await screen.findByRole("region", { name: "任务看板" });
  const headings = within(screen.getByRole("region", { name: "任务看板" }))
    .getAllByRole("heading", { level: 2 })
    .map((h) => h.firstChild?.textContent);
  expect(headings).toEqual([
    "待领取",
    "初筛中",
    "待补价",
    "简化表完成",
    "报告生成中",
    "待评审",
    "已留",
    "已砍",
    "待定",
    "排雷中",
    "定款",
    "异常",
    "已取消",
  ]);
  expect(column("pending")).toHaveTextContent("baking mat");
  expect(column("screening")).toHaveTextContent("已暂停");
  expect(column("screening")).toHaveTextContent("P2 待判定 2");
  const exception = column("exception");
  expect(exception).toHaveTextContent("费率过期");
  expect(exception).toHaveTextContent("原状态：待补价");
  expect(exception).toHaveTextContent("头程报价已过期");
  expect(exception).toHaveTextContent("产品 · 竞品 ASIN");
  expect(column("pricing")).toHaveTextContent("暂无");
  expect(column("cancelled")).toHaveTextContent("原状态：待评审");
  expect(
    within(column("cancelled")).queryByRole("button", { name: "取消任务" }),
  ).toBeNull();
  expect(
    within(column("pending")).queryByRole("button", { name: "重跑" }),
  ).toBeNull();
  const kept = within(column("kept"));
  expect(kept.getByRole("button", { name: "暂停" })).toBeInTheDocument();
  expect(kept.queryByRole("button", { name: "取消任务" })).toBeNull();
  expect(kept.queryByRole("button", { name: "重跑" })).toBeNull();
});

it("filters by status, assignee and agent and can clear the filters", async () => {
  vi.mocked(api.listBoard).mockResolvedValue([
    card({ id: "a", assignee: "甲", agent: "claude" }),
    card({
      id: "b",
      status: "screening",
      assignee: "乙",
      input: { source: "category", value: "Garden" },
    }),
  ]);
  const user = userEvent.setup();
  render(<TaskBoard />);
  await screen.findByRole("region", { name: "任务看板" });
  await chooseSelectOption("负责人", "乙");
  const board = screen.getByRole("region", { name: "任务看板" });
  expect(board).toHaveTextContent("Garden");
  expect(board).not.toHaveTextContent("Kitchen");
  await chooseSelectOption("Agent", "claude");
  expect(screen.getByText("没有符合筛选条件的任务。")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "清除筛选" }));
  await chooseSelectOption("类目", "Kitchen");
  await chooseSelectOption("状态", "待领取");
  expect(screen.getByRole("region", { name: "任务看板" })).toHaveTextContent(
    "Kitchen",
  );
});

it("shows the quota estimate before creating a task and validates the ASIN field", async () => {
  vi.mocked(api.listBoard).mockResolvedValue([]);
  vi.mocked(api.estimateQuota).mockImplementation(async (source) =>
    source === "asin"
      ? {
          kind: "ready",
          units: "12",
          paramId: "p1",
          paramVersion: 3,
          effectiveFrom: "2026-12-01",
        }
      : { kind: "unavailable", reason: "没有已生效的参数" },
  );
  vi.mocked(api.createSelectionTask).mockResolvedValue(undefined);
  const user = userEvent.setup();
  render(<TaskBoard />);
  await user.click(await screen.findByRole("button", { name: "新建任务" }));
  expect(await screen.findByText(/暂无法预估次数消耗/)).toBeInTheDocument();
  await user.click(screen.getByRole("radio", { name: "竞品 ASIN" }));
  expect(await screen.findByText(/预估消耗约/)).toHaveTextContent(
    "预估消耗约 12 次卖家精灵调用来自参数表第 3 版，2026-12-01起生效",
  );
  await user.click(screen.getByRole("button", { name: "创建任务" }));
  expect(screen.getByText("请填写竞品 ASIN。")).toBeInTheDocument();
  expect(api.createSelectionTask).not.toHaveBeenCalled();

  await user.type(
    screen.getByRole("textbox", { name: "竞品 ASIN" }),
    " B0ABC12345 ",
  );
  await user.type(screen.getByLabelText("指定 Agent（可选）"), "codex");
  vi.mocked(api.listBoard).mockResolvedValue([card()]);
  await user.click(screen.getByRole("button", { name: "创建任务" }));
  expect(api.createSelectionTask).toHaveBeenCalledWith({
    input: { source: "asin", value: "B0ABC12345" },
    assignee: null,
    agent: "codex",
  });
  expect(await screen.findByRole("region", { name: "任务看板" })).toBeVisible();
  expect(screen.queryByRole("button", { name: "创建任务" })).toBeNull();
});

it("keeps the form and shows the error when creating fails", async () => {
  vi.mocked(api.listBoard).mockResolvedValue([]);
  vi.mocked(api.createSelectionTask).mockRejectedValue(
    "ASIN 应为 10 位字母或数字，例如 B0XXXXXXXX。",
  );
  const user = userEvent.setup();
  render(<TaskBoard />);
  await user.click(await screen.findByRole("button", { name: "新建任务" }));
  await user.type(screen.getByRole("textbox", { name: "类目节点" }), "Kitchen");
  await user.click(screen.getByRole("button", { name: "创建任务" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("ASIN 应为");
  expect(screen.getByRole("textbox", { name: "类目节点" })).toHaveValue(
    "Kitchen",
  );
});

it("pauses, resolves exceptions, and confirms before cancelling or rerunning", async () => {
  vi.mocked(api.listBoard).mockResolvedValue([
    card({ id: "a", status: "screening" }),
    card({
      id: "b",
      status: "pricing",
      hold: "exception",
      exception: "quotaExhausted",
      version: 4,
    }),
  ]);
  vi.mocked(api.actOnTask).mockResolvedValue(undefined);
  const user = userEvent.setup();
  render(<TaskBoard />);
  await screen.findByRole("region", { name: "任务看板" });
  const screening = column("screening");
  await user.click(within(screening).getByRole("button", { name: "暂停" }));
  expect(api.actOnTask).toHaveBeenLastCalledWith(
    expect.objectContaining({ id: "a", version: 1 }),
    { action: "pause" },
  );

  await user.click(
    within(column("exception")).getByRole("button", { name: "已处理" }),
  );
  expect(api.actOnTask).toHaveBeenLastCalledWith(
    expect.objectContaining({ id: "b", version: 4 }),
    { action: "resolveException" },
  );

  await user.click(within(screening).getByRole("button", { name: "取消任务" }));
  expect(within(screening).getByRole("button", { name: "保留" })).toHaveFocus();
  await user.click(within(screening).getByRole("button", { name: "保留" }));
  expect(api.actOnTask).toHaveBeenCalledTimes(2);
  expect(
    within(screening).getByRole("button", { name: "取消任务" }),
  ).toHaveFocus();

  await user.click(within(screening).getByRole("button", { name: "重跑" }));
  expect(within(screening).getByText(/放回「待领取」/)).toBeInTheDocument();
  await user.click(within(screening).getByRole("button", { name: "确认重跑" }));
  expect(api.actOnTask).toHaveBeenLastCalledWith(
    expect.objectContaining({ id: "a" }),
    { action: "rerun" },
  );
  expect(api.listBoard).toHaveBeenCalledTimes(4);
});

it("assigns an owner and agent, and shows a stale-version error on the card", async () => {
  vi.mocked(api.listBoard).mockResolvedValue([card({ assignee: "甲" })]);
  vi.mocked(api.actOnTask).mockRejectedValueOnce(
    "记录不存在或已被更新，请刷新后重试。",
  );
  const user = userEvent.setup();
  render(<TaskBoard />);
  await screen.findByRole("region", { name: "任务看板" });
  await user.click(screen.getByRole("button", { name: "指派" }));
  const form = within(
    screen.getByRole("button", { name: "保存指派" }).closest("form")!,
  );
  const owner = form.getByLabelText("负责人");
  expect(owner).toHaveFocus();
  await user.clear(owner);
  await user.type(form.getByLabelText("指定 Agent"), "claude");
  await user.click(screen.getByRole("button", { name: "保存指派" }));
  expect(api.actOnTask).toHaveBeenCalledWith(
    expect.objectContaining({ id: "t1" }),
    { action: "assign", assignee: null, agent: "claude" },
  );
  expect(await screen.findByRole("alert")).toHaveTextContent("请刷新后重试");
  expect(form.getByLabelText("指定 Agent")).toHaveValue("claude");
  await user.click(form.getByRole("button", { name: "取消" }));
  expect(screen.getByRole("button", { name: "指派" })).toHaveFocus();
});
