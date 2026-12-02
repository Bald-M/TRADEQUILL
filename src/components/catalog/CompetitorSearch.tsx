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
import { cancelSearchTest } from "@/lib/search";
import { ErrorNotice, Field } from "./CatalogForms";

type Result = Snapshot["results"][number];

/**
 * Public search for one competitor: review the query, send it, confirm the company from
 * the results and quote a snippet. Results are text only; pages are never opened.
 */
export function CompetitorSearch({
  subject,
  disabled,
  onSetWebsite,
  onCite,
}: {
  subject: SearchSubject;
  disabled: boolean;
  onSetWebsite?: (url: string) => void;
  onCite?: (result: Result, snapshot: Snapshot) => void;
}) {
  const label = [subject.name, subject.model].filter(Boolean).join(" ").trim();
  const [query, setQuery] = useState("");
  const [edited, setEdited] = useState(false);
  const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
  const [history, setHistory] = useState<Snapshot[]>([]);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const request = useRef(0);
  const active = useRef(false);
  const subjectKey = JSON.stringify(subject);

  // A different competitor starts from its own query and saved searches.
  useEffect(() => {
    const id = ++request.current;
    setSnapshot(null);
    setError("");
    setMessage("");
    setEdited(false);
    setQuery("");
    if (subject.name.trim())
      previewCompetitorQuery(subject).then(
        (next) => id === request.current && setQuery(next),
        (failure: unknown) =>
          id === request.current && setError(catalogError(failure)),
      );
    listCompetitorSearches().then(
      (list) => {
        if (id !== request.current) return;
        const own = list.filter((s) => s.subject === label);
        setHistory(own);
        setSnapshot(own[0] ?? null);
      },
      () => {},
    );
    return () => {
      request.current += 1;
      if (active.current) {
        active.current = false;
        void cancelSearchTest().catch(() => false);
      }
    };
    // The key covers every field the query is built from.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [subjectKey]);

  const run = async () => {
    const id = ++request.current;
    active.current = true;
    setRunning(true);
    setError("");
    setMessage("");
    try {
      const next = await searchCompetitor({ subject, query });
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

  return (
    <section
      aria-label={`公开搜索：${label || "未命名对象"}`}
      className="space-y-3 rounded-md border p-3"
    >
      <p className="text-xs leading-6 text-muted-foreground">
        只把下面的搜索语句发给设置中启用的 Brave 公开搜索（最多 10
        条结果），不发送报告、价格或客户资料，不打开网页。结果是搜索摘要，未读取网站；同名企业或型号请逐条核对。
      </p>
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
          disabled={disabled || running || !query.trim()}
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
            onClick={() =>
              void previewCompetitorQuery(subject).then(
                (next) => {
                  setQuery(next);
                  setEdited(false);
                },
                (failure: unknown) => setError(catalogError(failure)),
              )
            }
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
              ` · 已省略 ${snapshot.omittedResults} 条非公开网页`}
          </p>
          {snapshot.results.length === 0 && (
            <p className="text-sm">没有结果。</p>
          )}
          <ul className="space-y-2">
            {snapshot.results.map((result) => (
              <li
                key={result.url}
                className="space-y-1 rounded-md border p-2 text-sm"
              >
                <p className="break-words font-medium">{result.title}</p>
                <p className="break-all text-xs text-muted-foreground">
                  {result.url}（搜索摘要，未读取网站）
                </p>
                <p className="break-words">{result.description}</p>
                <div className="flex flex-wrap gap-2">
                  {onSetWebsite && (
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      disabled={disabled}
                      onClick={() => onSetWebsite(result.url)}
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
                      onClick={() => onCite(result, snapshot)}
                    >
                      引用到此单元格
                    </Button>
                  )}
                </div>
              </li>
            ))}
          </ul>
        </div>
      )}
    </section>
  );
}
