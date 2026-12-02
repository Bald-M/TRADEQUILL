import {
  Bot,
  ClipboardCheck,
  LayoutList,
  PackageCheck,
  Radar,
  Table2,
  Truck,
  Workflow,
} from "lucide-react";

export const amazonPages = [
  { id: "ops-overview", label: "运营总览", icon: Workflow },
  { id: "ops-board", label: "任务看板", icon: LayoutList },
  { id: "ops-shortlist", label: "选品简化表", icon: Table2 },
  { id: "ops-reports", label: "选品报告", icon: ClipboardCheck },
  { id: "ops-rates", label: "物流费率库", icon: Truck },
  { id: "ops-competitors", label: "竞品跟踪", icon: Radar },
  { id: "ops-replenishment", label: "补货计划", icon: PackageCheck },
  { id: "ops-agents", label: "Agent 与数据源", icon: Bot },
] as const;
