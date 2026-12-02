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

  await user.tab(); // 跳到主要内容
  const entry = screen.getByRole("button", { name: "运营总览" });
  entry.focus();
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
  expect(within(table).getAllByRole("columnheader")).toHaveLength(7);
  for (const role of [/^人/, /^Agent/, /^平台/, /^数据源/])
    expect(
      within(table).getByRole("rowheader", { name: role }),
    ).toBeInTheDocument();
  expect(screen.getByText("硬门槛先于评分")).toBeInTheDocument();
  expect(screen.getByRole("note")).toHaveTextContent("尚未实现");
});

it.each(amazonPages.slice(1))(
  "marks $label as not implemented",
  async ({ label }) => {
    const user = userEvent.setup();
    render(<App />);
    await user.click(screen.getByRole("button", { name: label }));
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(label);
    expect(screen.getByText(`${label}尚未实现`)).toBeInTheDocument();
  },
);
