import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { Dialog } from "radix-ui";
import { Button } from "@/components/ui/button";

const STORAGE_KEY = "tradequill-tour";

/** Highlighted element is found by `data-tour="<target>"`; no target centers the card. */
type TourStep = { target?: string; title: string; body: string };

export const tourSteps: TourStep[] = [
  {
    title: "欢迎使用 TradeQuill",
    body: "用几步认识各个区域。随时按 Esc 或点「跳过」结束，之后可在顶栏的「功能导览」按钮或设置页重新查看。",
  },
  {
    target: "nav-workspace",
    title: "工作空间",
    body: "个人业务都在这一组，数据只保存在本机。工作台汇总今日待办和各模块入口。",
  },
  {
    target: "nav-customers",
    title: "客户管理",
    body: "客户档案记录询盘、报价、样品和跟进；线索智搜用公开搜索找潜在客户；沟通分析帮你整理与客户的对话。",
  },
  {
    target: "nav-business",
    title: "业务管理",
    body: "跟进日历安排下一步；「产品、报价与订单」维护供应商、报价单、订单成本和经营统计。",
  },
  {
    target: "nav-catalog",
    title: "产品与知识库",
    body: "维护产品档案和资料，在本机检索，整理问答草稿和竞品对比。",
  },
  {
    target: "nav-chat",
    title: "AI 对话",
    body: "在设置页配置模型服务后，可在这里多轮提问，并在 DeepSeek、ChatGPT 和 Claude 之间切换。只发送你输入的内容，记录只存本机。",
  },
  {
    target: "nav-amazon",
    title: "亚马逊运营 · 团队",
    body: "团队选品、成本、竞品与补货的规划区。目前可用运营总览说明页和「Agent 与数据源」，其余页面尚未实现。",
  },
  {
    target: "nav-data",
    title: "数据管理",
    body: "创建、校验和恢复完整备份。备份文件不加密，请存放在可信位置。",
  },
  {
    target: "nav-settings",
    title: "设置",
    body: "切换主题、查看本地数据位置、手动加载数据库文件，以及配置可选的 AI 模型和公开搜索（默认关闭）。",
  },
  {
    target: "header-status",
    title: "当前空间",
    body: "顶栏显示你所在的空间：个人页面为「本地模式」，亚马逊运营页面在接入团队前显示「未连接团队」。",
  },
  {
    target: "tour-trigger",
    title: "随时重看",
    body: "忘了某个入口在哪，点这里重新播放导览；设置页也有同样的入口。",
  },
];

function tourSeen() {
  try {
    return localStorage.getItem(STORAGE_KEY) === "done";
  } catch {
    return false;
  }
}

/** Opens once on first launch; `start` replays it from the first step. */
export function useProductTour() {
  const [open, setOpen] = useState(() => !tourSeen());
  const finish = useCallback(() => {
    try {
      localStorage.setItem(STORAGE_KEY, "done");
    } catch {
      // Storage unavailable: the tour simply shows again next launch.
    }
    setOpen(false);
  }, []);
  return { open, start: () => setOpen(true), finish };
}

type Rect = { top: number; left: number; width: number; height: number };
const PAD = 6;
const GAP = 12;
const MARGIN = 16;

function findTarget(step: TourStep) {
  return step.target
    ? document.querySelector<HTMLElement>(`[data-tour="${step.target}"]`)
    : null;
}

function clamp(value: number, min: number, max: number) {
  return Math.max(min, Math.min(value, Math.max(min, max)));
}

/** Prefer the right side (sidebar targets), then below, then above. */
function placeCard(target: Rect | null, width: number, height: number) {
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  if (!target)
    return {
      left: Math.max(MARGIN, (vw - width) / 2),
      top: Math.max(MARGIN, (vh - height) / 2),
    };
  const right = target.left + target.width;
  const bottom = target.top + target.height;
  if (right + GAP + width + MARGIN <= vw)
    return {
      left: right + GAP,
      top: clamp(target.top, MARGIN, vh - height - MARGIN),
    };
  const left = clamp(
    target.left + target.width / 2 - width / 2,
    MARGIN,
    vw - width - MARGIN,
  );
  if (bottom + GAP + height + MARGIN <= vh) return { left, top: bottom + GAP };
  return { left, top: Math.max(MARGIN, target.top - GAP - height) };
}

