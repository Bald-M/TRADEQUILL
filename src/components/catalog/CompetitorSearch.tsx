import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { catalogError } from "@/lib/catalog";
import {
  listCompetitorSearches,
  previewCompetitorQuery,
  searchCompetitor,
  searchDate,
  type CompetitorSearch as Snapshot,
  type SearchSubject,
} from "@/lib/competitors";
import {
  cancelSearchTest,
  getSearchStatus,
  type SearchStatus,
} from "@/lib/search";
import { ErrorNotice, Field } from "./CatalogForms";

type Result = Snapshot["results"][number];

/** Why a search cannot be sent yet, or an empty string. */
function notReady(status: SearchStatus | null) {
  if (!status) return "";
  if (status.settingsError) return status.settingsError;
  if (status.credentialError) return status.credentialError;
  if (!status.settings.enabled)
    return "公开搜索未启用。请在设置中启用 Brave Search 并保存 API Key。";
  if (!status.credentialStored)
    return "尚未保存 Brave Search API Key。请先在设置中保存。";
  return "";
}

/** The site of a result link, which is what identifies a company. */
function siteOf(url: string) {
  try {
    return new URL(url).origin;
  } catch {
    return "";
  }
}

/**
 * Public search for one competitor: review the query, send it, confirm the company from
 * the results and quote a snippet. Results are text only; pages are never opened.
 */
