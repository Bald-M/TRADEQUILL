import { useEffect, useRef, useState } from "react";
import {
  setFollowUpTaskCompleted,
  type FollowUpTaskRecord,
} from "@/lib/business";

function message(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

function refreshFailedMessage(content: string, error: unknown) {
  return `「${content}」任务状态已更新，但界面刷新失败：${message(error)}。`;
}

/**
 * Tracks completion writes per task, so finishing one task never unlocks or
 * clears another task that is still writing or waiting for a refresh.
 */
export function useTaskCompletion(
  tasks: FollowUpTaskRecord[],
  refresh: () => Promise<void>,
) {
  // The ref blocks a second write before React re-renders the disabled button.
  const writingRef = useRef(new Set<number>());
  const [writing, setWriting] = useState<ReadonlySet<number>>(new Set());
  // Written status per task, kept until a refreshed snapshot shows it.
  const [committed, setCommitted] = useState<ReadonlyMap<number, boolean>>(
    new Map(),
  );
  const [errors, setErrors] = useState<ReadonlyMap<number, string>>(new Map());
  const [refreshFailed, setRefreshFailed] = useState(false);
  const [refreshing, setRefreshing] = useState(false);

  useEffect(() => {
    const shown = [...committed].filter(([id, completed]) =>
      tasks.some((task) => task.id === id && task.completed === completed),
    );
    if (!shown.length) return;
    const next = new Map(committed);
    for (const [id] of shown) next.delete(id);
    setCommitted(next);
    setErrors((previous) => {
      const remaining = new Map(previous);
      for (const [id] of shown) remaining.delete(id);
      return remaining;
    });
    if (!next.size) setRefreshFailed(false);
  }, [committed, tasks]);

  function setError(id: number, value: string | null) {
    setErrors((previous) => {
      const next = new Map(previous);
      if (value === null) next.delete(id);
      else next.set(id, value);
      return next;
    });
  }

  function setWritingTask(id: number, active: boolean) {
    if (active) writingRef.current.add(id);
    else writingRef.current.delete(id);
    setWriting(new Set(writingRef.current));
  }

  async function toggle(task: FollowUpTaskRecord) {
    if (writingRef.current.has(task.id)) return;
    const completed = !task.completed;
    setWritingTask(task.id, true);
    setError(task.id, null);
    try {
      await setFollowUpTaskCompleted(task.id, completed);
    } catch (error) {
      setError(task.id, `「${task.content}」：${message(error)}`);
      setWritingTask(task.id, false);
      return;
    }
    setCommitted((previous) => new Map(previous).set(task.id, completed));
    setWritingTask(task.id, false);
    try {
      await refresh();
    } catch (error) {
      setRefreshFailed(true);
      setError(task.id, refreshFailedMessage(task.content, error));
    }
  }

  async function retryRefresh() {
    setRefreshing(true);
    try {
      await refresh();
    } catch (error) {
      setErrors((previous) => {
        const next = new Map(previous);
        for (const id of committed.keys()) {
          const content =
            tasks.find((task) => task.id === id)?.content ?? "未知任务";
          next.set(id, refreshFailedMessage(content, error));
        }
        return next;
      });
    } finally {
      setRefreshing(false);
    }
  }

  return {
    errors: [...errors.values()],
    refreshFailed,
    refreshing,
    retryRefresh,
    toggle,
    isLocked: (id: number) =>
      writing.has(id) || committed.has(id) || refreshing || refreshFailed,
  };
}
