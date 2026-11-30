import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { cleanupRestorePrevious } from "@/lib/backup";
import type { WorkspaceStatus } from "@/lib/workspace";
import { ConfirmationDialog } from "./ConfirmationDialog";

export function SafetyBackupsCard({
  status,
  disabled,
  onBusyChange,
  onCleaned,
}: {
  status: WorkspaceStatus;
  disabled: boolean;
  onBusyChange: (busy: boolean) => void;
  onCleaned: () => Promise<void>;
}) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [error, setError] = useState("");
  const locked = useRef(false);
  const cleanupButton = useRef<HTMLButtonElement>(null);
  const resultMessage = useRef<HTMLParagraphElement>(null);
  useEffect(() => {
    if (message && !open && !busy) resultMessage.current?.focus();
  }, [message, open, busy]);
  const reread = async () => {
    if (locked.current || disabled) return;
    locked.current = true;
    setBusy(true);
    onBusyChange(true);
    try {
      await onCleaned();
      setError("");
    } catch (reason) {
      setError(
        `清理已完成，但状态读取失败：${String(reason)}。请重新读取状态，不必再次清理。`,
      );
    } finally {
      locked.current = false;
      setBusy(false);
      onBusyChange(false);
    }
  };
  const cleanup = async () => {
    if (locked.current || disabled) return;
    locked.current = true;
    setBusy(true);
    onBusyChange(true);
    setError("");
    try {
      await cleanupRestorePrevious();
      setMessage("遗留恢复副本已清理。");
      try {
        await onCleaned();
      } catch (reason) {
        setError(
          `清理已完成，但状态读取失败：${String(reason)}。请重新读取状态，不必再次清理。`,
        );
      }
    } catch (reason) {
      setError(
        `${String(reason)}。请保留副本，按提示处理后重试；需要找回数据时先从安全备份恢复。`,
      );
    } finally {
      setOpen(false);
      locked.current = false;
      setBusy(false);
      onBusyChange(false);
    }
  };
  return (
    <Card className="shadow-none">
      <CardHeader>
        <CardTitle>恢复前安全备份</CardTitle>
      </CardHeader>
      <CardContent className="space-y-4 text-sm">
        <p className="leading-6 text-muted-foreground">
          每次加载数据库或恢复前自动生成并校验，保留最近 3
          份。需要找回原数据时，可在「数据管理 → 从备份恢复」中选择此目录内的
          .tqbackup 文件。
        </p>
        <p className="select-text break-all rounded bg-muted p-3 font-mono text-xs">
          {status.safetyBackupsPath}
        </p>
        {status.interruptedRestore && (
          <p role="status" className="leading-6">
            上次恢复或加载数据库未完成，已保留恢复前数据。请检查记录后再继续操作。
          </p>
        )}
        {status.hasRestorePrevious && !message && (
          <div className="space-y-3 rounded-lg border bg-muted/40 p-4">
            <p className="leading-6">
              检测到 .restore-previous/
              遗留恢复副本。应用不会自动删除；请先核对当前数据和安全备份，再确认清理。
            </p>
            <Button
              ref={cleanupButton}
              variant="outline"
              disabled={disabled || busy}
              onClick={() => {
                setMessage("");
                setOpen(true);
              }}
            >
              清理遗留副本…
            </Button>
          </div>
        )}
        {message && (
          <p
            ref={resultMessage}
            tabIndex={-1}
            role="status"
            className="rounded-md focus:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          >
            {message}
          </p>
        )}
        {error && (
          <p
            role="alert"
            className="break-words rounded-lg border bg-destructive/10 p-3 leading-6"
          >
            {error}
          </p>
        )}
        {message && error && (
          <Button
            variant="outline"
            disabled={disabled || busy}
            onClick={() => void reread()}
          >
            重新读取状态
          </Button>
        )}
        {busy && !open && <p role="status">正在重新读取状态…</p>}
        <ConfirmationDialog
          returnFocus={cleanupButton}
          open={open}
          title="清理遗留恢复副本"
          description="将永久删除 .restore-previous/ 中的遗留副本。请先核对当前数据并确认安全备份可用。此操作无法撤销。"
          busy={busy}
          confirmLabel="确认清理"
          onCancel={() => {
            if (!busy) setOpen(false);
          }}
          onConfirm={() => void cleanup()}
        >
          {busy && (
            <p role="status" className="mt-4">
              正在清理遗留恢复副本…
            </p>
          )}
        </ConfirmationDialog>
      </CardContent>
    </Card>
  );
}
