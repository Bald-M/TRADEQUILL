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
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  appendSampleProgress,
  saveInquiry,
  saveSample,
  setFollowUpTaskCompleted,
  updateSampleShipment,
  type BusinessSnapshot,
  type InquiryRecord,
  type SampleRecord,
} from "@/lib/business";
import { CustomerWorkspace } from "./CustomerWorkspace";
import { chooseSelectOption } from "@/test/select";

vi.mock("@/lib/business", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/business")>();
  return {
    ...actual,
    appendSampleProgress: vi.fn(),
    saveInquiry: vi.fn(),
    saveSample: vi.fn(),
    setFollowUpTaskCompleted: vi.fn(),
    updateSampleShipment: vi.fn(),
  };
});

const mockedSaveInquiry = vi.mocked(saveInquiry);
const mockedSetFollowUpTaskCompleted = vi.mocked(setFollowUpTaskCompleted);

afterEach(() => {
  cleanup();
  mockedSaveInquiry.mockReset();
  mockedSetFollowUpTaskCompleted.mockReset();
  vi.mocked(appendSampleProgress).mockReset();
  vi.mocked(saveSample).mockReset();
  vi.mocked(updateSampleShipment).mockReset();
});

const inquiries: InquiryRecord[] = [
  {
    id: 1,
    customerId: 10,
    receivedOn: "2026-09-28",
    content: "New inquiry",
    source: "展会",
    country: "德国",
    products: ["Widget A"],
    stage: "new",
    createdAt: "",
    updatedAt: "",
  },
  {
    id: 2,
    customerId: 10,
    receivedOn: "2026-09-27",
    content: "Quoted inquiry",
    source: "网站",
    country: "法国",
    products: ["Widget B"],
    stage: "quoted",
    createdAt: "",
    updatedAt: "",
  },
];

const snapshot: BusinessSnapshot = {
  customers: [
    {
      id: 10,
      name: "Alice",
      company: "Example Ltd",
      email: "alice@example.com",
      phone: "",
      country: "德国",
      source: "展会",
      notes: "",
      createdAt: "",
      updatedAt: "",
    },
  ],
  inquiries,
  quotes: [],
  samples: [],
  tasks: [],
};

