import { useEffect, useRef, useState } from "react";
import { Archive, FileCheck, History, LoaderCircle } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardHeader,
  CardTitle,
  CardDescription,
  CardContent,
} from "@/components/ui/card";
import {
  createBackup,
  verifyBackup,
  prepareRestore,
  confirmRestore,
  cancelRestore,
  type CreatedBackup,
  type BackupSummary,
  type RestorePreparation,
} from "@/lib/backup";
import { ConfirmationDialog } from "./ConfirmationDialog";

type Action = "create" | "verify" | "prepare" | "confirm" | "cancel";
type Result =
  | { kind: "created"; data: CreatedBackup }
  | { kind: "verified"; data: BackupSummary }
  | { kind: "restored"; safetyBackupFileName: string }
  | { kind: "error"; action: Action; message: string };
interface Props {
  disabled: boolean;
  onBusyChange: (busy: boolean) => void;
  onRestored: () => void;
  onRestoreFailed: () => void;
  connectionState?: "loading" | "ready" | "error";
}
const progress: Record<Action, string> = {
  create: "正在选择保存位置、创建并校验备份，请稍候…",
  verify: "正在选择并校验备份文件，请稍候…",
  prepare: "正在选择备份、校验并准备恢复，请稍候…",
  confirm: "正在生成安全备份并替换本机数据，请勿退出应用…",
  cancel: "正在取消恢复并清理暂存副本…",
};

function Summary({ data }: { data: BackupSummary }) {
  return (
    <dl className="grid gap-3 text-sm sm:grid-cols-2">
      <div>
        <dt className="text-muted-foreground">备份创建时间</dt>
        <dd className="mt-1 break-words">{data.createdAt}</dd>
      </div>
      <div>
        <dt className="text-muted-foreground">来源平台</dt>
        <dd className="mt-1">
          {data.sourcePlatform === "macos" ? "macOS" : "Windows"}
        </dd>
      </div>
      <div>
        <dt className="text-muted-foreground">数据库版本</dt>
        <dd className="mt-1">schema {data.schemaVersion}</dd>
      </div>
    </dl>
  );
}

