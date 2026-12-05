import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Input, Textarea } from "@/components/ui/input";
import { catalogError } from "@/lib/catalog";
import {
  cancelPageRead,
  listCompetitorPages,
  readCompetitorPage,
  searchDate,
  type CompetitorPage as Page,
  type SearchSubject,
} from "@/lib/competitors";
import { getSearchStatus, type SearchStatus } from "@/lib/search";
import { ErrorNotice, Field } from "./CatalogForms";

/** Why a page cannot be read yet, or an empty string. */
function notReady(status: SearchStatus | null) {
  if (!status) return "";
  if (status.settingsError) return status.settingsError;
  if (!status.settings.readPages)
    return "网页读取未启用。请在设置的「公开搜索服务」中启用。";
  return "";
}

/** Widens a selection to whole words and numbers ("1,234", "12.5"), as citations must
 * not cut them. A bare caret selects nothing. */
function wholeWords(text: string, start: number, end: number) {
  if (start === end) return [start, start] as const;
  const word = (i: number) => /[A-Za-z0-9]/.test(text[i] ?? "");
  const digit = (i: number) => /[0-9]/.test(text[i] ?? "");
  // A separator between two digits belongs to the number.
  const joined = (i: number) =>
    word(i) || (/[.,]/.test(text[i] ?? "") && digit(i - 1) && digit(i + 1));
  while (start > 0 && joined(start - 1) && joined(start)) start--;
  while (end < text.length && joined(end) && joined(end - 1)) end++;
  return [start, end] as const;
}

/**
 * Reads one public page for a competitor and quotes its text. Pages are shown as plain
 * text only; nothing on them runs or is followed.
 */
