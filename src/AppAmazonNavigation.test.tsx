// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { getWorkspaceStatus } from "@/lib/workspace";
import { amazonPages } from "@/components/amazon/pages";
import App from "./App";

vi.mock("@/hooks/use-daily-reminder", () => ({ useDailyReminder: () => "" }));
vi.mock("@/hooks/use-theme", () => ({
  useTheme: () => ({ dark: false, toggleTheme: vi.fn() }),
}));
vi.mock("@/lib/workspace", () => ({
  getWorkspaceStatus: vi.fn(),
  importDatabase: vi.fn(),
}));

beforeEach(() => {
  // Skip the first-launch tour; ProductTour.test.tsx covers it.
  localStorage.setItem("tradequill-tour", "done");
  vi.mocked(getWorkspaceStatus).mockRejectedValue(new Error("需要桌面环境"));
});
afterEach(cleanup);

it("groups navigation into workspace, Amazon operations and system", () => {
  render(<App />);
  const nav = screen.getByRole("navigation", { name: "主要导航" });
  const labels = (name: string) =>
    within(within(nav).getByRole("group", { name }))
      .getAllByRole("button")
      .map((button) => button.textContent);
  expect(labels("工作空间")).toEqual([
    "工作台",
    "客户管理",
    "业务管理",
    "产品与知识库",
    "AI 对话",
  ]);
  expect(labels("亚马逊运营 · 团队")).toEqual(
    amazonPages.map(({ label }) => label),
  );
  expect(labels("系统")).toEqual(["数据管理", "设置"]);
  expect(screen.getByText("客户与订单留在本机")).toBeInTheDocument();
  expect(screen.getByText("只有亚马逊运营同步到团队")).toBeInTheDocument();
});

it("shows the team space as not connected only on operations pages", async () => {
  const user = userEvent.setup();
  render(<App />);
  const header = screen.getByRole("banner");
  expect(header).toHaveTextContent("个人空间工作台本地模式");

  const entry = screen.getByRole("button", { name: "运营总览" });
  for (let index = 0; index < 7; index += 1) await user.tab(); // 跳转链接与工作空间 5 项
  expect(entry).toHaveFocus();
  await user.keyboard("{Enter}");
  expect(entry).toHaveAttribute("aria-current", "page");
  expect(header).toHaveTextContent("团队空间亚马逊运营运营总览未连接团队");
  expect(header).not.toHaveTextContent("已同步");
  expect(header).not.toHaveTextContent("本地模式");

  await user.click(screen.getByRole("button", { name: "设置" }));
  expect(header).toHaveTextContent("个人空间设置本地模式");
});

it("explains the six-step split and hard thresholds on the overview", async () => {
  const user = userEvent.setup();
  render(<App />);
  await user.click(screen.getByRole("button", { name: "运营总览" }));
  const table = screen.getByRole("table");
  expect(
    within(table)
      .getAllByRole("columnheader")
      .map((header) => header.textContent),
  ).toEqual([
    "角色",
    "① 建任务",
    "② 撒网初筛",
    "③ 选品简化表",
    "④ 选品报告",
    "⑤ 团队评审",
    "⑥ 定款前排雷",
  ]);
  const cell = (role: RegExp, step: number) =>
    within(within(table).getByRole("row", { name: role })).getAllByRole("cell")[
      step - 1
    ];
  expect(cell(/^人/, 5)).toHaveTextContent("负责人定「留 / 砍 / 待定」");
  expect(cell(/^Agent/, 2)).toHaveTextContent("领任务");
  expect(cell(/^平台/, 5)).not.toHaveTextContent("定款交接");
  expect(cell(/^平台/, 6)).toHaveTextContent("定款交接");
  expect(cell(/^数据源/, 4)).toHaveTextContent("商标人工查 USPTO");
  for (const role of [/^人/, /^Agent/, /^平台/, /^数据源/])
    expect(
      within(table).getByRole("rowheader", { name: role }),
    ).toBeInTheDocument();
  expect(screen.getByText("硬门槛先于评分")).toBeInTheDocument();
  expect(screen.getByRole("note")).toHaveTextContent("尚未实现");
});

it("opens the task board instead of a placeholder", async () => {
  const user = userEvent.setup();
  render(<App />);
  await user.click(screen.getByRole("button", { name: "任务看板" }));
  expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(
    "任务看板",
  );
  expect(screen.queryByText("任务看板尚未实现")).toBeNull();
});

it.each(
  amazonPages.filter(
    ({ id }) =>
      id !== "ops-overview" && id !== "ops-board" && id !== "ops-agents",
  ),
)("marks $label as not implemented", async ({ label }) => {
  const user = userEvent.setup();
  render(<App />);
  await user.click(screen.getByRole("button", { name: label }));
  expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(label);
  expect(screen.getByText(`${label}尚未实现`)).toBeInTheDocument();
});

it("shows agent access on the Agent 与数据源 page, not in settings", async () => {
  const user = userEvent.setup();
  render(<App />);
  await user.click(screen.getByRole("button", { name: "Agent 与数据源" }));
  expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(
    "Agent 与数据源",
  );
  expect(screen.queryByText("Agent 与数据源尚未实现")).not.toBeInTheDocument();
  expect(screen.getByText("接入与数据源设置")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "设置" }));
  expect(screen.queryByText("接入与数据源设置")).not.toBeInTheDocument();
});
