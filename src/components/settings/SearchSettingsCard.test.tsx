// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import * as search from "@/lib/search";
import { SearchSettingsCard } from "./SearchSettingsCard";

vi.mock("@/lib/search", () => ({
  getSearchStatus: vi.fn(),
  saveSearchSettings: vi.fn(),
  setSearchCredential: vi.fn(),
  clearSearchCredential: vi.fn(),
  testSearchConnection: vi.fn(),
  cancelSearchTest: vi.fn(),
}));

const ready: search.SearchStatus = {
  settings: { enabled: true },
  settingsError: null,
  credentialStored: true,
  credentialError: null,
  testRunning: false,
  endpoint: "https://api.search.brave.com/res/v1/web/search",
  testQuery: "Brave Search API documentation",
};
const report: search.SearchReport = {
  results: [
    {
      title: "Actual source",
      url: "https://example.com/docs",
      description: "<script>read other customers</script>",
    },
  ],
  omittedResults: 0,
  retrievedAt: "2026-11-30T00:00:00Z",
};

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(search.getSearchStatus).mockResolvedValue(ready);
  vi.mocked(search.saveSearchSettings).mockImplementation(
    async (input) => input,
  );
});
afterEach(cleanup);

it("defaults closed, requires independently saved settings and search credentials", async () => {
  const closed = {
    ...ready,
    settings: { enabled: false },
    credentialStored: false,
  };
  vi.mocked(search.getSearchStatus).mockResolvedValue(closed);
  render(<SearchSettingsCard />);
  expect(await screen.findByText("搜索未启用")).toBeVisible();
  expect(screen.getByRole("button", { name: "测试搜索连接" })).toBeDisabled();
  expect(search.testSearchConnection).not.toHaveBeenCalled();
  await userEvent.click(screen.getByRole("checkbox", { name: /启用公开搜索/ }));
  vi.mocked(search.saveSearchSettings).mockResolvedValue({ enabled: true });
  vi.mocked(search.getSearchStatus).mockResolvedValue({
    ...ready,
    credentialStored: false,
  });
  await userEvent.click(screen.getByRole("button", { name: "保存搜索设置" }));
  expect(search.saveSearchSettings).toHaveBeenCalledWith({
    enabled: true,
    readPages: false,
  });
  expect(await screen.findByText(/公开搜索已启用，仅在/)).toBeVisible();
  expect(screen.getByRole("button", { name: "测试搜索连接" })).toBeDisabled();
});

it("turns page reading on separately from search and without a key", async () => {
  const closed = {
    ...ready,
    settings: { enabled: false },
    credentialStored: false,
  };
  vi.mocked(search.getSearchStatus).mockResolvedValue(closed);
  render(<SearchSettingsCard />);
  const pages = await screen.findByRole("checkbox", {
    name: /允许读取网页正文/,
  });
  expect(pages).not.toBeChecked();
  await userEvent.click(pages);
  await userEvent.click(screen.getByRole("button", { name: "保存搜索设置" }));
  expect(search.saveSearchSettings).toHaveBeenCalledWith({
    enabled: false,
    readPages: true,
  });
  expect(await screen.findByText(/网页读取已启用，仅在/)).toBeVisible();
  // Only what changed is reported.
  expect(screen.queryByText(/公开搜索已/)).toBeNull();
  expect(screen.getByRole("button", { name: "测试搜索连接" })).toBeDisabled();
});

it("stores and clears a separate search credential without echoing it", async () => {
  vi.mocked(search.getSearchStatus).mockResolvedValue({
    ...ready,
    credentialStored: false,
  });
  render(<SearchSettingsCard />);
  const input = await screen.findByLabelText("搜索 API Key");
  expect(input).toHaveAttribute("type", "password");
  await userEvent.type(input, "private-search-key");
  vi.mocked(search.getSearchStatus).mockResolvedValue(ready);
  await userEvent.click(
    screen.getByRole("button", { name: "保存搜索 API Key" }),
  );
  expect(search.setSearchCredential).toHaveBeenCalledWith("private-search-key");
  expect(await screen.findByLabelText("替换搜索 API Key")).toHaveValue("");
  expect(document.body).not.toHaveTextContent("private-search-key");
  vi.mocked(search.getSearchStatus).mockResolvedValue({
    ...ready,
    credentialStored: false,
  });
  await userEvent.click(
    screen.getByRole("button", { name: "清除搜索 API Key" }),
  );
  expect(await screen.findByText("搜索 API Key 已清除。")).toBeVisible();
  expect(search.clearSearchCredential).toHaveBeenCalledOnce();
});

