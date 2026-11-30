import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  isPermissionGranted,
  requestPermission,
} from "@tauri-apps/plugin-notification";
import {
  getDueReminder,
  localDateTimeValue,
  localDateValue,
  markReminderSent,
} from "@/lib/business";

export function useDailyReminder(enabled: boolean, workspaceVersion = 0) {
  const [message, setMessage] = useState("");

  useEffect(() => {
    setMessage("");
    if (!enabled) return;
    // A replacement starts a fresh reminder session. Old asynchronous checks must
    // never mark the newly loaded database as notified.
    let active = true;
    let attemptedDate = "";
    let checkingDate = "";
    const check = async () => {
      const now = new Date();
      const date = localDateValue(now);
      if (!active || attemptedDate === date || checkingDate === date) return;
      checkingDate = date;
      try {
        const reminder = await getDueReminder(date, localDateTimeValue(now));
        if (!active || !reminder) return;
        attemptedDate = date;
        let granted = await isPermissionGranted();
        if (!active) return;
        if (!granted) granted = (await requestPermission()) === "granted";
        if (!active) return;
        if (!granted) {
          setMessage(
            `系统通知未获授权：今日 ${reminder.dueToday} 项、逾期 ${reminder.overdue} 项仍可在应用内查看。`,
          );
          return;
        }
        await invoke("plugin:notification|notify", {
          options: {
            title: "TradeQuill 跟进提醒",
            body: `今日 ${reminder.dueToday} 项待办，另有 ${reminder.overdue} 项逾期未完成。`,
          },
        });
        if (!active) return;
        await markReminderSent(reminder.localDate);
        if (!active) return;
        setMessage(
          `已发送今日提醒：${reminder.dueToday} 项今日待办，${reminder.overdue} 项逾期。`,
        );
      } catch (error) {
        if (!active) return;
        attemptedDate = date;
        setMessage(
          `系统提醒发送失败：${error instanceof Error ? error.message : String(error)}。应用内待办仍可使用。`,
        );
      } finally {
        if (checkingDate === date) checkingDate = "";
      }
    };

    void check();
    const interval = window.setInterval(() => void check(), 15 * 60 * 1000);
    const onVisibilityChange = () => {
      if (document.visibilityState === "visible") void check();
    };
    document.addEventListener("visibilitychange", onVisibilityChange);
    window.addEventListener("focus", check);
    return () => {
      active = false;
      window.clearInterval(interval);
      document.removeEventListener("visibilitychange", onVisibilityChange);
      window.removeEventListener("focus", check);
    };
  }, [enabled, workspaceVersion]);

  return message;
}