describe("CustomerWorkspace", () => {
  it("applies inquiry filters to both the customer list and detail history", async () => {
    render(<CustomerWorkspace snapshot={snapshot} refresh={vi.fn()} />);

    await chooseSelectOption("按跟进阶段筛选", "已报价");

    expect(screen.getByText("Quoted inquiry")).toBeInTheDocument();
    expect(screen.queryByText("New inquiry")).not.toBeInTheDocument();
  });

  it("combines all four filters and restores empty values when cleared", async () => {
    render(<CustomerWorkspace snapshot={snapshot} refresh={vi.fn()} />);

    await chooseSelectOption("按询盘来源筛选", "网站");
    await chooseSelectOption("按国家或地区筛选", "法国");
    await chooseSelectOption("按意向产品筛选", "Widget B");
    await chooseSelectOption("按跟进阶段筛选", "已报价");
    expect(screen.getByText("Quoted inquiry")).toBeInTheDocument();
    expect(screen.queryByText("New inquiry")).not.toBeInTheDocument();

    await chooseSelectOption("按意向产品筛选", "Widget A");
    expect(screen.getByText("没有符合组合筛选的客户。")).toBeInTheDocument();
    expect(screen.queryByText("Quoted inquiry")).not.toBeInTheDocument();
    fireEvent.click(screen.getAllByRole("button", { name: "清除筛选" })[0]);

    expect(
      screen.getByRole("combobox", { name: "按询盘来源筛选" }),
    ).toHaveTextContent("全部来源");
    expect(
      screen.getByRole("combobox", { name: "按国家或地区筛选" }),
    ).toHaveTextContent("全部国家或地区");
    expect(
      screen.getByRole("combobox", { name: "按意向产品筛选" }),
    ).toHaveTextContent("全部产品");
    expect(
      screen.getByRole("combobox", { name: "按跟进阶段筛选" }),
    ).toHaveTextContent("全部阶段");
    expect(screen.getByText("New inquiry")).toBeInTheDocument();
    expect(screen.getByText("Quoted inquiry")).toBeInTheDocument();
  });

  it("remounts the editor when switching between records", () => {
    render(<CustomerWorkspace snapshot={snapshot} refresh={vi.fn()} />);

    fireEvent.click(
      screen.getByRole("button", { name: "编辑 2026-09-28 询盘" }),
    );
    expect(screen.getByLabelText("询盘内容 *")).toHaveValue("New inquiry");

    fireEvent.click(
      screen.getByRole("button", { name: "编辑 2026-09-27 询盘" }),
    );
    expect(screen.getByLabelText("询盘内容 *")).toHaveValue("Quoted inquiry");
  });

  it("closes an editor when filtering selects a different customer", async () => {
    const switchedSnapshot: BusinessSnapshot = {
      ...snapshot,
      customers: [
        ...snapshot.customers,
        {
          ...snapshot.customers[0],
          id: 20,
          name: "Bob",
          company: "Second Ltd",
        },
      ],
      inquiries: [
        ...snapshot.inquiries,
        {
          ...snapshot.inquiries[0],
          id: 3,
          customerId: 20,
          content: "Sampling inquiry",
          stage: "sampling",
        },
      ],
    };
    render(<CustomerWorkspace snapshot={switchedSnapshot} refresh={vi.fn()} />);
    fireEvent.click(
      screen.getByRole("button", { name: "编辑 2026-09-28 询盘" }),
    );
    expect(screen.getByLabelText("询盘内容 *")).toHaveValue("New inquiry");

    await chooseSelectOption("按跟进阶段筛选", "样品中");

    await waitFor(() =>
      expect(screen.queryByLabelText("询盘内容 *")).not.toBeInTheDocument(),
    );
    expect(screen.getByText("Sampling inquiry")).toBeInTheDocument();
  });

  it("keeps an edited inquiry bound to its record when filters hide it", async () => {
    const refresh = vi.fn().mockResolvedValue(undefined);
    mockedSaveInquiry.mockResolvedValue();
    render(<CustomerWorkspace snapshot={snapshot} refresh={refresh} />);
    fireEvent.click(
      screen.getByRole("button", { name: "编辑 2026-09-28 询盘" }),
    );
    expect(screen.getByLabelText("询盘内容 *")).toHaveValue("New inquiry");

    await chooseSelectOption("按跟进阶段筛选", "已报价");

    expect(screen.getByLabelText("询盘内容 *")).toHaveValue("New inquiry");
    fireEvent.click(screen.getByRole("button", { name: "保存询盘" }));

    await waitFor(() =>
      expect(mockedSaveInquiry).toHaveBeenCalledWith(
        expect.objectContaining({ id: 1, content: "New inquiry" }),
      ),
    );
  });

  it("keeps each task locked until its own write finishes (A→B→A)", async () => {
    const task = {
      customerId: 10,
      inquiryId: null,
      dueAt: "2026-09-29T10:00",
      completed: false,
      completedAt: null,
      createdAt: "",
      updatedAt: "",
    };
    const taskSnapshot: BusinessSnapshot = {
      ...snapshot,
      tasks: [
        { ...task, id: 7, content: "Task A" },
        { ...task, id: 8, content: "Task B" },
      ],
    };
    const writes = new Map<number, { resolve: () => void }>();
    mockedSetFollowUpTaskCompleted.mockImplementation(
      (id) =>
        new Promise<void>((resolve) => {
          writes.set(id, { resolve });
        }),
    );
    const refresh = vi.fn().mockResolvedValue(undefined);
    const view = render(
      <CustomerWorkspace snapshot={taskSnapshot} refresh={refresh} />,
    );
    fireEvent.click(screen.getByRole("tab", { name: /跟进/ }));
    const toggle = (content: string) =>
      within(screen.getByText(content).closest("article")!).getByRole(
        "button",
        { name: /标记为/ },
      );

    fireEvent.click(toggle("Task A"));
    fireEvent.click(toggle("Task B"));
    fireEvent.click(toggle("Task A"));
    expect(mockedSetFollowUpTaskCompleted.mock.calls).toEqual([
      [7, true],
      [8, true],
    ]);

    await act(async () => writes.get(8)!.resolve());
    expect(toggle("Task A")).toBeDisabled();
    fireEvent.click(toggle("Task A"));
    expect(mockedSetFollowUpTaskCompleted).toHaveBeenCalledTimes(2);

    view.rerender(
      <CustomerWorkspace
        snapshot={{
          ...taskSnapshot,
          tasks: [
            taskSnapshot.tasks[0],
            { ...taskSnapshot.tasks[1], completed: true },
          ],
        }}
        refresh={refresh}
      />,
    );
    expect(toggle("Task B")).toBeEnabled();
    expect(toggle("Task A")).toBeDisabled();

    await act(async () => writes.get(7)!.resolve());
    expect(refresh).toHaveBeenCalledTimes(2);
  });

  it("offers refresh recovery after a task status write commits", async () => {
    const taskSnapshot: BusinessSnapshot = {
      ...snapshot,
      tasks: [
        {
          id: 7,
          customerId: 10,
          inquiryId: null,
          dueAt: "2026-09-29T10:00",
          content: "Call customer",
          completed: false,
          completedAt: null,
          createdAt: "",
          updatedAt: "",
        },
      ],
    };
    const refresh = vi
      .fn()
      .mockRejectedValueOnce(new Error("refresh failed"))
      .mockResolvedValueOnce(undefined);
    mockedSetFollowUpTaskCompleted.mockResolvedValue();
    render(<CustomerWorkspace snapshot={taskSnapshot} refresh={refresh} />);
    fireEvent.click(screen.getByRole("tab", { name: /跟进/ }));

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

  describe("sample history", () => {
    const sample = (id: number, product: string): SampleRecord => ({
      id,
      customerId: 10,
      inquiryId: null,
      product,
      quantity: 2,
      requestedOn: "2026-09-20",
      notes: "",
      carrier: "",
      trackingNumber: "",
      currentStage: "sent",
      createdAt: "",
      updatedAt: "",
      progress: [
        {
          id: id * 10,
          sampleId: id,
          stage: "requested",
          occurredOn: "2026-09-20",
          notes: `${product} 进度备注`,
          createdAt: "",
        },
      ],
    });
    const sampleSnapshot: BusinessSnapshot = {
      ...snapshot,
      samples: [sample(1, "Widget A 样品"), sample(2, "Widget B 样品")],
    };

    async function openSamples() {
      const user = userEvent.setup();
      const view = render(
        <CustomerWorkspace snapshot={sampleSnapshot} refresh={vi.fn()} />,
      );
      await user.click(screen.getByRole("tab", { name: /样品/ }));
      return { user, view };
    }

    it("toggles each record with mouse and keyboard and keeps hidden forms out of reach", async () => {
      const { user } = await openSamples();
      const first = screen.getByRole("button", { name: /^Widget A 样品/ });
      const second = screen.getByRole("button", { name: /^Widget B 样品/ });

      expect(first).toHaveAttribute("aria-expanded", "false");
      expect(screen.getByText(/Widget A 样品 进度备注/)).not.toBeVisible();
      expect(screen.queryAllByRole("textbox", { name: "承运方" })).toHaveLength(
        0,
      );
      first.focus();
      await user.tab();
      expect(
        screen.getByRole("button", { name: "编辑样品 Widget A 样品" }),
      ).toHaveFocus();
      await user.tab();
      expect(second).toHaveFocus();

      await user.click(first);
      expect(first).toHaveAttribute("aria-expanded", "true");
      expect(screen.getByText(/Widget A 样品 进度备注/)).toBeVisible();

      second.focus();
      await user.keyboard("{Enter}");
      expect(second).toHaveAttribute("aria-expanded", "true");
      expect(first).toHaveAttribute("aria-expanded", "true");
      expect(screen.getAllByRole("textbox", { name: "承运方" })).toHaveLength(
        2,
      );

      await user.keyboard(" ");
      expect(second).toHaveAttribute("aria-expanded", "false");
      expect(screen.getAllByRole("textbox", { name: "承运方" })).toHaveLength(
        1,
      );
    });

    it("keeps drafts while collapsed and keeps expansion across refresh", async () => {
      const { user, view } = await openSamples();
      const first = screen.getByRole("button", { name: /^Widget A 样品/ });
      await user.click(first);
      await user.type(screen.getByRole("textbox", { name: "承运方" }), "DHL");
      await user.click(first);
      await user.click(first);
      expect(screen.getByRole("textbox", { name: "承运方" })).toHaveValue(
        "DHL",
      );

      view.rerender(
        <CustomerWorkspace
          snapshot={{
            ...sampleSnapshot,
            samples: sampleSnapshot.samples.map((item) => ({
              ...item,
              carrier: "刷新后的物流信息",
              progress: [...item.progress, { ...item.progress[0], id: 999 }],
            })),
          }}
          refresh={vi.fn()}
        />,
      );
      expect(
        screen.getByRole("button", { name: /^Widget A 样品/ }),
      ).toHaveAttribute("aria-expanded", "true");
      expect(screen.getByRole("textbox", { name: "承运方" })).toHaveValue(
        "DHL",
      );
      expect(screen.getAllByText(/Widget A 样品 进度备注/)).toHaveLength(2);
    });

    it.each([false, true])(
      "edits without changing expansion (%s) and restores focus on cancel",
      async (expanded) => {
        const { user } = await openSamples();
        const trigger = screen.getByRole("button", { name: /^Widget A 样品/ });
        if (expanded) await user.click(trigger);
        const edit = screen.getByRole("button", {
          name: "编辑样品 Widget A 样品",
        });

        await user.click(edit);
        expect(
          screen.getByRole("textbox", { name: "样品产品 *" }),
        ).toHaveFocus();
        expect(trigger).toHaveAttribute("aria-expanded", String(expanded));
        await user.click(screen.getByRole("button", { name: "取消" }));
        expect(edit).toHaveFocus();
        expect(trigger).toHaveAttribute("aria-expanded", String(expanded));
      },
    );

    it("returns focus to the edit entry after saving without collapsing history", async () => {
      vi.mocked(saveSample).mockResolvedValue();
      const { user } = await openSamples();
      const trigger = screen.getByRole("button", { name: /^Widget A 样品/ });
      const edit = screen.getByRole("button", {
        name: "编辑样品 Widget A 样品",
      });
      await user.click(trigger);
      await user.click(edit);
      await user.click(screen.getByRole("button", { name: "保存样品" }));
      expect(vi.mocked(saveSample)).toHaveBeenCalledWith(
        expect.objectContaining({ id: 1, customerId: 10 }),
      );
      expect(edit).toHaveFocus();
      expect(trigger).toHaveAttribute("aria-expanded", "true");
    });

    it("keeps progress after failure and retries on the same sample", async () => {
      vi.mocked(appendSampleProgress)
        .mockRejectedValueOnce(new Error("进度写入失败"))
        .mockResolvedValue();
      const { user } = await openSamples();
      const trigger = screen.getByRole("button", { name: /^Widget A 样品/ });
      await user.click(trigger);
      await chooseSelectOption("下一阶段", "已签收");
      fireEvent.change(screen.getByRole("textbox", { name: "进度备注" }), {
        target: { value: "客户确认收到" },
      });
      await user.click(screen.getByRole("button", { name: "追加进度" }));
      expect(await screen.findByRole("alert")).toHaveTextContent(
        "进度写入失败",
      );
      await user.click(trigger);
      await user.click(trigger);
      expect(screen.getByRole("textbox", { name: "进度备注" })).toHaveValue(
        "客户确认收到",
      );
      expect(
        screen.getByRole("combobox", { name: "下一阶段" }),
      ).toHaveTextContent("已签收");
      await user.click(screen.getByRole("button", { name: "追加进度" }));
      expect(vi.mocked(appendSampleProgress)).toHaveBeenLastCalledWith(
        expect.objectContaining({
          sampleId: 1,
          stage: "received",
          notes: "客户确认收到",
        }),
      );
      expect(screen.getByRole("button", { name: "已更新" })).toBeDisabled();
      expect(trigger).toHaveAttribute("aria-expanded", "true");
    });

    it("keeps shipment after failure and retries on the same sample", async () => {
      vi.mocked(updateSampleShipment)
        .mockRejectedValueOnce(new Error("物流写入失败"))
        .mockResolvedValue();
      const { user } = await openSamples();
      const trigger = screen.getByRole("button", { name: /^Widget A 样品/ });
      await user.click(trigger);
      fireEvent.change(screen.getByRole("textbox", { name: "承运方" }), {
        target: { value: "DHL" },
      });
      fireEvent.change(screen.getByRole("textbox", { name: "物流单号" }), {
        target: { value: "QA-29" },
      });
      await user.click(screen.getByRole("button", { name: "保存物流信息" }));
      expect(await screen.findByRole("alert")).toHaveTextContent(
        "物流写入失败",
      );
      await user.click(trigger);
      await user.click(trigger);
      expect(screen.getByRole("textbox", { name: "承运方" })).toHaveValue(
        "DHL",
      );
      expect(screen.getByRole("textbox", { name: "物流单号" })).toHaveValue(
        "QA-29",
      );
      await user.click(screen.getByRole("button", { name: "保存物流信息" }));
      expect(vi.mocked(updateSampleShipment)).toHaveBeenLastCalledWith({
        sampleId: 1,
        carrier: "DHL",
        trackingNumber: "QA-29",
      });
      expect(trigger).toHaveAttribute("aria-expanded", "true");
      expect(await screen.findByText("物流信息已保存。")).toBeInTheDocument();
      expect(
        screen.getByRole("button", { name: "保存物流信息" }),
      ).toBeEnabled();
    });
  });
});