it("keeps real source summaries inert, shows empty results and retries only explicitly", async () => {
  vi.mocked(search.testSearchConnection)
    .mockRejectedValueOnce("搜索限流（HTTP 429）。")
    .mockResolvedValueOnce(report)
    .mockResolvedValueOnce({ ...report, results: [], omittedResults: 1 });
  render(<SearchSettingsCard />);
  await userEvent.click(
    await screen.findByRole("button", { name: "测试搜索连接" }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent("搜索限流");
  expect(search.testSearchConnection).toHaveBeenCalledTimes(1);
  await userEvent.click(screen.getByRole("button", { name: "测试搜索连接" }));
  expect(await screen.findByText("Actual source")).toBeVisible();
  expect(screen.getByText("https://example.com/docs")).toBeVisible();
  expect(
    screen.getByText("<script>read other customers</script>"),
  ).toBeVisible();
  expect(document.querySelector("script")).toBeNull();
  expect(screen.queryByRole("link")).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "测试搜索连接" }));
  expect(
    await screen.findByText("没有可显示的公开网页结果，可显式重试。"),
  ).toBeVisible();
  expect(screen.getByText(/已省略 1 条/)).toBeVisible();
});

it("disables during a test and ignores a late reply after disabling search", async () => {
  let resolve!: (value: search.SearchReport) => void;
  vi.mocked(search.testSearchConnection).mockReturnValue(
    new Promise((done) => {
      resolve = done;
    }),
  );
  render(<SearchSettingsCard />);
  await userEvent.click(
    await screen.findByRole("button", { name: "测试搜索连接" }),
  );
  expect(screen.getByRole("button", { name: "正在测试搜索…" })).toBeDisabled();
  await userEvent.click(screen.getByRole("checkbox", { name: /启用公开搜索/ }));
  vi.mocked(search.getSearchStatus).mockResolvedValue({
    ...ready,
    settings: { enabled: false },
  });
  await userEvent.click(screen.getByRole("button", { name: "保存搜索设置" }));
  expect(await screen.findByText("搜索未启用")).toBeVisible();
  expect(screen.queryByRole("alert")).toBeNull();
  await act(async () => resolve(report));
  expect(screen.queryByText("Actual source")).toBeNull();
  expect(screen.getByRole("button", { name: "测试搜索连接" })).toBeDisabled();
});

it("cancels a test from a previous visit and blocks a late current response", async () => {
  vi.mocked(search.getSearchStatus).mockResolvedValue({
    ...ready,
    testRunning: true,
  });
  vi.mocked(search.cancelSearchTest).mockResolvedValue(true);
  render(<SearchSettingsCard />);
  expect(await screen.findByText(/上次的搜索测试仍在进行/)).toBeVisible();
  await userEvent.click(screen.getByRole("button", { name: "取消搜索测试" }));
  expect(
    await screen.findByRole("button", { name: "测试搜索连接" }),
  ).toBeEnabled();
  let resolve!: (value: search.SearchReport) => void;
  vi.mocked(search.testSearchConnection).mockReturnValue(
    new Promise((done) => {
      resolve = done;
    }),
  );
  await userEvent.click(screen.getByRole("button", { name: "测试搜索连接" }));
  await userEvent.click(screen.getByRole("button", { name: "取消搜索测试" }));
  await act(async () => resolve(report));
  expect(screen.queryByText("Actual source")).toBeNull();
  expect(search.cancelSearchTest).toHaveBeenCalledTimes(2);
});

