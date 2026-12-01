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

function errorText(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

export function useDailyReminder(enabled: boolean, workspaceVersion = 0) {
  const [message, setMessage] = useState("");

  useEffect(() => {
    setMessage("");
    if (!enabled) return;
    // A replacement starts a fresh reminder session. Old asynchronous checks must
    // never mark the newly loaded database as notified.
    let active = true;
    // Only a delivered and recorded reminder closes the day. Transient failures
    // leave it open so later focus, visibility or interval checks can recover.
    let completedDate = "";
    // Delivered but not yet recorded: later checks only retry the record.
    let deliveredDate = "";
    // After the user declines, later checks must not prompt again this session.
    let permissionDenied = false;
    let checkingDate = "";

    const record = async (date: string, localDate = date) => {
      try {
        await markReminderSent(localDate);
        if (!active) return;
        completedDate = date;
        deliveredDate = "";
      } catch (error) {
        if (!active) return;
        setMessage(
          `今日提醒已发送，但记录失败：${errorText(error)}。将在下次检查时补记，不会重复发送。`,
        );
        throw error;
      }
    };

    const check = async () => {
      const now = new Date();
      const date = localDateValue(now);
      if (!active || completedDate === date || checkingDate === date) return;
      checkingDate = date;
      try {
        if (deliveredDate === date) {
          await record(date);
          if (active) setMessage("今日提醒已补记，不会重复发送。");
          return;
        }
        const reminder = await getDueReminder(date, localDateTimeValue(now));
        if (!active || !reminder) return;
        let granted = await isPermissionGranted();
        if (!active) return;
        if (!granted && !permissionDenied) {
          granted = (await requestPermission()) === "granted";
          if (!active) return;
          permissionDenied = !granted;
        }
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
        deliveredDate = date;
        await record(date, reminder.localDate);
        if (!active) return;
        setMessage(
          `已发送今日提醒：${reminder.dueToday} 项今日待办，${reminder.overdue} 项逾期。`,
        );
      } catch (error) {
        if (!active || deliveredDate === date) return;
        setMessage(
          `系统提醒发送失败：${errorText(error)}。将在下次检查时重试，应用内待办仍可使用。`,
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