export function BackupWorkspace({
  disabled,
  onBusyChange,
  onRestored,
  onRestoreFailed,
  connectionState = "ready",
}: Props) {
  const locked = useRef(false);
  const token = useRef<string | null>(null);
  const [action, setAction] = useState<Action | null>(null);
  const [preview, setPreview] = useState<RestorePreparation | null>(null);
  const [result, setResult] = useState<Result | null>(null);
  const restoreButton = useRef<HTMLButtonElement>(null);
  const restoreFocusPending = useRef(false);
  const busy = action !== null || preview !== null;
  useEffect(() => {
    if (restoreFocusPending.current && !disabled && !busy) {
      restoreButton.current?.focus();
      restoreFocusPending.current = false;
    }
  }, [disabled, busy]);
  useEffect(
    () => () => {
      if (token.current)
        void cancelRestore(token.current).catch(() => undefined);
    },
    [],
  );
  const finish = () => {
    locked.current = false;
    setAction(null);
    onBusyChange(false);
  };
  const fail = (operation: Action, reason: unknown) => {
    setResult({
      kind: "error",
      action: operation,
      message: reason instanceof Error ? reason.message : String(reason),
    });
  };
  const start = async (operation: "create" | "verify" | "prepare") => {
    if (locked.current || disabled) return;
    locked.current = true;
    setAction(operation);
    onBusyChange(true);
    setResult(null);
    try {
      if (operation === "create") {
        const data = await createBackup();
        if (data) setResult({ kind: "created", data });
      } else if (operation === "verify") {
        const data = await verifyBackup();
        if (data) setResult({ kind: "verified", data });
      } else {
        const data = await prepareRestore();
        if (data) {
          token.current = data.token;
          setPreview(data);
          setAction(null);
          return;
        }
      }
    } catch (reason) {
      fail(operation, reason);
    }
    finish();
  };
  const cancel = async () => {
    if (!token.current || action) return;
    setAction("cancel");
    const currentToken = token.current;
    token.current = null;
    try {
      await cancelRestore(currentToken);
    } catch (reason) {
      fail("cancel", reason);
    }
    setPreview(null);
    finish();
  };
  const confirm = async () => {
    if (!token.current || action) return;
    setAction("confirm");
    const currentToken = token.current;
    token.current = null;
    try {
      const data = await confirmRestore(currentToken);
      setResult({ kind: "restored", ...data });
      onRestored();
    } catch (reason) {
      fail("confirm", reason);
      onRestoreFailed();
    }
    restoreFocusPending.current = true;
    setPreview(null);
    finish();
  };
  return (
    <>
      <Card className="shadow-none">
        <CardHeader>
          <CardTitle>完整备份与恢复</CardTitle>
          <CardDescription>
            备份包含全部客户与业务资料，请存放在可信位置。备份文件不加密。
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-5">
          <div className="flex flex-wrap gap-3">
            <Button
              disabled={disabled || busy}
              onClick={() => void start("create")}
            >
              <Archive aria-hidden="true" />
              创建备份
            </Button>
            <Button
              variant="outline"
              disabled={disabled || busy}
              onClick={() => void start("verify")}
            >
              <FileCheck aria-hidden="true" />
              校验备份文件
            </Button>
            <Button
              ref={restoreButton}
              variant="outline"
              disabled={disabled || busy}
              onClick={() => void start("prepare")}
            >
              <History aria-hidden="true" />
              从备份恢复
            </Button>
          </div>
          {disabled && !busy && result?.kind !== "restored" && (
            <p className="text-sm leading-6 text-muted-foreground">
              请先连接桌面本地工作空间。浏览器预览无法创建、校验或恢复备份。
            </p>
          )}
          {action && (
            <p
              role="status"
              className="flex items-start gap-2 text-sm leading-6"
            >
              <LoaderCircle
                className="mt-1 size-4 shrink-0 animate-spin motion-reduce:animate-none"
                aria-hidden="true"
              />
              {progress[action]}
            </p>
          )}
          {result?.kind === "created" && (
            <section
              role="status"
              className="space-y-2 rounded-lg border bg-muted/40 p-4 text-sm"
            >
              <h3 className="font-medium">备份已完成</h3>
              <p className="select-text break-all">{result.data.fileName}</p>
              <p>
                {result.data.size.toLocaleString()} 字节 · schema{" "}
                {result.data.schemaVersion}
              </p>
              <p>创建时间：{result.data.createdAt}</p>
            </section>
          )}
          {result?.kind === "verified" && (
            <section
              role="status"
              className="space-y-4 rounded-lg border bg-muted/40 p-4 text-sm"
            >
              <h3 className="font-medium">备份校验通过</h3>
              <Summary data={result.data} />
              <p>
                客户 {result.data.counts.customers} · 订单{" "}
                {result.data.counts.orders} · 资料{" "}
                {result.data.counts.knowledgeDocuments}
              </p>
              <p className="text-muted-foreground">
                本机数据未改动。需要恢复时，请选择「从备份恢复」。
              </p>
            </section>
          )}
          {result?.kind === "restored" && (
            <section
              role="status"
              className="space-y-2 rounded-lg border bg-muted/40 p-4 text-sm"
            >
              <h3 className="font-medium">备份恢复成功</h3>
              <p className="select-text break-all">
                原数据的安全备份：safety-backups/{result.safetyBackupFileName}
              </p>
              <p>
                {connectionState === "loading"
                  ? "正在重新读取工作空间和各模块，请稍候。"
                  : connectionState === "error"
                    ? "恢复已完成，但工作空间读取失败。请使用上方「重试」重新连接，无需再次恢复。"
                    : "工作空间已重新连接，可切换页面查看恢复后的数据。各模块会重新读取记录，无需重启。"}
              </p>
            </section>
          )}
          {result?.kind === "error" && (
            <section
              role="alert"
              className="space-y-2 rounded-lg border bg-destructive/10 p-4 text-sm leading-6"
            >
              <h3 className="font-medium">
                {result.action === "create"
                  ? "备份未完成"
                  : result.action === "cancel"
                    ? "取消恢复未完成"
                    : result.action === "confirm"
                      ? "恢复未完成"
                      : "备份未通过校验或无法读取"}
              </h3>
              <p className="select-text break-words">{result.message}</p>
              <p>
                {/更新版本|升级应用|高版本/.test(result.message)
                  ? "请先升级 TradeQuill，再重新选择此备份。"
                  : /过期|失效/.test(result.message)
                    ? "请重新选择备份，核对摘要后再确认恢复。"
                    : result.action === "create"
                      ? "请检查可用空间和保存位置权限，再重新创建备份。"
                      : result.action === "cancel"
                        ? "请重新选择备份；如仍无法清理，请退出并重新打开应用。"
                        : "请按上述原因处理；可重新选择可信的 .tqbackup 文件。若提示回滚未完成，请重启应用完成恢复；需要找回原数据时，请在设置显示的安全备份目录中选择所列文件。"}
              </p>
            </section>
          )}
          <p className="text-sm leading-6 text-muted-foreground">
            CSV / Excel
            导入与导出仍未实现，也不能代替包含资料与附件的完整备份。暂不提供定时备份或备份加密。
          </p>
        </CardContent>
      </Card>
      <ConfirmationDialog
        returnFocus={restoreButton}
        open={preview !== null}
        title="确认恢复备份"
        description="当前全部客户、交易与资料将被备份内容替换"
        busy={action !== null}
        confirmLabel="替换为此备份"
        onCancel={() => void cancel()}
        onConfirm={() => void confirm()}
      >
        {preview && (
          <div className="mt-5 space-y-4">
            <Summary data={preview.backup} />
            {preview.backup.schemaVersion < preview.targetSchemaVersion && (
              <p className="text-sm">
                将升级到 schema {preview.targetSchemaVersion}
              </p>
            )}
            <table className="w-full text-left text-sm">
              <caption className="sr-only">恢复前后数据数量</caption>
              <thead>
                <tr className="border-b">
                  <th className="py-2 font-medium" scope="col">
                    记录
                  </th>
                  <th scope="col" className="font-medium">
                    当前数据
                  </th>
                  <th scope="col" className="font-medium">
                    备份内容
                  </th>
                </tr>
              </thead>
              <tbody>
                {(
                  [
                    ["客户", "customers"],
                    ["订单", "orders"],
                    ["资料", "knowledgeDocuments"],
                  ] as const
                ).map(([label, key]) => (
                  <tr key={key} className="border-b">
                    <th scope="row" className="py-2 font-normal">
                      {label}
                    </th>
                    <td>{preview.current[key]}</td>
                    <td>{preview.backup.counts[key]}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            <p className="text-sm leading-6 text-muted-foreground">
              只做整体替换，不合并数据。确认后先为当前数据生成并校验安全备份，保留最近
              3 份。
            </p>
            {action && (
              <p role="status" className="text-sm leading-6">
                {progress[action]}
              </p>
            )}
          </div>
        )}
      </ConfirmationDialog>
    </>
  );
}
