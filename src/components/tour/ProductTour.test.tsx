// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { getWorkspaceStatus } from "@/lib/workspace";
import { tourSteps } from "@/components/tour/ProductTour";
import App from "@/App";

vi.mock("@/hooks/use-daily-reminder", () => ({ useDailyReminder: () => "" }));
vi.mock("@/hooks/use-theme", () => ({
  useTheme: () => ({ dark: false, toggleTheme: vi.fn() }),
}));
vi.mock("@/lib/workspace", () => ({
  getWorkspaceStatus: vi.fn(),
  importDatabase: vi.fn(),
}));

beforeEach(() => {
  localStorage.clear();
  vi.mocked(getWorkspaceStatus).mockRejectedValue(new Error("需要桌面环境"));
});
afterEach(cleanup);

it("opens on first launch and stays closed once finished", async () => {
  const user = userEvent.setup();
  const { unmount } = render(<App />);
  const dialog = screen.getByRole("dialog", { name: tourSteps[0].title });
  expect(screen.getByRole("button", { name: "下一步" })).toHaveFocus();

  for (const step of tourSteps.slice(1)) {
    await user.click(screen.getByRole("button", { name: "下一步" }));
    expect(screen.getByRole("dialog", { name: step.title })).toBeVisible();
    if (step.target)
      expect(
        document.querySelector(`[data-tour="${step.target}"]`),
      ).not.toBeNull();
  }
  expect(screen.queryByRole("button", { name: "跳过" })).toBeNull();
  await user.click(screen.getByRole("button", { name: "完成" }));
  expect(dialog).not.toBeInTheDocument();
  expect(localStorage.getItem("tradequill-tour")).toBe("done");

  unmount();
  render(<App />);
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("goes back, skips with Escape and replays from the header", async () => {
  const user = userEvent.setup();
  render(<App />);
  await user.keyboard("{ArrowRight}");
  expect(screen.getByText(`第 2 / ${tourSteps.length} 步`)).toBeVisible();
  await user.click(screen.getByRole("button", { name: "上一步" }));
  expect(screen.getByText(`第 1 / ${tourSteps.length} 步`)).toBeVisible();

  await user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(localStorage.getItem("tradequill-tour")).toBe("done");

  const trigger = screen.getByRole("button", { name: "功能导览" });
  await user.click(trigger);
  expect(
    screen.getByRole("dialog", { name: tourSteps[0].title }),
  ).toBeVisible();
  await user.click(screen.getByRole("button", { name: "跳过" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  await waitFor(() => expect(trigger).toHaveFocus());
});
