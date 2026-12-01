// @vitest-environment jsdom
import "@testing-library/jest-dom/vitest";
import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import {
  isPermissionGranted,
  requestPermission,
  sendNotification,
} from "@tauri-apps/plugin-notification";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { getDueReminder, markReminderSent } from "@/lib/business";
import { useDailyReminder } from "./use-daily-reminder";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-notification", () => ({
  isPermissionGranted: vi.fn(),
  requestPermission: vi.fn(),
  sendNotification: vi.fn(),
}));
vi.mock("@/lib/business", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/business")>();
  return {
    ...actual,
    getDueReminder: vi.fn(),
    markReminderSent: vi.fn(),
  };
});

const mockedInvoke = vi.mocked(invoke);
const mockedPermission = vi.mocked(isPermissionGranted);
const mockedRequestPermission = vi.mocked(requestPermission);
const mockedSendNotification = vi.mocked(sendNotification);
const mockedGetDueReminder = vi.mocked(getDueReminder);
const mockedMarkReminderSent = vi.mocked(markReminderSent);

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

const focusWindow = () =>
  act(async () => {
    window.dispatchEvent(new Event("focus"));
  });

describe("useDailyReminder", () => {
  beforeEach(() => {
    mockedInvoke.mockReset();
    mockedPermission.mockReset();
    mockedRequestPermission.mockReset();
    mockedSendNotification.mockReset();
    mockedGetDueReminder.mockReset();
    mockedMarkReminderSent.mockReset();
    mockedPermission.mockResolvedValue(true);
    mockedRequestPermission.mockResolvedValue("granted");
    mockedGetDueReminder.mockResolvedValue({
      localDate: "2026-09-29",
      dueToday: 1,
      overdue: 0,
    });
    mockedMarkReminderSent.mockResolvedValue();
  });

  it("does not mark a reminder sent while native delivery is pending", async () => {
    const pendingDelivery = new Promise<void>(() => undefined);
    mockedSendNotification.mockReturnValue(pendingDelivery as never);
    mockedInvoke.mockReturnValue(pendingDelivery);

    const { unmount } = renderHook(() => useDailyReminder(true));
    await waitFor(() => expect(mockedPermission).toHaveBeenCalledOnce());
    await act(async () => Promise.resolve());

    expect(mockedMarkReminderSent).not.toHaveBeenCalled();
    unmount();
  });

  it("coalesces overlapping checks for the same local date", async () => {
    const pendingLookup = new Promise<null>(() => undefined);
    mockedGetDueReminder.mockReturnValue(pendingLookup);

    const { unmount } = renderHook(() => useDailyReminder(true));
    await waitFor(() => expect(mockedGetDueReminder).toHaveBeenCalledOnce());

    await act(async () => window.dispatchEvent(new Event("focus")));

    expect(mockedGetDueReminder).toHaveBeenCalledOnce();
    unmount();
  });

  it("records delivery only after the native command succeeds", async () => {
    mockedInvoke.mockResolvedValue(undefined);

    const { result, unmount } = renderHook(() => useDailyReminder(true));

    await waitFor(() => expect(mockedMarkReminderSent).toHaveBeenCalledOnce());
    expect(result.current).toContain("已发送今日提醒");
    unmount();
  });

  it("keeps the reminder unsent when native delivery fails", async () => {
    mockedInvoke.mockRejectedValue(new Error("native delivery failed"));

    const { result, unmount } = renderHook(() => useDailyReminder(true));

    await waitFor(() =>
      expect(result.current).toContain("native delivery failed"),
    );
    expect(mockedMarkReminderSent).not.toHaveBeenCalled();
    unmount();
  });

  it("recalculates reminders and clears the old message after database replacement", async () => {
    mockedInvoke.mockResolvedValue(undefined);
    const { result, rerender } = renderHook(
      ({ version }) => useDailyReminder(true, version),
      { initialProps: { version: 0 } },
    );
    await waitFor(() => expect(result.current).toContain("已发送今日提醒"));
    mockedGetDueReminder.mockResolvedValue(null);
    rerender({ version: 1 });
    await waitFor(() => expect(mockedGetDueReminder).toHaveBeenCalledTimes(2));
    expect(result.current).toBe("");
  });

  it("does not mark the replacement database from an old pending delivery", async () => {
    let finishDelivery!: () => void;
    mockedInvoke.mockReturnValue(
      new Promise<void>((resolve) => {
        finishDelivery = resolve;
      }),
    );
    const { result, rerender } = renderHook(
      ({ enabled, version }) => useDailyReminder(enabled, version),
      { initialProps: { enabled: true, version: 0 } },
    );
    await waitFor(() => expect(mockedInvoke).toHaveBeenCalledOnce());
    rerender({ enabled: false, version: 0 });
    mockedGetDueReminder.mockResolvedValue(null);
    rerender({ enabled: true, version: 1 });
    await act(async () => finishDelivery());
    expect(mockedMarkReminderSent).not.toHaveBeenCalled();
    expect(result.current).toBe("");
  });

  it("retries the same day after a transient lookup failure", async () => {
    mockedInvoke.mockResolvedValue(undefined);
    mockedGetDueReminder.mockRejectedValueOnce(new Error("database busy"));

    const { result, unmount } = renderHook(() => useDailyReminder(true));
    await waitFor(() => expect(result.current).toContain("database busy"));

    await focusWindow();

    await waitFor(() => expect(mockedMarkReminderSent).toHaveBeenCalledOnce());
    expect(mockedInvoke).toHaveBeenCalledOnce();
    expect(result.current).toContain("已发送今日提醒");
    unmount();
  });

  it("retries delivery the same day after a native failure", async () => {
    mockedInvoke
      .mockRejectedValueOnce(new Error("native delivery failed"))
      .mockResolvedValue(undefined);

    const { result, unmount } = renderHook(() => useDailyReminder(true));
    await waitFor(() =>
      expect(result.current).toContain("native delivery failed"),
    );
    expect(mockedMarkReminderSent).not.toHaveBeenCalled();

    await focusWindow();

    await waitFor(() => expect(mockedMarkReminderSent).toHaveBeenCalledOnce());
    expect(mockedInvoke).toHaveBeenCalledTimes(2);
    expect(result.current).toContain("已发送今日提醒");
    unmount();
  });

  it("does not check again after a recorded delivery until the next day", async () => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(2026, 8, 29, 10, 0));
    mockedInvoke.mockResolvedValue(undefined);

    const { unmount } = renderHook(() => useDailyReminder(true));
    await waitFor(() => expect(mockedMarkReminderSent).toHaveBeenCalledOnce());

    await focusWindow();
    expect(mockedGetDueReminder).toHaveBeenCalledOnce();
    expect(mockedInvoke).toHaveBeenCalledOnce();

    vi.setSystemTime(new Date(2026, 8, 30, 10, 0));
    mockedGetDueReminder.mockResolvedValue({
      localDate: "2026-09-30",
      dueToday: 2,
      overdue: 0,
    });
    await focusWindow();

    await waitFor(() =>
      expect(mockedMarkReminderSent).toHaveBeenCalledTimes(2),
    );
    expect(mockedGetDueReminder).toHaveBeenLastCalledWith(
      "2026-09-30",
      expect.any(String),
    );
    expect(mockedMarkReminderSent).toHaveBeenLastCalledWith("2026-09-30");
    expect(mockedInvoke).toHaveBeenCalledTimes(2);
    unmount();
  });

  it("does not prompt again after permission is denied", async () => {
    mockedPermission.mockResolvedValue(false);
    mockedRequestPermission.mockResolvedValue("denied");

    const { result, unmount } = renderHook(() => useDailyReminder(true));
    await waitFor(() => expect(result.current).toContain("系统通知未获授权"));

    await focusWindow();

    await waitFor(() => expect(mockedPermission).toHaveBeenCalledTimes(2));
    expect(mockedRequestPermission).toHaveBeenCalledOnce();
    expect(mockedInvoke).not.toHaveBeenCalled();
    expect(mockedMarkReminderSent).not.toHaveBeenCalled();
    expect(result.current).toContain("仍可在应用内查看");
    unmount();
  });

  it("only retries the record when delivery succeeded but recording failed", async () => {
    mockedInvoke.mockResolvedValue(undefined);
    mockedMarkReminderSent
      .mockRejectedValueOnce(new Error("disk full"))
      .mockResolvedValue();

    const { result, unmount } = renderHook(() => useDailyReminder(true));
    await waitFor(() => expect(result.current).toContain("disk full"));
    expect(result.current).toContain("不会重复发送");

    await focusWindow();

    await waitFor(() =>
      expect(mockedMarkReminderSent).toHaveBeenCalledTimes(2),
    );
    expect(mockedInvoke).toHaveBeenCalledOnce();
    expect(mockedGetDueReminder).toHaveBeenCalledOnce();
    expect(result.current).toContain("已补记");

    await focusWindow();
    expect(mockedMarkReminderSent).toHaveBeenCalledTimes(2);
    expect(mockedInvoke).toHaveBeenCalledOnce();
    unmount();
  });
});