export function CompetitorSearch({
  subject,
  disabled,
  replacesSource = false,
  onSetWebsite,
  onCite,
}: {
  subject: SearchSubject;
  disabled: boolean;
  /** Citing would replace a source the user already entered. */
  replacesSource?: boolean;
  onSetWebsite: (site: string) => void;
  onCite?: (result: Result, snapshot: Snapshot) => void;
}) {
  const name = subject.name.trim();
  const model = subject.model.trim();
  const company = subject.company.trim();
  const label = [name, model, company].filter(Boolean).join(" · ");
  const [query, setQuery] = useState("");
  const [edited, setEdited] = useState(false);
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [history, setHistory] = useState<Snapshot[]>([]);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [status, setStatus] = useState<SearchStatus | null>(null);
  const request = useRef(0);
  const active = useRef(false);

  useEffect(() => {
    getSearchStatus().then(setStatus, (failure: unknown) =>
      setError(catalogError(failure)),
    );
  }, []);

  // A different competitor starts from its own query and saved searches. Editing the
  // competitor while a search runs cancels it, so nothing it returns is kept.
  useEffect(() => {
    const id = ++request.current;
    setRunning(false);
    setSnapshot(null);
    setHistory([]);
    setError("");
    setMessage("");
    setEdited(false);
    setQuery("");
    // Let a name finish being typed before reading its query and searches.
    const timer = setTimeout(() => {
      if (name)
        previewCompetitorQuery({ name, model, company }).then(
          (next) => id === request.current && setQuery(next),
          (failure: unknown) =>
            id === request.current && setError(catalogError(failure)),
        );
      listCompetitorSearches().then(
        (list) => {
          if (id !== request.current) return;
          const own = list.filter(
            (s) =>
              s.name === name && s.model === model && s.company === company,
          );
          setHistory(own);
          setSnapshot(own[0] ?? null);
        },
        (failure: unknown) =>
          id === request.current &&
          setError(`已保存的搜索读取失败：${catalogError(failure)}`),
      );
    }, 300);
    return () => {
      clearTimeout(timer);
      request.current += 1;
      if (active.current) {
        active.current = false;
        void cancelSearchTest().catch(() => false);
      }
    };
  }, [name, model, company]);

  const run = async () => {
    const id = ++request.current;
    active.current = true;
    setRunning(true);
    setError("");
    setMessage("");
    try {
      const next = await searchCompetitor({
        subject: { name, model, company },
        query,
      });
      if (id !== request.current) return;
      setSnapshot(next);
      setHistory((current) => [next, ...current]);
      setMessage(
        next.results.length
          ? "搜索完成。请核对是否为同一企业和型号，再采用网址或引用摘要。"
          : "没有结果。可以修改语句再搜，或手动填写材料。",
      );
    } catch (failure) {
      if (id === request.current) setError(catalogError(failure));
    } finally {
      if (id === request.current) {
        active.current = false;
        setRunning(false);
      }
    }
  };

  const restoreQuery = async () => {
    const id = request.current;
    try {
      const next = await previewCompetitorQuery({ name, model, company });
      if (id !== request.current) return;
      setQuery(next);
      setEdited(false);
    } catch (failure) {
      if (id === request.current) setError(catalogError(failure));
    }
  };

  const blocked = notReady(status);

  return (
    <section
      aria-label={`公开搜索：${label || "未命名对象"}`}
      className="space-y-3 rounded-md border p-3"
    >
      <p className="text-xs leading-6 text-muted-foreground">
        只把下面的搜索语句（默认含名称、型号和企业）发给设置中启用的 Brave
        公开搜索，最多 10
        条结果；不发送报告、价格或客户资料，不打开网页。每次搜索可能消耗配额或产生费用，以服务商为准。结果是搜索摘要，未读取网站；同名企业或型号请逐条核对。
      </p>
      {blocked && <p className="text-sm">{blocked}</p>}
      <Field id="competitor-query" label="搜索语句">
        <Input
          id="competitor-query"
          value={query}
          disabled={disabled || running}
          onChange={(e) => {
            setQuery(e.target.value);
            setEdited(true);
          }}
        />
      </Field>
      <div className="flex flex-wrap gap-2">
        <Button
          type="button"
          size="sm"
          disabled={disabled || running || !query.trim() || blocked !== ""}
          onClick={() => void run()}
        >
          {running ? "正在搜索…" : "发送搜索"}
        </Button>
        {running && (
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={() =>
              void cancelSearchTest().catch((failure: unknown) =>
                setError(`取消失败：${catalogError(failure)}`),
              )
            }
          >
            取消搜索
          </Button>
        )}
        {edited && (
          <Button
            type="button"
            size="sm"
            variant="ghost"
            disabled={disabled || running}
            onClick={() => void restoreQuery()}
          >
            恢复默认语句
          </Button>
        )}
      </div>
      <ErrorNotice message={error} />
      {message && (
        <p role="status" className="text-sm text-muted-foreground">
          {message}
        </p>
      )}
      {history.length > 1 && (
        <div className="space-y-1.5">
          <p className="text-sm font-medium">已保存的搜索</p>
          <div className="flex flex-wrap gap-2">
            {history.map((item) => (
              <Button
                key={item.id}
                type="button"
                size="sm"
                variant={item.id === snapshot?.id ? "default" : "outline"}
                onClick={() => setSnapshot(item)}
              >
                {searchDate(item.retrievedAt)} · {item.results.length} 条
              </Button>
            ))}
          </div>
        </div>
      )}
      {snapshot && (
        <div className="space-y-2">
          <p className="text-xs text-muted-foreground">
            语句：{snapshot.query} · 检索于 {searchDate(snapshot.retrievedAt)}
            {snapshot.omittedResults > 0 &&
              ` · 已省略 ${snapshot.omittedResults} 条（超出数量、无标题或不是公开 https 网页）`}
          </p>
          {snapshot.results.length === 0 && (
            <p className="text-sm">没有结果。</p>
          )}
          <ul className="space-y-2">
            {snapshot.results.map((result, index) => {
              const site = siteOf(result.url);
              return (
                <li
                  key={`${index}-${result.url}`}
                  className="space-y-1 rounded-md border p-2 text-sm"
                >
                  <p className="break-words font-medium">{result.title}</p>
                  <p className="break-all text-xs text-muted-foreground">
                    {result.url}（搜索摘要，未读取网站
                    {result.directory && "；平台或目录网站，不代表单个企业"}）
                  </p>
                  <p className="break-words">{result.description}</p>
                  <div className="flex flex-wrap gap-2">
                    {site && (
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        disabled={disabled || result.directory}
                        onClick={() => {
                          onSetWebsite(site);
                          setMessage(
                            `已把 ${site} 填为该对象网址，保存报告后生效。`,
                          );
                        }}
                      >
                        设为该对象网址
                      </Button>
                    )}
                    {onCite && (
                      <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        disabled={disabled}
                        onClick={() => {
                          onCite(result, snapshot);
                          setMessage(
                            "已引用到此单元格，请核对内容与摘录一致；保存报告时平台核对摘录。",
                          );
                        }}
                      >
                        {replacesSource
                          ? "替换现有来源并引用"
                          : "引用到此单元格"}
                      </Button>
                    )}
                  </div>
                </li>
              );
            })}
          </ul>
        </div>
      )}
    </section>
  );
}
