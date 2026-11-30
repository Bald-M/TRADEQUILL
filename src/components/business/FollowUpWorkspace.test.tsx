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
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  setFollowUpTaskCompleted,
  type BusinessSnapshot,
} from "@/lib/business";
import { FollowUpWorkspace } from "./FollowUpWorkspace";

vi.mock("@/lib/business", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/business")>();
  return { ...actual, setFollowUpTaskCompleted: vi.fn() };
});

const mockedSetFollowUpTaskCompleted = vi.mocked(setFollowUpTaskCompleted);

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  mockedSetFollowUpTaskCompleted.mockReset();
});

const snapshot: BusinessSnapshot = {
  customers: [
    {
      id: 10,
      name: "Alice",
      company: "",
      email: "",
      phone: "",
      country: "",
      source: "",
      notes: "",
      createdAt: "",
      updatedAt: "",
    },
  ],
  inquiries: [],
  quotes: [],
  samples: [],
  tasks: [
    {
      id: 1,
      customerId: 10,
      inquiryId: null,
      dueAt: "2026-09-28T09:00",
      content: "Cross-day follow-up",
      completed: false,
      completedAt: null,
      createdAt: "",
      updatedAt: "",
    },
  ],
};

function deferred() {
  let resolve!: () => void;
  let reject!: (error: Error) => void;
  const promise = new Promise<void>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

const twoTaskSnapshot: BusinessSnapshot = {
  ...snapshot,
  tasks: [
    { ...snapshot.tasks[0], id: 1, content: "Task A" },
    { ...snapshot.tasks[0], id: 2, content: "Task B" },
  ],
};

function taskToggle(content: string, index = 0) {
  const row = screen.getAllByText(content)[index].closest("article")!;
  return within(row).getByRole("button", { name: /标记为/ });
}

describe("FollowUpWorkspace", () => {
  it("reclassifies tasks when an open app crosses the local date boundary", () => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 8, 27, 23, 59));
    render(
      <FollowUpWorkspace
        snapshot={snapshot}
        refresh={vi.fn()}
        reminderMessage=""
        openCustomers={vi.fn()}
      />,
    );

    const todayCard = screen
      .getAllByText("今日待办")[1]
      .closest<HTMLElement>('[data-slot="card"]');
    expect(todayCard).not.toBeNull();
    expect(within(todayCard!).getByText("今天没有待办。")).toBeInTheDocument();

    act(() => {
      vi.setSystemTime(new Date(2026, 8, 28, 0, 1));
      vi.advanceTimersByTime(60 * 1000);
    });

    expect(
      within(todayCard!).getByText("Cross-day follow-up"),
    ).toBeInTheDocument();
  });

  it("keeps each task locked until its own write finishes (A→B→A)", async () => {
    const writes = new Map([
      [1, deferred()],
      [2, deferred()],
    ]);
    mockedSetFollowUpTaskCompleted.mockImplementation(
      (id) => writes.get(id)!.promise,
    );
    const refresh = vi.fn().mockResolvedValue(undefined);
    const view = render(
      <FollowUpWorkspace
        snapshot={twoTaskSnapshot}
        refresh={refresh}
        reminderMessage=""
        openCustomers={vi.fn()}
      />,
    );

    fireEvent.click(taskToggle("Task A"));
    fireEvent.click(taskToggle("Task B"));
    fireEvent.click(taskToggle("Task A"));
    expect(mockedSetFollowUpTaskCompleted.mock.calls).toEqual([
      [1, true],
      [2, true],
    ]);

    await act(async () => writes.get(2)!.reject(new Error("disk busy")));
    expect(screen.getByRole("alert")).toHaveTextContent(
      "「Task B」：disk busy",
    );
    expect(taskToggle("Task A")).toBeDisabled();
    expect(taskToggle("Task B")).toBeEnabled();
    fireEvent.click(taskToggle("Task A"));
    expect(mockedSetFollowUpTaskCompleted).toHaveBeenCalledTimes(2);

    await act(async () => writes.get(1)!.resolve());
    expect(refresh).toHaveBeenCalledOnce();
    expect(taskToggle("Task A")).toBeDisabled();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "「Task B」：disk busy",
    );

    view.rerender(
      <FollowUpWorkspace
        snapshot={{
          ...twoTaskSnapshot,
          tasks: [
            { ...twoTaskSnapshot.tasks[0], completed: true },
            twoTaskSnapshot.tasks[1],
          ],
        }}
        refresh={refresh}
        reminderMessage=""
        openCustomers={vi.fn()}
      />,
    );
    expect(taskToggle("Task A")).toBeEnabled();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "「Task B」：disk busy",
    );
  });

  it("recovers when a late refresh fails after another refresh already succeeded", async () => {
    mockedSetFollowUpTaskCompleted.mockResolvedValue();
    const refreshA = deferred();
    const refreshB = deferred();
    const refresh = vi
      .fn()
      .mockReturnValueOnce(refreshA.promise)
      .mockReturnValueOnce(refreshB.promise)
      .mockResolvedValue(undefined);
    const props = { refresh, reminderMessage: "", openCustomers: vi.fn() };
    const bothCompleted = {
      ...twoTaskSnapshot,
      tasks: twoTaskSnapshot.tasks.map((task) => ({
        ...task,
        completed: true,
      })),
    };
    const view = render(
      <FollowUpWorkspace snapshot={twoTaskSnapshot} {...props} />,
    );

    await act(async () => fireEvent.click(taskToggle("Task A")));
    await act(async () => fireEvent.click(taskToggle("Task B")));
    await act(async () => refreshB.resolve());
    view.rerender(<FollowUpWorkspace snapshot={bothCompleted} {...props} />);
    expect(taskToggle("Task A")).toBeEnabled();

    await act(async () => refreshA.reject(new Error("io")));
    expect(screen.getByRole("alert")).toHaveTextContent(
      "「Task A」任务状态已更新，但界面刷新失败：io",
    );
    expect(taskToggle("Task B")).toBeDisabled();

    await act(async () =>
      fireEvent.click(screen.getByRole("button", { name: "重试刷新" })),
    );
    expect(refresh).toHaveBeenCalledTimes(3);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(taskToggle("Task A")).toBeEnabled();
    expect(taskToggle("Task B")).toBeEnabled();
    expect(mockedSetFollowUpTaskCompleted).toHaveBeenCalledTimes(2);
  });

  it("shares a task's in-progress state between its group and the calendar", () => {
    const write = deferred();
    mockedSetFollowUpTaskCompleted.mockReturnValue(write.promise);
    render(
      <FollowUpWorkspace
        snapshot={twoTaskSnapshot}
        refresh={vi.fn()}
        reminderMessage=""
        openCustomers={vi.fn()}
      />,
    );
    const calendar = screen
      .getByText("按日期查看")
      .closest<HTMLElement>('[data-slot="card"]')!;
    fireEvent.change(
      within(calendar).getByRole("textbox", { name: "日历日期" }),
      { target: { value: "2026-09-28" } },
    );
    expect(screen.getAllByText("Task A")).toHaveLength(2);

    fireEvent.click(taskToggle("Task A", 1));
    expect(taskToggle("Task A", 0)).toBeDisabled();
    expect(taskToggle("Task A", 1)).toBeDisabled();
    expect(taskToggle("Task B", 0)).toBeEnabled();
    fireEvent.click(taskToggle("Task A", 0));
    expect(mockedSetFollowUpTaskCompleted).toHaveBeenCalledOnce();
  });

  it("offers refresh recovery after a task status write commits", async () => {
    const refresh = vi
      .fn()
      .mockRejectedValueOnce(new Error("refresh failed"))
      .mockResolvedValueOnce(undefined);
    mockedSetFollowUpTaskCompleted.mockResolvedValue();
    render(
      <FollowUpWorkspace
        snapshot={snapshot}
        refresh={refresh}
        reminderMessage=""
        openCustomers={vi.fn()}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "标记为已完成" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "任务状态已更新，但界面刷新失败：refresh failed",
    );
    expect(mockedSetFollowUpTaskCompleted).toHaveBeenCalledOnce();
    expect(screen.getByRole("button", { name: "标记为已完成" })).toBeDisabled();

    fireEvent.click(screen.getByRole("button", { name: "重试刷新" }));
    await waitFor(() => expect(refresh).toHaveBeenCalledTimes(2));
    expect(mockedSetFollowUpTaskCompleted).toHaveBeenCalledOnce();
  });
});

it("filters an exact local date and shows no tasks for empty or partial dates", () => {
  render(
    <FollowUpWorkspace
      snapshot={snapshot}
      refresh={vi.fn()}
      reminderMessage=""
      openCustomers={vi.fn()}
    />,
  );
  const calendar = screen
    .getByText("按日期查看")
    .closest<HTMLElement>('[data-slot="card"]')!;
  const input = within(calendar).getByRole("textbox", { name: "日历日期" });
  for (const value of ["", "2026-09", "2026-09-27", "2026-02-30"]) {
    fireEvent.change(input, { target: { value } });
    expect(
      within(calendar).queryByText("Cross-day follow-up"),
    ).not.toBeInTheDocument();
  }
  fireEvent.change(input, { target: { value: "2026-09-28" } });
  expect(within(calendar).getByText("Cross-day follow-up")).toBeInTheDocument();
});
