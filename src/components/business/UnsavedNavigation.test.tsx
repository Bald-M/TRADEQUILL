// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import {
  act,
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { UnsavedChangesProvider } from "@/components/ui/unsaved-changes";
import {
  saveFollowUpTask,
  saveInquiry,
  type BusinessSnapshot,
} from "@/lib/business";
import { chooseSelectOption } from "@/test/select";
import { CustomerWorkspace } from "./CustomerWorkspace";
import { FollowUpWorkspace } from "./FollowUpWorkspace";

vi.mock("@/lib/business", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/lib/business")>()),
  saveFollowUpTask: vi.fn(),
  saveInquiry: vi.fn(),
}));
afterEach(cleanup);
beforeEach(() => vi.resetAllMocks());
const customer = {
  id: 1,
  name: "Buyer",
  company: "",
  email: "",
  phone: "",
  country: "",
  source: "",
  notes: "",
  createdAt: "",
  updatedAt: "",
};
const inquiry = {
  id: 1,
  customerId: 1,
  receivedOn: "2026-10-01",
  source: "Fair",
  country: "US",
  products: [],
  content: "Original inquiry",
  stage: "new" as const,
  notes: "",
  createdAt: "",
  updatedAt: "",
};
const task = {
  id: 1,
  customerId: 1,
  inquiryId: null,
  dueAt: "2026-10-01T09:00",
  content: "Task A",
  completed: false,
  completedAt: null,
  createdAt: "",
  updatedAt: "",
};
const snapshot: BusinessSnapshot = {
  customers: [customer],
  inquiries: [
    inquiry,
    { ...inquiry, id: 2, receivedOn: "2026-10-02", content: "Second inquiry" },
  ],
  tasks: [task, { ...task, id: 2, content: "Task B" }],
  quotes: [],
  samples: [
    {
      id: 1,
      customerId: 1,
      inquiryId: null,
      product: "Widget",
      quantity: 1,
      requestedOn: "2026-10-01",
      notes: "",
      carrier: "Original carrier",
      trackingNumber: "TRACK-1",
      currentStage: "sent",
      progress: [],
      createdAt: "",
      updatedAt: "",
    },
  ],
};
const dialog = () => screen.getByRole("dialog", { name: "有未保存的内容" });

it("protects inquiry replacement and filtering that would hide its customer", async () => {
  const user = userEvent.setup();
  render(
    <UnsavedChangesProvider>
      <CustomerWorkspace snapshot={snapshot} refresh={vi.fn()} />
    </UnsavedChangesProvider>,
  );
  await user.click(
    screen.getByRole("button", { name: "编辑 2026-10-01 询盘" }),
  );
  await user.type(screen.getByLabelText("询盘内容 *"), " with draft");
  await user.click(
    screen.getByRole("button", { name: "编辑 2026-10-02 询盘" }),
  );
  await user.click(within(dialog()).getByRole("button", { name: "继续编辑" }));
  expect(screen.getByLabelText("询盘内容 *")).toHaveValue(
    "Original inquiry with draft",
  );
  await chooseSelectOption("按询盘来源筛选", "Fair");
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(screen.getByLabelText("询盘内容 *")).toHaveValue(
    "Original inquiry with draft",
  );
  await chooseSelectOption("按跟进阶段筛选", "已成交");
  await user.keyboard("{Escape}");
  expect(screen.getByLabelText("询盘内容 *")).toHaveValue(
    "Original inquiry with draft",
  );
  await user.click(
    screen.getByRole("button", { name: "编辑 2026-10-02 询盘" }),
  );
  await user.click(
    within(dialog()).getByRole("button", { name: "放弃并离开" }),
  );
  expect(screen.getByLabelText("询盘内容 *")).toHaveValue("Second inquiry");
  expect(saveInquiry).not.toHaveBeenCalled();
});

it("does not unmount or write twice while saving before switching follow-up tasks", async () => {
  const user = userEvent.setup();
  let finish!: () => void;
  vi.mocked(saveFollowUpTask).mockReturnValue(
    new Promise((resolve) => {
      finish = resolve;
    }),
  );
  render(
    <UnsavedChangesProvider>
      <FollowUpWorkspace
        snapshot={snapshot}
        refresh={vi.fn()}
        reminderMessage=""
        openCustomers={vi.fn()}
      />
    </UnsavedChangesProvider>,
  );
  await user.click(screen.getAllByRole("button", { name: "编辑 Task A" })[0]);
  await user.type(screen.getByLabelText("跟进内容 *"), " draft");
  await user.click(screen.getAllByRole("button", { name: "编辑 Task B" })[0]);
  await user.click(
    within(dialog()).getByRole("button", { name: "保存后离开" }),
  );
  await waitFor(() => expect(saveFollowUpTask).toHaveBeenCalledOnce());
  expect(screen.getByLabelText("跟进内容 *")).toBeDisabled();
  await user.click(screen.getAllByRole("button", { name: "编辑 Task B" })[0]);
  expect(screen.getByLabelText("跟进内容 *")).toHaveValue("Task A draft");
  expect(saveFollowUpTask).toHaveBeenCalledOnce();
  await act(async () => finish());
  await waitFor(() =>
    expect(screen.getByLabelText("跟进内容 *")).toHaveValue("Task B"),
  );
});

it("clears inline sample drafts when discarding into another editor on the same page", async () => {
  const user = userEvent.setup();
  render(
    <UnsavedChangesProvider>
      <CustomerWorkspace snapshot={snapshot} refresh={vi.fn()} />
    </UnsavedChangesProvider>,
  );
  await user.click(screen.getByRole("tab", { name: /样品/ }));
  await user.click(screen.getByRole("button", { name: /^Widget/ }));
  await user.type(screen.getByLabelText("承运方"), " unsaved");
  await user.click(screen.getByRole("button", { name: "编辑样品 Widget" }));
  await user.click(
    within(dialog()).getByRole("button", { name: "放弃并离开" }),
  );
  expect(screen.getByLabelText("样品产品 *")).toHaveValue("Widget");
  expect(screen.getByLabelText("承运方")).toHaveValue("Original carrier");
  await user.click(screen.getByRole("button", { name: "取消" }));
  await user.click(screen.getByRole("tab", { name: /询盘/ }));
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
});

it("reveals and focuses validation errors in a collapsed sample before leaving", async () => {
  const user = userEvent.setup();
  render(
    <UnsavedChangesProvider>
      <CustomerWorkspace snapshot={snapshot} refresh={vi.fn()} />
    </UnsavedChangesProvider>,
  );
  await user.click(screen.getByRole("tab", { name: /样品/ }));
  await user.click(screen.getByRole("button", { name: /^Widget/ }));
  await user.type(screen.getByLabelText("进度备注"), "hidden draft");
  await user.click(screen.getByRole("button", { name: /^Widget/ }));
  await user.click(screen.getByRole("tab", { name: /询盘/ }));
  await user.click(
    within(dialog()).getByRole("button", { name: "保存后离开" }),
  );
  const error = await screen.findByRole("alert");
  expect(error).toBeVisible();
  await waitFor(() => expect(error).toHaveFocus());
  expect(screen.getByLabelText("进度备注")).toHaveValue("hidden draft");
});