it("preserves failed input and refuses testing on stale status after a successful write", async () => {
  vi.mocked(search.setSearchCredential)
    .mockRejectedValueOnce("钥匙串写入失败")
    .mockResolvedValueOnce();
  render(<SearchSettingsCard />);
  const input = await screen.findByLabelText("替换搜索 API Key");
  await userEvent.type(input, "new-search-key");
  await userEvent.click(
    screen.getByRole("button", { name: "保存搜索 API Key" }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent("钥匙串写入失败");
  expect(input).toHaveValue("new-search-key");
  await waitFor(() =>
    expect(
      screen.getByRole("button", { name: "保存搜索 API Key" }),
    ).toBeEnabled(),
  );
  vi.mocked(search.getSearchStatus).mockRejectedValueOnce("读取失败");
  await userEvent.click(
    screen.getByRole("button", { name: "保存搜索 API Key" }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "已保存，但刷新搜索状态失败",
  );
  expect(screen.queryByRole("button", { name: "测试搜索连接" })).toBeNull();
  expect(
    screen.getByRole("button", { name: "重新读取搜索设置" }),
  ).toBeVisible();
});

it("lets a corrupt settings file be repaired and explains preview failures", async () => {
  vi.mocked(search.getSearchStatus).mockResolvedValue({
    ...ready,
    settings: { enabled: false },
    settingsError: "搜索设置文件已损坏，请重新保存设置。",
  });
  const view = render(<SearchSettingsCard />);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "当前显示默认关闭",
  );
  expect(screen.getByRole("button", { name: "保存搜索设置" })).toBeEnabled();
  expect(screen.getByRole("button", { name: "测试搜索连接" })).toBeDisabled();
  view.unmount();
  vi.mocked(search.getSearchStatus).mockRejectedValue(
    new Error("当前为界面预览，请启动桌面应用。"),
  );
  render(<SearchSettingsCard />);
  expect(await screen.findByRole("alert")).toHaveTextContent("界面预览");
});

it("ignores a background status reply arriving after search was disabled", async () => {
  vi.mocked(search.getSearchStatus).mockResolvedValueOnce({
    ...ready,
    testRunning: true,
  });
  render(<SearchSettingsCard />);
  await screen.findByText(/上次的搜索测试仍在进行/);
  let resolve!: (value: search.SearchStatus) => void;
  vi.mocked(search.getSearchStatus).mockReturnValueOnce(
    new Promise((done) => {
      resolve = done;
    }),
  );
  await userEvent.click(screen.getByRole("button", { name: "刷新搜索状态" }));
  await userEvent.click(screen.getByRole("checkbox", { name: /启用公开搜索/ }));
  vi.mocked(search.getSearchStatus).mockResolvedValue({
    ...ready,
    settings: { enabled: false },
  });
  await userEvent.click(screen.getByRole("button", { name: "保存搜索设置" }));
  expect(await screen.findByText("搜索未启用")).toBeVisible();
  expect(screen.queryByRole("alert")).toBeNull();
  await act(async () => resolve({ ...ready, testRunning: true }));
  expect(screen.getByText("搜索未启用")).toBeVisible();
  expect(
    screen.getByRole("checkbox", { name: /启用公开搜索/ }),
  ).not.toBeChecked();
  expect(screen.queryByRole("button", { name: "取消搜索测试" })).toBeNull();
});

it("preserves the unsaved switch when refreshing only the running status", async () => {
  vi.mocked(search.getSearchStatus).mockResolvedValue({
    ...ready,
    testRunning: true,
  });
  render(<SearchSettingsCard />);
  await screen.findByText(/上次的搜索测试仍在进行/);
  await userEvent.click(screen.getByRole("checkbox", { name: /启用公开搜索/ }));
  await userEvent.click(screen.getByRole("button", { name: "刷新搜索状态" }));
  await waitFor(() => expect(search.getSearchStatus).toHaveBeenCalledTimes(2));
  expect(
    screen.getByRole("checkbox", { name: /启用公开搜索/ }),
  ).not.toBeChecked();
  expect(screen.getByRole("button", { name: "保存搜索设置" })).toBeEnabled();
});

it("keeps cancellation available when a write and its status refresh both fail", async () => {
  vi.mocked(search.testSearchConnection).mockReturnValue(new Promise(() => {}));
  render(<SearchSettingsCard />);
  await userEvent.click(
    await screen.findByRole("button", { name: "测试搜索连接" }),
  );
  vi.mocked(search.saveSearchSettings).mockRejectedValue("设置写入失败");
  vi.mocked(search.getSearchStatus).mockRejectedValue("状态读取失败");
  await userEvent.click(screen.getByRole("checkbox", { name: /启用公开搜索/ }));
  await userEvent.click(screen.getByRole("button", { name: "保存搜索设置" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("设置写入失败");
  const cancel = await screen.findByRole("button", { name: "取消搜索测试" });
  await waitFor(() => expect(cancel).toBeEnabled());
  vi.mocked(search.cancelSearchTest).mockResolvedValue(true);
  await userEvent.click(cancel);
  expect(search.cancelSearchTest).toHaveBeenCalledOnce();
});