export function CompetitorPage({
  subject,
  website,
  disabled,
  replacesSource,
  onCite,
}: {
  subject: SearchSubject;
  website: string;
  disabled: boolean;
  /** Citing would replace a source the user already entered. */
  replacesSource: boolean;
  onCite: (page: Page, excerpt: string) => void;
}) {
  const name = subject.name.trim();
  const model = subject.model.trim();
  const company = subject.company.trim();
  const [url, setUrl] = useState(website);
  const [page, setPage] = useState<Page | null>(null);
  const [history, setHistory] = useState<Page[]>([]);
  const [running, setRunning] = useState(false);
  const [excerpt, setExcerpt] = useState("");
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [status, setStatus] = useState<SearchStatus | null>(null);
  const [listing, setListing] = useState(true);
  const request = useRef(0);
  const listRequest = useRef(0);
  const active = useRef<string | null>(null);
  const cancelled = useRef(false);

  const websiteRef = useRef(website);
  websiteRef.current = website;

  useEffect(() => {
    getSearchStatus().then(setStatus, (failure: unknown) =>
      setError(catalogError(failure)),
    );
  }, []);

  // Another subject has its own pages; a read for the old one is cancelled.
  useEffect(() => {
    request.current += 1;
    const list = ++listRequest.current;
    // Another subject starts from its own website.
    setUrl(websiteRef.current);
    setRunning(false);
    setPage(null);
    setHistory([]);
    setExcerpt("");
    setError("");
    setMessage("");
    setListing(Boolean(name));
    const timer = setTimeout(() => {
      if (!name) return;
      listCompetitorPages({ name, model, company }).then(
        (saved) => {
          if (list !== listRequest.current) return;
          setListing(false);
          // A page read meanwhile stays first.
          setHistory((current) => [
            ...current,
            ...saved.filter((p) => !current.some((c) => c.id === p.id)),
          ]);
          setPage((current) => current ?? saved[0] ?? null);
        },
        (failure: unknown) => {
          if (list !== listRequest.current) return;
          setListing(false);
          setError(`已保存的网页读取失败：${catalogError(failure)}`);
        },
      );
    }, 300);
    return () => {
      clearTimeout(timer);
      request.current += 1;
      listRequest.current += 1;
      if (active.current) {
        const requestId = active.current;
        active.current = null;
        void cancelPageRead(requestId).catch(() => false);
      }
    };
  }, [name, model, company]);

  const read = async () => {
    const id = ++request.current;
    const requestId = crypto.randomUUID();
    active.current = requestId;
    cancelled.current = false;
    setRunning(true);
    setError("");
    setMessage("");
    try {
      const next = await readCompetitorPage({
        subject: { name, model, company },
        url,
        requestId,
      });
      if (id !== request.current) return;
      setPage(next);
      setHistory((current) => [
        next,
        ...current.filter((p) => p.id !== next.id),
      ]);
      setExcerpt("");
      setMessage("读取完成。请核对是否为同一企业和型号，再选中文字引用。");
    } catch (failure) {
      if (id !== request.current) return;
      if (cancelled.current) setMessage("已取消读取，没有保存这次的网页。");
      else setError(catalogError(failure));
    } finally {
      if (id === request.current) {
        active.current = null;
        setRunning(false);
      }
    }
  };

  const blocked = notReady(status);
  const tooLong = [...excerpt].length > 1000;

  return (
    <section aria-label="读取网页" className="space-y-3 rounded-md border p-3">
      <p className="text-xs leading-6 text-muted-foreground">
        应用直接访问下面这一个网址，对方网站会看到你的网络地址；不发送报告、价格、客户资料或任何凭据。只读公开
        https 网页的文字（最多 1 MiB、20 秒、30000
        字符），不执行脚本，不登录，不绕过验证，只跟随同一网站内的跳转。网页内容是对方的说法，未经核实。
      </p>
      {blocked && <p className="text-sm">{blocked}</p>}
      <Field id="competitor-page-url" label="网页网址">
        <Input
          id="competitor-page-url"
          inputMode="url"
          value={url}
          disabled={disabled || running}
          onChange={(e) => setUrl(e.target.value)}
        />
      </Field>
      <div className="flex flex-wrap gap-2">
        <Button
          type="button"
          size="sm"
          // Stays focusable while reading: disabling a focused button loses focus.
          className="aria-disabled:pointer-events-none aria-disabled:opacity-50"
          disabled={disabled || !name || !url.trim() || blocked !== ""}
          aria-disabled={running || undefined}
          onClick={() => {
            if (!running) void read();
          }}
        >
          {running ? "正在读取…" : "读取网页"}
        </Button>
        {running && (
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={() => {
              const requestId = active.current;
              if (!requestId) return;
              cancelled.current = true;
              void cancelPageRead(requestId).catch((failure: unknown) => {
                if (active.current !== requestId) return;
                cancelled.current = false;
                setError(`取消失败：${catalogError(failure)}`);
              });
            }}
          >
            取消读取
          </Button>
        )}
      </div>
      <ErrorNotice message={error} />
      {message && (
        <p role="status" className="text-sm text-muted-foreground">
          {message}
        </p>
      )}
      {listing && (
        <p role="status" className="text-sm text-muted-foreground">
          正在读取已保存的网页…
        </p>
      )}
      {!listing && history.length === 0 && !running && (
        <p className="text-sm text-muted-foreground">
          还没有为这个对象读取过网页。
        </p>
      )}
      {history.length > 1 && (
        <div className="space-y-1.5">
          <p className="text-sm font-medium">已保存的网页</p>
          <div className="flex flex-wrap gap-2">
            {history.map((item) => (
              <Button
                key={item.id}
                type="button"
                size="sm"
                variant={item.id === page?.id ? "default" : "outline"}
                className="max-w-full"
                onClick={() => {
                  setPage(item);
                  setExcerpt("");
                }}
              >
                <span className="truncate">
                  {searchDate(item.retrievedAt)} · {item.title || item.url}
                </span>
              </Button>
            ))}
          </div>
        </div>
      )}
      {page && (
        <div className="space-y-2">
          <p className="break-words text-sm font-medium">
            {page.title || "（网页没有标题）"}
          </p>
          <p className="break-all text-xs text-muted-foreground">
            {page.url} · 读取于 {searchDate(page.retrievedAt)}（网页正文，未核实
            {page.directory && "；平台或目录网站，不代表单个企业"}
            {page.truncated && "；网页过长，只保留前 30000 字符"}）
          </p>
          <Field
            id="competitor-page-text"
            label="网页正文"
            hint="用鼠标或 Shift + 方向键选中要引用的原文；只选到半个单词或数字时自动补全。"
          >
            <Textarea
              key={page.id}
              id="competitor-page-text"
              rows={8}
              readOnly
              value={page.text}
              onSelect={(e) => {
                const { value, selectionStart, selectionEnd } = e.currentTarget;
                const [from, to] = wholeWords(
                  value,
                  selectionStart,
                  selectionEnd,
                );
                setExcerpt(from === to ? "" : value.slice(from, to).trim());
              }}
            />
          </Field>
          <p className="whitespace-pre-wrap break-words text-xs text-muted-foreground">
            {excerpt
              ? `已选 ${[...excerpt].length}/1000 字符：${[...excerpt].slice(0, 200).join("")}${[...excerpt].length > 200 ? "…" : ""}`
              : "尚未选中文字。"}
          </p>
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={disabled || !excerpt || tooLong}
            onClick={() => {
              onCite(page, excerpt);
              setMessage(
                "已引用到此单元格，请核对内容与摘录一致；保存报告时平台核对摘录。",
              );
            }}
          >
            {replacesSource ? "替换现有来源并引用" : "引用选中文字"}
          </Button>
        </div>
      )}
    </section>
  );
}
