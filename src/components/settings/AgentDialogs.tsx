import { useState, type FormEvent, type ReactNode } from "react";
import { Dialog } from "radix-ui";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { SelectField } from "@/components/ui/select";
import { errorText } from "@/lib/ai";
import {
  CLIENT_LABELS,
  PLATFORM_LABELS,
  type Client,
  type NewAgentInput,
  type Permission,
  type Platform,
} from "@/lib/agents";

const contentClass =
  "fixed top-1/2 left-1/2 z-50 max-h-[calc(100vh-3rem)] w-[calc(100%-3rem)] max-w-md -translate-x-1/2 -translate-y-1/2 overflow-y-auto rounded-xl border bg-card p-6 text-card-foreground shadow-lg focus:outline-none";

function Shell({
  open,
  onClose,
  title,
  description,
  children,
  persistent = false,
}: {
  open: boolean;
  onClose: () => void;
  title: string;
  description: string;
  children: ReactNode;
  /** Only an explicit button closes it: no Esc, no outside click. */
  persistent?: boolean;
}) {
  return (
    <Dialog.Root
      open={open}
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-background/80 backdrop-blur-sm" />
        <Dialog.Content
          className={contentClass}
          onEscapeKeyDown={persistent ? (e) => e.preventDefault() : undefined}
          onInteractOutside={persistent ? (e) => e.preventDefault() : undefined}
        >
          <Dialog.Title className="text-lg font-medium">{title}</Dialog.Title>
          <Dialog.Description className="mt-3 text-sm leading-6 text-muted-foreground">
            {description}
          </Dialog.Description>
          {children}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

const clientOptions = (Object.keys(CLIENT_LABELS) as Client[]).map((value) => ({
  value,
  label: CLIENT_LABELS[value],
}));

const permissionOptions: { value: Permission; label: string; hint: string }[] =
  [
    {
      value: "read",
      label: "只读",
      hint: "只读：查询规则、选品数据和分析结果",
    },
    {
      value: "read-submit",
      label: "只读 + 提交",
      hint: "只读 + 提交：另可领任务、提交候选和报告段落（仍需人审批）（相关工具随 #64 上线）",
    },
  ];

const defaultName = (client: Client, platform: Platform) =>
  `${CLIENT_LABELS[client]} · ${PLATFORM_LABELS[platform]}`;

export function NewAgentDialog({
  open,
  platform,
  onClose,
  onCreate,
}: {
  open: boolean;
  platform: Platform;
  onClose: () => void;
  /** Resolves null once created, or an error; the form stays filled on failure. */
  onCreate: (input: NewAgentInput) => Promise<string | null>;
}) {
  const [client, setClient] = useState<Client>("claude-code");
  const [name, setName] = useState(defaultName("claude-code", platform));
  const [nameEdited, setNameEdited] = useState(false);
  const [permission, setPermission] = useState<Permission>("read");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  const reset = () => {
    setError("");
    setClient("claude-code");
    setName(defaultName("claude-code", platform));
    setNameEdited(false);
    setPermission("read");
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy || !name.trim()) return;
    setBusy(true);
    setError("");
    const failure = await onCreate({ name: name.trim(), client, permission });
    setBusy(false);
    if (failure) setError(failure);
    else reset();
  };

  return (
    <Shell
      open={open}
      onClose={() => {
        if (busy) return;
        reset();
        onClose();
      }}
      title="新建 Agent"
      description="一台电脑上的一个客户端算一个 Agent。创建后显示一次令牌。"
    >
      <form className="mt-5 space-y-4" onSubmit={(e) => void submit(e)}>
        <div className="space-y-1.5">
          <label id="new-agent-client" className="text-sm font-medium">
            客户端
          </label>
          <SelectField
            aria-labelledby="new-agent-client"
            value={client}
            options={clientOptions}
            disabled={busy}
            onValueChange={(value) => {
              const next = value as Client;
              setClient(next);
              if (!nameEdited) setName(defaultName(next, platform));
            }}
          />
        </div>
        <div className="space-y-1.5">
          <label htmlFor="new-agent-name" className="text-sm font-medium">
            名称
          </label>
          <Input
            id="new-agent-name"
            value={name}
            disabled={busy}
            onChange={(event) => {
              setName(event.target.value);
              setNameEdited(true);
            }}
          />
        </div>
        <fieldset className="space-y-2">
          <legend className="text-sm font-medium">权限</legend>
          {permissionOptions.map((option) => (
            <label
              key={option.value}
              className="flex items-start gap-2 text-sm"
            >
              <input
                type="radio"
                name="new-agent-permission"
                className="mt-1 accent-primary"
                checked={permission === option.value}
                disabled={busy}
                onChange={() => setPermission(option.value)}
              />
              <span>
                <span className="font-medium">{option.label}</span>
                <span className="block text-xs leading-5 text-muted-foreground">
                  {option.hint}
                </span>
              </span>
            </label>
          ))}
        </fieldset>
        {error && (
          <p role="alert" className="break-words text-sm text-destructive">
            {error}
          </p>
        )}
        <div className="flex flex-wrap justify-end gap-3">
          <Dialog.Close asChild>
            <Button type="button" variant="outline" disabled={busy}>
              取消
            </Button>
          </Dialog.Close>
          <Button type="submit" disabled={busy || !name.trim()}>
            {busy ? "正在创建…" : "创建"}
          </Button>
        </div>
      </form>
    </Shell>
  );
}

/** Shows a freshly issued token once; the caller drops it on close. */
export function TokenDialog({
  revealed,
  onClose,
}: {
  revealed: { name: string; token: string } | null;
  onClose: () => void;
}) {
  const [copyNote, setCopyNote] = useState("");
  const close = () => {
    setCopyNote("");
    onClose();
  };
  return (
    <Shell
      open={revealed !== null}
      onClose={close}
      persistent
      title={`${revealed?.name ?? ""} 的令牌`}
      description="把令牌写入下方「接入配置」第 1 步的环境变量。关闭后无法再次查看，遗失只能重置令牌。"
    >
      {revealed && (
        <div className="mt-5 space-y-4">
          <code className="block break-all rounded-md border bg-muted/40 p-3 font-mono text-xs leading-5">
            {revealed.token}
          </code>
          {copyNote && (
            <p role="status" className="text-sm text-muted-foreground">
              {copyNote}
            </p>
          )}
          <div className="flex flex-wrap justify-end gap-3">
            <Button
              variant="outline"
              onClick={() => {
                writeText(revealed.token).then(
                  () => setCopyNote("已复制令牌。"),
                  (failure) => setCopyNote(`复制失败：${errorText(failure)}`),
                );
              }}
            >
              复制令牌
            </Button>
            <Button onClick={close}>我已保存，关闭</Button>
          </div>
        </div>
      )}
    </Shell>
  );
}

export function ResetTokenDialog({
  name,
  busy,
  error,
  onClose,
  onConfirm,
}: {
  name: string | null;
  busy: boolean;
  /** Failure of the last reset attempt, shown inside the dialog. */
  error: string;
  onClose: () => void;
  onConfirm: () => void;
}) {
  return (
    <Shell
      open={name !== null}
      onClose={() => {
        if (!busy) onClose();
      }}
      title="重置令牌？"
      description={`「${name ?? ""}」的旧令牌会立即失效，使用它的客户端需要换成新令牌。`}
    >
      {error && (
        <p role="alert" className="mt-4 break-words text-sm text-destructive">
          {error}
        </p>
      )}
      <div className="mt-6 flex flex-wrap justify-end gap-3">
        <Dialog.Close asChild>
          <Button variant="outline" disabled={busy}>
            取消
          </Button>
        </Dialog.Close>
        <Button variant="destructive" disabled={busy} onClick={onConfirm}>
          确认重置
        </Button>
      </div>
    </Shell>
  );
}
