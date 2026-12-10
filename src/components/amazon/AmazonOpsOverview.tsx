import {
  Card,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";

const steps = [
  "① 建任务",
  "② 撒网初筛",
  "③ 选品简化表",
  "④ 选品报告",
  "⑤ 团队评审",
  "⑥ 定款前排雷",
];

const roles = [
  {
    name: "人",
    note: "负责人 / 运营",
    duties: [
      "选一个类目或关键词建任务，可指定交给哪个 Agent",
      "判定 P2 风险：排除、有条件继续或补资料；可暂停、重跑",
      "找不到 1688 价时人工补价；对标红指标可放行并写理由",
      "—",
      "多人打分写意见；负责人定「留 / 砍 / 待定」",
      "试发布观察 2–3 天，至少 3 家拿样，砍价",
    ],
  },
  {
    name: "Agent",
    note: "Claude / Codex / DeepSeek 等",
    duties: [
      "—",
      "领任务，按初筛条件批量拉候选，排除 P0 / P1 类目",
      "判断六项打勾并写一句理由；按采购价上限去 1688 找货",
      "补齐六部分数据，写分析段落",
      "—",
      "—",
    ],
  },
  {
    name: "平台",
    note: "规则 / 计算 / 记录",
    duties: [
      "任务进入「待领取」",
      "预估消耗次数，多 Agent 排队限流，命中缓存不重复查",
      "算市场分层、垄断口径和各情景成本，不达标标红",
      "按模板生成报告，算综合评分和门禁",
      "汇总评分；为「留」的产品生成定款前排雷清单",
      "样品实重或新报价录入后重算利润；定款时生成定款交接",
    ],
  },
  {
    name: "数据源 / 文档",
    note: "可插拔",
    duties: [
      "—",
      "卖家精灵：选产品、关键词选品、ABA 选品",
      "卖家精灵：选市场、关键词；1688 采购价；物流费率库",
      "卖家精灵：销量趋势、谷歌趋势、评论；商标人工查 USPTO",
      "同步到腾讯文档",
      "同步到腾讯文档",
    ],
  },
];

const principles = [
  {
    title: "规则在平台里",
    text: "筛选标准、成本公式、报告模板由平台统一计算。换哪个 Agent，结果口径都一样。",
  },
  {
    title: "两头可插拔",
    text: "数据从哪来、结果写到哪去都能换，中间流程不动。",
  },
  {
    title: "成本按发货时间算",
    text: "头程、FBA 配送费、仓储费按生效期取价，淡季和旺季分开显示。",
  },
  {
    title: "硬门槛先于评分",
    text: "先排除风险，再过门禁和综合评分。任何硬门槛失败都不能被综合评分抵消。",
  },
];

export function AmazonOpsOverview() {
  return (
    <>
      <p
        role="note"
        className="rounded-lg border bg-muted/40 p-4 text-sm leading-6"
      >
        以下是规划中的选品流程与分工说明。除本页和「Agent
        与数据源」外，其余运营功能尚未实现，目前不读取也不保存运营数据。
      </p>
      <div
        role="region"
        aria-label="六步漏斗分工"
        tabIndex={0}
        className="overflow-x-auto rounded-lg border dark:scheme-dark focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
      >
        <table className="w-full min-w-[960px] table-fixed text-left text-sm">
          <caption className="sr-only">
            六步选品漏斗中人、Agent、平台、数据源的分工
          </caption>
          <thead className="bg-muted">
            <tr>
              <th scope="col" className="w-28 p-3 font-medium">
                角色
              </th>
              {steps.map((step) => (
                <th key={step} scope="col" className="p-3 font-medium">
                  {step}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {roles.map(({ name, note, duties }) => (
              <tr key={name} className="border-t align-top">
                <th scope="row" className="p-3 font-medium">
                  {name}
                  <span className="mt-1 block text-xs font-normal text-muted-foreground">
                    {note}
                  </span>
                </th>
                {duties.map((duty, index) => (
                  <td key={steps[index]} className="p-3 leading-6">
                    {duty}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="grid gap-4 lg:grid-cols-2">
        {principles.map(({ title, text }) => (
          <Card key={title} className="shadow-none">
            <CardHeader>
              <CardTitle>{title}</CardTitle>
              <CardDescription className="leading-6">{text}</CardDescription>
            </CardHeader>
          </Card>
        ))}
      </div>
    </>
  );
}
