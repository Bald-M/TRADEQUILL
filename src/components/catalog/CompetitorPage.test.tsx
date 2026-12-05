// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import { CompetitorPage } from "./CompetitorPage";
import {
  cancelPageRead,
  listCompetitorPages,
  readCompetitorPage,
  type CompetitorPage as Page,
} from "@/lib/competitors";
import { getSearchStatus } from "@/lib/search";

vi.mock("@/lib/competitors", async (original) => ({
  ...(await original<typeof import("@/lib/competitors")>()),
  cancelPageRead: vi.fn(),
  listCompetitorPages: vi.fn(),
  readCompetitorPage: vi.fn(),
}));
vi.mock("@/lib/search", () => ({ getSearchStatus: vi.fn() }));
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});

it("scopes delayed cleanup cancellation to the old read when the panel is reopened", async () => {
  const user = userEvent.setup();
  vi.mocked(getSearchStatus).mockResolvedValue({
    settings: { enabled: false, readPages: true },
    settingsError: null,
    credentialStored: false,
    credentialError: null,
    testRunning: false,
    endpoint: "",
    testQuery: "",
  });
  vi.mocked(listCompetitorPages).mockResolvedValue([]);
  let oldResponse!: (page: Page) => void;
  let oldCancellation!: (value: boolean) => void;
  vi.mocked(readCompetitorPage).mockReturnValueOnce(
    new Promise((resolve) => {
      oldResponse = resolve;
    }),
  );
  vi.mocked(cancelPageRead).mockReturnValueOnce(
    new Promise((resolve) => {
      oldCancellation = resolve;
    }),
  );
  const props = {
    subject: { name: "Old", model: "", company: "" },
    website: "https://old.example/",
    disabled: false,
    replacesSource: false,
    onCite: vi.fn(),
  };
  const oldPanel = render(<CompetitorPage {...props} />);
  await user.click(await screen.findByRole("button", { name: "读取网页" }));
  await waitFor(() => expect(readCompetitorPage).toHaveBeenCalledOnce());
  const oldId = vi.mocked(readCompetitorPage).mock.calls[0][0].requestId;
  oldPanel.unmount();
  expect(cancelPageRead).toHaveBeenCalledWith(oldId);
  const page: Page = {
    id: 2,
    name: "New",
    model: "",
    company: "",
    url: "https://new.example/",
    title: "New result",
    text: "New source text",
    directory: false,
    truncated: false,
    retrievedAt: "2026-12-05T00:00:00Z",
  };
  vi.mocked(readCompetitorPage).mockResolvedValueOnce(page);
  render(
    <CompetitorPage
      {...props}
      subject={{ name: "New", model: "", company: "" }}
      website={page.url}
    />,
  );
  await user.click(await screen.findByRole("button", { name: "读取网页" }));
  expect(await screen.findByLabelText("网页正文")).toHaveValue(page.text);
  const newId = vi.mocked(readCompetitorPage).mock.calls[1][0].requestId;
  expect(newId).not.toBe(oldId);
  await act(async () => {
    oldCancellation(false);
    oldResponse({ ...page, id: 1, name: "Old", text: "Old late text" });
  });
  expect(screen.getByLabelText("网页正文")).toHaveValue(page.text);
  expect(cancelPageRead).toHaveBeenCalledTimes(1);
});