export function ProductTour({ onClose }: { onClose: () => void }) {
  const [index, setIndex] = useState(0);
  const [target, setTarget] = useState<Rect | null>(null);
  const [position, setPosition] = useState<{
    left: number;
    top: number;
  } | null>(null);
  // Radix mounts portal content one render late, so measure once the card exists.
  const [card, setCard] = useState<HTMLDivElement | null>(null);
  const primary = useRef<HTMLButtonElement>(null);
  // Radix only returns focus to its own Dialog.Trigger, which this tour has none of.
  const [returnFocus] = useState(() => document.activeElement as HTMLElement);
  const step = tourSteps[index];
  const last = index === tourSteps.length - 1;

  const measure = useCallback(() => {
    const element = findTarget(step);
    const box = element?.getBoundingClientRect();
    // A nav group can be taller than the scrolling sidebar; spotlight only its visible part.
    const clip = element?.closest("nav")?.getBoundingClientRect();
    const top = Math.max(box?.top ?? 0, clip?.top ?? -Infinity);
    const bottom = Math.min(box?.bottom ?? 0, clip?.bottom ?? Infinity);
    const rect =
      box && box.width > 0
        ? {
            top: top - PAD,
            left: box.left - PAD,
            width: box.width + PAD * 2,
            height: Math.max(0, bottom - top) + PAD * 2,
          }
        : null;
    setTarget(rect);
    if (card) setPosition(placeCard(rect, card.offsetWidth, card.offsetHeight));
  }, [card, step]);

  useLayoutEffect(() => {
    findTarget(step)?.scrollIntoView?.({ block: "nearest" });
    measure();
    primary.current?.focus();
  }, [measure, step]);

  useEffect(() => {
    window.addEventListener("resize", measure);
    window.addEventListener("scroll", measure, true);
    return () => {
      window.removeEventListener("resize", measure);
      window.removeEventListener("scroll", measure, true);
    };
  }, [measure]);

  const next = () => (last ? onClose() : setIndex(index + 1));
  const previous = () => setIndex(Math.max(0, index - 1));

  return (
    <Dialog.Root open onOpenChange={(open) => !open && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50" />
        <div
          aria-hidden="true"
          className={
            target
              ? "pointer-events-none fixed z-50 rounded-xl ring-2 ring-primary shadow-[0_0_0_9999px_rgb(0_0_0/0.55)] transition-all duration-200 motion-reduce:transition-none"
              : "pointer-events-none fixed inset-0 z-50 bg-black/55"
          }
          style={target ?? undefined}
        />
        <Dialog.Content
          ref={setCard}
          aria-describedby="tour-step-body"
          className="fixed z-50 w-80 max-w-[calc(100vw-2rem)] rounded-xl border bg-card p-5 text-card-foreground shadow-lg focus:outline-none"
          style={position ?? { opacity: 0 }}
          onOpenAutoFocus={(event) => {
            event.preventDefault();
            primary.current?.focus();
          }}
          onCloseAutoFocus={(event) => {
            event.preventDefault();
            returnFocus?.focus();
          }}
          onPointerDownOutside={(event) => event.preventDefault()}
          onKeyDown={(event) => {
            if (event.key === "ArrowRight" && !last) next();
            if (event.key === "ArrowLeft") previous();
          }}
        >
          <p className="text-xs text-muted-foreground" aria-live="polite">
            第 {index + 1} / {tourSteps.length} 步
          </p>
          <Dialog.Title className="mt-1 text-base font-medium">
            {step.title}
          </Dialog.Title>
          <p id="tour-step-body" className="mt-2 text-sm leading-6">
            {step.body}
          </p>
          <div className="mt-5 flex items-center gap-2">
            {!last && (
              <Button variant="ghost" className="-ml-2.5" onClick={onClose}>
                跳过
              </Button>
            )}
            <div className="ml-auto flex gap-2">
              {index > 0 && (
                <Button variant="outline" onClick={previous}>
                  上一步
                </Button>
              )}
              <Button ref={primary} onClick={next}>
                {last ? "完成" : "下一步"}
              </Button>
            </div>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
