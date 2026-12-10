import { useCallback, useEffect, useRef, useState } from "react";
import {
  ArrowRight,
  BookOpen,
  Bot,
  BriefcaseBusiness,
  Check,
  ChevronRight,
  CircleAlert,
  CircleHelp,
  CircleCheck,
  Database,
  Feather,
  FileUp,
  FolderArchive,
  LayoutDashboard,
  LoaderCircle,
  Moon,
  RefreshCw,
  Settings2,
  ShieldCheck,
  Sun,
  Users,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Badge } from "@/components/ui/badge";
import { Separator } from "@/components/ui/separator";
import { CustomerWorkspace } from "@/components/business/CustomerWorkspace";
import { LeadWorkspace } from "@/components/business/LeadWorkspace";
import { ConversationWorkspace } from "@/components/business/ConversationWorkspace";
import { emptyConversation, rememberConversation } from "@/lib/conversation";
import { FollowUpWorkspace } from "@/components/business/FollowUpWorkspace";
import { CatalogWorkspace } from "@/components/catalog/CatalogWorkspace";
import { AiSettingsCard } from "@/components/settings/AiSettingsCard";
import { ChatWorkspace } from "@/components/chat/ChatWorkspace";
import { BackupWorkspace } from "@/components/backup/BackupWorkspace";
import { SafetyBackupsCard } from "@/components/backup/SafetyBackupsCard";
import { SearchSettingsCard } from "@/components/settings/SearchSettingsCard";
import { AgentAccessCard } from "@/components/settings/AgentAccessCard";
import {
  UnsavedChangesProvider,
  useGuardedNavigation,
  useNavigationSaving,
} from "@/components/ui/unsaved-changes";
import { useTheme } from "@/hooks/use-theme";
import { useDailyReminder } from "@/hooks/use-daily-reminder";
import { ProductTour, useProductTour } from "@/components/tour/ProductTour";
import {
  getBusinessSnapshot,
  taskBucket,
  localDateValue,
  type BusinessSnapshot,
} from "@/lib/business";
import {
  getWorkspaceStatus,
  importDatabase,
  type WorkspaceStatus,
} from "@/lib/workspace";
import { AmazonOpsOverview } from "@/components/amazon/AmazonOpsOverview";
import { TaskBoard } from "@/components/amazon/TaskBoard";
import { amazonPages } from "@/components/amazon/pages";
import { CommerceWorkspace } from "@/components/commerce/CommerceWorkspace";
import {
  getCommerceSnapshot,
  type CommerceSnapshot,
  type CommerceRoute,
} from "@/lib/commerce";
import "./App.css";
import { version } from "../package.json";

const workspacePages = [
  { id: "overview", label: "工作台", icon: LayoutDashboard },
  { id: "customers", label: "客户管理", icon: Users },
  { id: "business", label: "业务管理", icon: BriefcaseBusiness },
  { id: "catalog", label: "产品与知识库", icon: BookOpen },
  { id: "chat", label: "AI 对话", icon: Bot },
] as const;
const systemPages = [
  { id: "data", label: "数据管理", icon: FolderArchive },
  { id: "settings", label: "设置", icon: Settings2 },
] as const;
const navGroups = [
  { id: "workspace", label: "工作空间", pages: workspacePages },
  { id: "amazon", label: "亚马逊运营 · 团队", pages: amazonPages },
  { id: "system", label: "系统", pages: systemPages },
] as const;
const pages = [...workspacePages, ...amazonPages, ...systemPages];
const implementedAmazonPages = new Set<string>([
  "ops-overview",
  "ops-board",
  "ops-agents",
]);
type Page = (typeof pages)[number]["id"];
type StorageState =
  | { kind: "loading" }
  | { kind: "ready"; data: WorkspaceStatus }
  | { kind: "error"; message: string };
type ImportState =
  { kind: "idle" | "busy" } | { kind: "done" | "error"; message: string };
type BusinessState =
  | { kind: "idle" | "loading" }
  | { kind: "ready"; data: BusinessSnapshot }
  | { kind: "error"; message: string };

function App() {
  return (
    <UnsavedChangesProvider>
      <Workspace />
    </UnsavedChangesProvider>
  );
}

function Workspace() {
  const guard = useGuardedNavigation();
  const formSaving = useNavigationSaving();
  const [page, setPageNow] = useState<Page>("overview");
  const setPage = (next: Page) => {
    if (next !== page) guard(() => setPageNow(next));
  };
  const [storage, setStorage] = useState<StorageState>({ kind: "loading" });
  const [chatOpened, setChatOpened] = useState(false);
  if (page === "chat" && !chatOpened) setChatOpened(true);
  const [business, setBusiness] = useState<BusinessState>({ kind: "idle" });
  const [attempt, setAttempt] = useState(0);
  const [backupBusy, setBackupBusy] = useState(false);
  const [reconnecting, setReconnecting] = useState(false);
  const importing = useRef(false);
  const [importState, setImportState] = useState<ImportState>({
    kind: "idle",
  });
  const [customerSection, setCustomerSection] = useState<
    "records" | "leads" | "conversation"
  >("records");
  const [businessSection, setBusinessSection] = useState<
    "followups" | "commerce"
  >("followups");
  const [commerceRoute, setCommerceRoute] = useState<CommerceRoute>({
    kind: "products",
  });
  const [commerce, setCommerce] = useState<CommerceSnapshot | null>(null);
  const [commerceError, setCommerceError] = useState("");
  const [commerceLoading, setCommerceLoading] = useState(false);
  const snapshotVersion = useRef(0);
  const refreshCommerce = useCallback(async () => {
    const version = snapshotVersion.current;
    setCommerceLoading(true);
    try {
      const data = await getCommerceSnapshot();
      if (version !== snapshotVersion.current) return;
      setCommerce(data);
      setCommerceError("");
    } catch (error) {
      if (version !== snapshotVersion.current) return;
      setCommerceError(error instanceof Error ? error.message : String(error));
      throw error;
    } finally {
      if (version === snapshotVersion.current) setCommerceLoading(false);
    }
  }, []);
  const openCommerce = (route: CommerceRoute) => {
    if (
      page === "business" &&
      businessSection === "commerce" &&
      JSON.stringify(route) === JSON.stringify(commerceRoute)
    )
      return;
    guard(() => {
      setCommerceRoute(route);
      setBusinessSection("commerce");
      setPageNow("business");
    });
  };

  const { dark, toggleTheme } = useTheme();
  const tour = useProductTour();
  const activePage = pages.find((item) => item.id === page)!;
  const amazonPage = amazonPages.find((item) => item.id === page);
  const workspaceBusy =
    backupBusy || reconnecting || importState.kind === "busy";
  const reminderMessage = useDailyReminder(
    storage.kind === "ready" && !workspaceBusy,
    attempt,
  );

  const refreshBusiness = useCallback(async () => {
    const version = snapshotVersion.current;
    try {
      const data = await getBusinessSnapshot();
      if (version !== snapshotVersion.current) return;
      setBusiness({ kind: "ready", data });
    } catch (error) {
      if (version !== snapshotVersion.current) return;
      setBusiness((current) =>
        current.kind === "ready"
          ? current
          : {
              kind: "error",
              message: error instanceof Error ? error.message : String(error),
            },
      );
      throw error;
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    getWorkspaceStatus().then(
      (data) => {
        if (!cancelled) setStorage({ kind: "ready", data });
      },
      (error: unknown) => {
        if (!cancelled)
          setStorage({
            kind: "error",
            message: error instanceof Error ? error.message : String(error),
          });
      },
    );
    return () => {
      cancelled = true;
    };
  }, [attempt]);

  useEffect(() => {
    if (storage.kind !== "ready") {
      setBusiness({ kind: "idle" });
      return;
    }
    setBusiness({ kind: "loading" });
    void refreshBusiness().catch(() => undefined);
  }, [refreshBusiness, storage.kind]);

  useEffect(() => {
    if (storage.kind !== "ready") {
      setCommerce(null);
      return;
    }
    void refreshCommerce().catch(() => undefined);
  }, [storage.kind, refreshCommerce, page]);

  useEffect(() => {
    if (page !== "settings")
      setImportState((state) =>
        state.kind === "busy" ? state : { kind: "idle" },
      );
  }, [page]);

  const refreshAll = async () => {
    await Promise.all([refreshBusiness(), refreshCommerce()]);
  };

  const retry = useCallback(() => {
    setReconnecting(true);
    setStorage({ kind: "loading" });
    setAttempt((value) => value + 1);
  }, []);

  const reconnectWorkspace = useCallback(() => {
    // A replacement may commit before returning an error. Drop old replies and
    // module sessions, then let workspace_status determine which data is usable.
    snapshotVersion.current += 1;
    setBusiness({ kind: "idle" });
    setCommerce(null);
    setCommerceError("");
    setCommerceLoading(false);
    setCommerceRoute({ kind: "products" });
    setBusinessSection("followups");
    // Its links pointed into the old database, so the whole in-memory draft goes.
    rememberConversation(emptyConversation());
    retry();
  }, [retry]);

  useEffect(() => {
    if (storage.kind !== "loading") setReconnecting(false);
  }, [storage.kind]);

  const refreshWorkspaceStatus = async () => {
    const data = await getWorkspaceStatus();
    setStorage({ kind: "ready", data });
  };

  const loadDatabase = async () => {
    if (importing.current || workspaceBusy || storage.kind !== "ready") return;
    importing.current = true;
    setImportState({ kind: "busy" });
    try {
      const backup = await importDatabase();
      if (backup === null) {
        setImportState({ kind: "idle" });
        return;
      }
      setImportState({
        kind: "done",
        message: `已加载所选数据库。原数据的安全备份：safety-backups/${backup}`,
      });
      reconnectWorkspace();
    } catch (error) {
      setImportState({
        kind: "error",
        message: error instanceof Error ? error.message : String(error),
      });
      reconnectWorkspace();
    } finally {
      importing.current = false;
    }
  };

  return (
    <div className="flex min-h-screen bg-background text-foreground">
      <a
        href="#main-content"
        className="sr-only fixed top-3 left-3 z-50 rounded bg-primary px-4 py-2 text-primary-foreground focus:not-sr-only"
      >
        跳到主要内容
      </a>
      <aside className="sticky top-0 flex h-screen w-56 shrink-0 flex-col border-r bg-sidebar p-4">
        <div className="flex items-center gap-3 px-2 py-5">
          <div className="flex size-10 items-center justify-center rounded-xl bg-primary text-primary-foreground">
            <Feather className="size-5" aria-hidden="true" />
          </div>
          <div>
            <p className="text-lg font-semibold tracking-tight">TradeQuill</p>
            <p className="text-xs text-muted-foreground">个人外贸工作台</p>
          </div>
        </div>
        <nav
          aria-label="主要导航"
          className="-mx-1 min-h-0 flex-1 space-y-5 overflow-y-auto px-1 py-2 dark:scheme-dark"
        >
          {navGroups.map((group) => (
            <div
              key={group.id}
              data-tour={`nav-${group.id}`}
              role="group"
              aria-labelledby={`nav-${group.id}`}
              className="space-y-1"
            >
              <p
                id={`nav-${group.id}`}
                className="mb-2 px-3 text-xs font-medium text-muted-foreground"
              >
                {group.label}
              </p>
              {group.pages.map(({ id, label, icon: Icon }) => (
                <Button
                  key={id}
                  data-tour={`nav-${id}`}
                  variant={page === id ? "secondary" : "ghost"}
                  className="h-11 w-full justify-start gap-3"
                  aria-current={page === id ? "page" : undefined}
                  disabled={formSaving || workspaceBusy}
                  onClick={() => setPage(id)}
                >
                  <Icon className="size-4" aria-hidden="true" />
                  {label}
                </Button>
              ))}
            </div>
          ))}
        </nav>
        {formSaving && (
          <p role="status" className="mt-3 px-3 text-xs text-muted-foreground">
            正在处理当前输入，完成后可切换页面。
          </p>
        )}
        <div className="shrink-0 space-y-4 px-2 pt-4">
          <div className="rounded-lg border bg-background p-3">
            <ShieldCheck
              className="mb-2 size-4 text-primary"
              aria-hidden="true"
            />
            <p className="text-sm font-medium">客户与订单留在本机</p>
            <p className="mt-1 text-xs leading-relaxed text-muted-foreground">
              只有亚马逊运营同步到团队
            </p>
          </div>
          <p className="pb-1 text-xs text-muted-foreground">
            TradeQuill <span className="float-right">v{version}</span>
          </p>
        </div>
      </aside>

      <div className="min-w-0 flex-1">
        <header className="flex h-16 items-center justify-between border-b px-8">
          <div className="flex items-center gap-2 text-sm">
            <span className="text-muted-foreground">
              {amazonPage ? "团队空间" : "个人空间"}
            </span>
            <ChevronRight
              className="size-3 text-muted-foreground"
              aria-hidden="true"
            />
            {amazonPage && (
              <>
                <span className="text-muted-foreground">亚马逊运营</span>
                <ChevronRight
                  className="size-3 text-muted-foreground"
                  aria-hidden="true"
                />
              </>
            )}
            <span>{activePage.label}</span>
          </div>
          <div className="flex items-center gap-3">
            <Badge variant="outline" data-tour="header-status">
              {amazonPage ? "未连接团队" : "本地模式"}
            </Badge>
            <Button
              variant="ghost"
              size="icon"
              aria-label="功能导览"
              title="功能导览"
              data-tour="tour-trigger"
              onClick={tour.start}
            >
              <CircleHelp aria-hidden="true" />
            </Button>
            <Button
              variant="ghost"
              size="icon"
              aria-label={dark ? "切换到浅色主题" : "切换到深色主题"}
              onClick={toggleTheme}
            >
              {dark ? <Sun aria-hidden="true" /> : <Moon aria-hidden="true" />}
            </Button>
          </div>
        </header>

        <main
          id="main-content"
          tabIndex={-1}
          className="mx-auto max-w-6xl space-y-7 p-8 focus:outline-none"
        >
          <div>
            <p className="mb-2 text-xs font-medium tracking-widest text-muted-foreground">
              TRADEQUILL / WORKSPACE
            </p>
            <h1 className="text-3xl font-semibold tracking-tight">
              {page === "overview"
                ? "让每一次业务往来，井然有序。"
                : activePage.label}
            </h1>
            <p className="mt-3 text-sm leading-6 text-muted-foreground">
              {page === "overview"
                ? "统一整理客户、询盘、报价、样品与下一步跟进。"
                : page === "customers"
                  ? "围绕客户卡片归档每一次业务往来。"
                  : page === "business"
                    ? "维护产品、供应商、报价、订单与经营测算，安排后续跟进。"
                    : page === "catalog"
                      ? "维护产品档案、确认资料并在本机检索，整理竞品对比。公开搜索和 AI 均为可选，默认关闭。"
                      : page === "chat"
                        ? "向已配置的模型临时提问、改写或整理思路。只发送你输入的内容和本会话历史，记录只存本机。"
                        : amazonPage
                          ? page === "ops-overview"
                            ? "每一步里，人、Agent、平台和数据源各自负责什么。"
                            : page === "ops-board"
                              ? "建选品任务，按状态跟进进度，处理暂停、异常和重跑。"
                              : page === "ops-agents"
                                ? "外部 Agent 经本机 MCP 服务接入，平台连接卖家精灵。"
                                : "亚马逊运营模块的规划页面。"
                          : "一个专注、轻量的本地外贸工作空间。"}
            </p>
          </div>

          {storage.kind !== "ready" && (
            <div
              role="status"
              className="flex items-center gap-3 rounded-lg border bg-muted/40 p-4 text-sm"
            >
              {storage.kind === "loading" ? (
                <>
                  <LoaderCircle
                    className="size-4 animate-spin motion-reduce:animate-none"
                    aria-hidden="true"
                  />
                  正在连接本地工作区…
                </>
              ) : (
                <>
                  <Database className="size-4 shrink-0" aria-hidden="true" />
                  <p className="min-w-0 flex-1 break-words">
                    {storage.message}
                  </p>
                  <Button variant="outline" size="sm" onClick={retry}>
                    <RefreshCw aria-hidden="true" />
                    重试
                  </Button>
                </>
              )}
            </div>
          )}

          {storage.kind === "ready" && storage.data.interruptedRestore && (
            <p
              role="status"
              className="flex items-center gap-3 rounded-lg border bg-muted/40 p-4 text-sm"
            >
              <CircleAlert className="size-4 shrink-0" aria-hidden="true" />
              上次恢复或加载数据库未完成，已保留恢复前数据。
            </p>
          )}

          {storage.kind === "ready" && business.kind === "error" && (
            <div
              role="alert"
              className="flex items-center gap-3 rounded-lg border bg-destructive/10 p-4 text-sm"
            >
              <Database className="size-4 shrink-0" aria-hidden="true" />
              <p className="min-w-0 flex-1 break-words">
                无法读取业务数据：{business.message}
              </p>
              <Button
                variant="outline"
                size="sm"
                onClick={() => void refreshBusiness().catch(() => undefined)}
              >
                <RefreshCw aria-hidden="true" /> 重试
              </Button>
            </div>
          )}

          {page === "overview" && (
            <>
              <div className="grid gap-4 xl:grid-cols-3">
                {[
                  {
                    title: "客户关系",
                    text:
                      business.kind === "ready"
                        ? `${business.data.customers.length} 位客户 · ${business.data.inquiries.length} 条询盘`
                        : "集中整理客户资料与每一次沟通。",
                    icon: Users,
                    target: "customers" as Page,
                  },
                  {
                    title: "业务进展",
                    text:
                      business.kind === "ready"
                        ? `${business.data.quotes.length} 条报价 · ${business.data.samples.length} 份样品`
                        : "为报价、样品与跟进建立清晰脉络。",
                    icon: BriefcaseBusiness,
                    target: "business" as Page,
                  },
                  {
                    title: "产品与知识库",
                    text: "集中维护产品参数，整理资料与 FAQ 并在本机检索。",
                    icon: BookOpen,
                    target: "catalog" as Page,
                  },
                ].map(({ title, text, icon: Icon, target }) => (
                  <Card key={target} className="shadow-none">
                    <CardHeader>
                      <Icon
                        className="mb-4 size-5 text-primary"
                        aria-hidden="true"
                      />
                      <CardTitle>{title}</CardTitle>
                      <CardDescription className="leading-6">
                        {text}
                      </CardDescription>
                    </CardHeader>
                    <CardContent>
                      <Button
                        variant="ghost"
                        className="-ml-3"
                        onClick={() => setPage(target)}
                      >
                        查看模块
                        <ArrowRight aria-hidden="true" />
                      </Button>
                    </CardContent>
                  </Card>
                ))}
              </div>
              <Card className="shadow-none">
                <CardHeader>
                  <div className="flex items-center justify-between">
                    <CardTitle>工作空间已起步</CardTitle>
                    <Badge variant="secondary">本地业务工作台</Badge>
                  </div>
                  <CardDescription>
                    客户主线已接入本地 SQLite，数据只经明确的桌面命令访问。
                  </CardDescription>
                </CardHeader>
                <CardContent className="space-y-5">
                  <div className="grid gap-4 lg:grid-cols-2">
                    {[
                      "独立桌面窗口",
                      "浅色与深色主题",
                      "本地数据库连接",
                      "客户与业务主线",
                    ].map((label) => (
                      <div
                        key={label}
                        className="flex items-center gap-3 text-sm"
                      >
                        {label === "本地数据库连接" &&
                        storage.kind !== "ready" ? (
                          <Database
                            className="size-4 text-muted-foreground"
                            aria-hidden="true"
                          />
                        ) : (
                          <Check
                            className="size-4 text-primary"
                            aria-hidden="true"
                          />
                        )}
                        <span>
                          {label}
                          {label === "本地数据库连接" &&
                          storage.kind !== "ready"
                            ? "（待连接）"
                            : ""}
                        </span>
                      </div>
                    ))}
                  </div>
                  <Separator />
                  <p className="text-sm leading-6 text-muted-foreground">
                    {business.kind === "ready"
                      ? (() => {
                          const today = localDateValue();
                          const todayCount = business.data.tasks.filter(
                            (task) => taskBucket(task, today) === "today",
                          ).length;
                          const overdueCount = business.data.tasks.filter(
                            (task) => taskBucket(task, today) === "overdue",
                          ).length;
                          return `今日有 ${todayCount} 项待办，另有 ${overdueCount} 项逾期未完成。可在数据管理中创建、校验和恢复完整备份。`;
                        })()
                      : "正在读取客户与业务记录。完整备份与恢复位于数据管理，CSV / Excel 导入导出仍未实现。"}
                  </p>
                </CardContent>
              </Card>
            </>
          )}

          {(page === "customers" || page === "business") &&
            business.kind === "loading" && (
              <Card className="shadow-none">
                <CardContent className="flex min-h-64 items-center justify-center gap-3 text-sm text-muted-foreground">
                  <LoaderCircle
                    className="size-4 animate-spin motion-reduce:animate-none"
                    aria-hidden="true"
                  />
                  正在读取业务记录…
                </CardContent>
              </Card>
            )}

          {page === "customers" && business.kind === "ready" && (
            <div className="space-y-5">
              <nav aria-label="客户工作区" className="flex flex-wrap gap-2">
                <Button
                  variant={
                    customerSection === "records" ? "default" : "outline"
                  }
                  aria-current={
                    customerSection === "records" ? "page" : undefined
                  }
                  onClick={() => setCustomerSection("records")}
                >
                  客户档案
                </Button>
                <Button
                  variant={customerSection === "leads" ? "default" : "outline"}
                  aria-current={
                    customerSection === "leads" ? "page" : undefined
                  }
                  onClick={() => setCustomerSection("leads")}
                >
                  线索智搜
                </Button>
                <Button
                  variant={
                    customerSection === "conversation" ? "default" : "outline"
                  }
                  aria-current={
                    customerSection === "conversation" ? "page" : undefined
                  }
                  onClick={() => setCustomerSection("conversation")}
                >
                  沟通分析
                </Button>
              </nav>
              {/* Both stay mounted so switching sections keeps drafts and in-flight searches. */}
              <div hidden={customerSection !== "records"}>
                <CustomerWorkspace
                  snapshot={business.data}
                  refresh={refreshAll}
                  commerce={commerce ?? undefined}
                  openCommerce={openCommerce}
                />
              </div>
              <div hidden={customerSection !== "leads"}>
                <LeadWorkspace />
              </div>
              <div hidden={customerSection !== "conversation"}>
                <ConversationWorkspace snapshot={business.data} />
              </div>
            </div>
          )}

          {page === "business" && business.kind === "ready" && (
            <div className="space-y-5">
              <nav aria-label="业务工作区" className="flex flex-wrap gap-2">
                <Button
                  variant={
                    businessSection === "followups" ? "default" : "outline"
                  }
                  aria-current={
                    businessSection === "followups" ? "page" : undefined
                  }
                  disabled={formSaving}
                  onClick={() => {
                    if (businessSection !== "followups")
                      guard(() => setBusinessSection("followups"));
                  }}
                >
                  跟进日历
                </Button>
                <Button
                  variant={
                    businessSection === "commerce" ? "default" : "outline"
                  }
                  aria-current={
                    businessSection === "commerce" ? "page" : undefined
                  }
                  disabled={formSaving}
                  onClick={() => {
                    if (businessSection !== "commerce")
                      guard(() => setBusinessSection("commerce"));
                  }}
                >
                  产品、报价与订单
                </Button>
              </nav>
              {businessSection === "followups" ? (
                <FollowUpWorkspace
                  snapshot={business.data}
                  refresh={refreshBusiness}
                  reminderMessage={reminderMessage}
                  openCustomers={() => setPage("customers")}
                />
              ) : (
                <>
                  {commerceError && (
                    <div
                      role="alert"
                      className="space-y-3 rounded-lg border bg-destructive/10 p-4 text-sm"
                    >
                      <p>
                        交易数据刷新失败：{commerceError}
                        。已显示的记录可能不是最新结果。
                      </p>
                      <Button
                        variant="outline"
                        disabled={commerceLoading}
                        onClick={() => void refreshAll().catch(() => undefined)}
                      >
                        重试刷新交易数据
                      </Button>
                    </div>
                  )}
                  {!commerce && commerceLoading && (
                    <p role="status" className="text-sm">
                      正在读取产品、报价与订单…
                    </p>
                  )}
                  {commerce && (
                    <CommerceWorkspace
                      snapshot={commerce}
                      business={business.data}
                      refresh={refreshAll}
                      route={commerceRoute}
                      navigate={openCommerce}
                    />
                  )}
                </>
              )}
            </div>
          )}

          {page === "catalog" && storage.kind === "ready" && (
            <CatalogWorkspace />
          )}

          {/* Kept mounted once opened, so a reply keeps streaming while other pages are used. */}
          {chatOpened && storage.kind === "ready" && (
            <div hidden={page !== "chat"}>
              <ChatWorkspace
                key={attempt}
                active={page === "chat"}
                onOpenSettings={() => setPage("settings")}
              />
            </div>
          )}

          {page === "ops-overview" && <AmazonOpsOverview />}

          {page === "ops-board" && storage.kind === "ready" && (
            <TaskBoard key={attempt} />
          )}

          {page === "ops-agents" && <AgentAccessCard />}

          {amazonPage && !implementedAmazonPages.has(page) && (
            <Card className="shadow-none">
              <CardHeader>
                <CardTitle>{amazonPage.label}尚未实现</CardTitle>
                <CardDescription className="leading-6">
                  这里是规划中的页面，目前没有可用功能，也不读取或保存数据。
                </CardDescription>
              </CardHeader>
            </Card>
          )}

          {page === "data" && (
            <BackupWorkspace
              disabled={storage.kind !== "ready" || workspaceBusy}
              onBusyChange={setBackupBusy}
              onRestored={reconnectWorkspace}
              onRestoreFailed={reconnectWorkspace}
              connectionState={storage.kind}
            />
          )}

          {page === "settings" && (
            <Card className="shadow-none">
              <CardHeader>
                <CardTitle>本地工作空间</CardTitle>
                <CardDescription>
                  业务数据保存在系统的应用数据目录中。
                </CardDescription>
              </CardHeader>
              <CardContent className="space-y-5">
                <div className="flex items-center justify-between">
                  <span className="text-sm">外观</span>
                  <Button variant="outline" onClick={toggleTheme}>
                    {dark ? "切换浅色" : "切换深色"}
                  </Button>
                </div>
                <div className="flex items-center justify-between gap-6">
                  <div>
                    <span className="text-sm">功能导览</span>
                    <p className="mt-1 text-sm text-muted-foreground">
                      逐步介绍各区域的用途，首次启动时自动出现。
                    </p>
                  </div>
                  <Button variant="outline" onClick={tour.start}>
                    重新查看
                  </Button>
                </div>
                <Separator />
                {storage.kind === "ready" ? (
                  <dl className="space-y-5 text-sm">
                    <div>
                      <dt className="mb-2 text-muted-foreground">数据库位置</dt>
                      <dd className="select-text break-all rounded bg-muted p-3 font-mono text-xs">
                        {storage.data.databasePath}
                      </dd>
                    </div>
                    <div>
                      <dt className="mb-2 text-muted-foreground">附件目录</dt>
                      <dd className="select-text break-all rounded bg-muted p-3 font-mono text-xs">
                        {storage.data.attachmentsPath}
                      </dd>
                    </div>
                    <div className="flex justify-between">
                      <dt className="text-muted-foreground">数据库版本</dt>
                      <dd>{storage.data.schemaVersion}</dd>
                    </div>
                  </dl>
                ) : (
                  <p className="text-sm text-muted-foreground">
                    连接成功后将显示本地数据位置。
                  </p>
                )}
                <Separator />
                <section
                  className="space-y-3"
                  aria-labelledby="import-database"
                >
                  <div className="flex items-start justify-between gap-6">
                    <div>
                      <h3 id="import-database" className="text-sm font-medium">
                        加载数据库文件
                      </h3>
                      <p className="mt-1 text-sm leading-6 text-muted-foreground">
                        从项目根目录或 NAS 选择 TradeQuill
                        数据库文件（tradequill.sqlite3），用它替换本机数据。只读取一次，不会同步，也不修改所选文件；替换前自动生成安全备份（.tqbackup，保留最近
                        3 份）。
                      </p>
                    </div>
                    <Button
                      variant="outline"
                      className="shrink-0"
                      disabled={storage.kind !== "ready" || workspaceBusy}
                      aria-busy={importState.kind === "busy"}
                      onClick={() => void loadDatabase()}
                    >
                      {importState.kind === "busy" ? (
                        <LoaderCircle
                          className="animate-spin motion-reduce:animate-none"
                          aria-hidden="true"
                        />
                      ) : (
                        <FileUp aria-hidden="true" />
                      )}
                      选择文件…
                    </Button>
                  </div>
                  <div role="status">
                    {(importState.kind === "busy" ||
                      (importState.kind === "done" &&
                        storage.kind === "loading")) && (
                      <p className="text-sm text-muted-foreground">
                        正在加载数据库并刷新工作空间，请稍候。完成前暂时无法编辑业务数据。
                      </p>
                    )}
                    {importState.kind === "done" && (
                      <p className="flex items-start gap-2 break-all rounded-lg border bg-muted/40 p-3 text-sm">
                        <CircleCheck
                          className="mt-0.5 size-4 shrink-0"
                          aria-hidden="true"
                        />
                        {importState.message}
                      </p>
                    )}
                  </div>
                  {importState.kind === "error" && (
                    <p
                      role="alert"
                      className="flex items-start gap-2 break-words rounded-lg border bg-destructive/10 p-3 text-sm"
                    >
                      <CircleAlert
                        className="mt-0.5 size-4 shrink-0"
                        aria-hidden="true"
                      />
                      {importState.message}
                    </p>
                  )}
                </section>
                <Separator />
                <p className="text-sm leading-6 text-muted-foreground">
                  不进行云端同步或遥测；AI
                  服务默认关闭，可在下方自行配置。数据库文件只能手动加载，不会自动同步；完整备份与恢复请前往「数据管理」。
                </p>
              </CardContent>
            </Card>
          )}

          {page === "settings" && storage.kind === "ready" && (
            <SafetyBackupsCard
              status={storage.data}
              disabled={workspaceBusy}
              onBusyChange={setBackupBusy}
              onCleaned={refreshWorkspaceStatus}
            />
          )}

          {page === "settings" && storage.kind === "ready" && (
            <>
              <AiSettingsCard />
              <SearchSettingsCard />
            </>
          )}
        </main>
      </div>
      {tour.open && <ProductTour onClose={tour.finish} />}
    </div>
  );
}

export default App;
