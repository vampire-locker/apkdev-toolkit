export const sections = [
  {
    name: "APK 工具",
    nameKey: "nav.groupApk",
    items: [
      {
        id: "inspect",
        label: "查看 APK 信息",
        icon: "inspect",
        submit: "读取信息",
        desc: "读取包名、版本、SDK、启动入口、权限和支持的架构。",
        tools: "aapt",
      },
      {
        id: "browse",
        label: "浏览 APK",
        icon: "archive",
        submit: "浏览内容",
        desc: "无需反编译，直接浏览包内目录、文件大小、压缩方式并按需提取单个文件。",
        tools: "",
      },
      {
        id: "diff",
        label: "对比 APK",
        icon: "diff",
        submit: "开始对比",
        desc: "对比两个 APK 的体积、权限、签名证书、16 KB 原生库和文件变更，支持导出报告。",
        tools: "",
      },
      {
        id: "decode",
        label: "反编译 APK",
        icon: "decode",
        submit: "开始反编译",
        desc: "提取资源和 smali 文件，保留原始 DEX 分目录。",
        tools: "Java、Apktool",
        suffix: "-decoded",
        folder: true,
      },
      {
        id: "build",
        label: "回编工程",
        icon: "build",
        submit: "开始回编",
        desc: "在工程副本中回编，生成未签名的 APK。",
        tools: "Java、Apktool",
        project: true,
        suffix: "-unsigned.apk",
      },
      {
        id: "align",
        label: "对齐 APK",
        icon: "align",
        submit: "开始对齐",
        desc: "未压缩的 .so 按 16 KB 对齐，其他未压缩条目按 4 字节对齐。已对齐时原样复制。",
        tools: "zipalign",
        suffix: "-aligned.apk",
      },
      {
        id: "sign",
        label: "签名 APK",
        icon: "pen",
        submit: "开始签名",
        desc: "使用本地密钥库签名，正在检测签名工具的自动对齐能力…",
        tools: "Java、apksigner",
        sign: true,
        suffix: "-signed.apk",
      },
      {
        id: "verify",
        label: "验证 APK",
        icon: "verify",
        submit: "开始验证",
        desc: "分别检查 ZIP 对齐和签名，查看问题条目、签名方案与证书指纹。",
        tools: "Java、zipalign、apksigner",
      },
    ],
  },
  {
    name: "组合流程",
    nameKey: "nav.groupWorkflow",
    items: [
      {
        id: "release",
        label: "回编并签名",
        icon: "rocket",
        submit: "生成 APK",
        desc: "保留 DEX 分目录，回编后按需对齐，再签名并验证。结果仅保存在本机。",
        tools: "Java、Apktool、zipalign、apksigner",
        sign: true,
        project: true,
        suffix: "-release.apk",
      },
    ],
  },
  {
    name: "设备与日志",
    nameKey: "nav.groupDevice",
    items: [
      {
        id: "logcat",
        label: "应用日志",
        icon: "device",
        tools: "adb",
      },
    ],
  },
  {
    name: "Smali 合并",
    nameKey: "nav.groupSmali",
    items: [
      {
        id: "merge",
        label: "合并 smali",
        icon: "merge",
        submit: "开始合并",
        desc: "将多个 DEX 目录中的类合并至 smali，保留原始工程。",
        tools: "",
        project: true,
        suffix: "-merged",
        folder: true,
      },
      {
        id: "decode-merge",
        label: "反编译并合并",
        icon: "layers",
        submit: "开始处理",
        desc: "反编译 APK，并将各 DEX 目录中的类合并到 smali。",
        tools: "Java、Apktool",
        suffix: "-merged",
        folder: true,
      },
    ],
  },
];
export const actions = sections.flatMap((s) => s.items);
export function outputFor(action, path) {
  if (!path || !action.suffix) return "";
  const input = path.replace(/[\\/]+$/, "");
  const start = Math.max(input.lastIndexOf("/"), input.lastIndexOf("\\")) + 1;
  const parent = input.slice(0, start);
  const name = input.slice(start);
  const stem = action.project ? name : name.replace(/\.apk$/i, "");

  // Only replace final processing markers. Keep project names and parent paths intact.
  const marker = action.folder
    ? /(?:-(?:unsigned|signed|aligned|decoded|merged))+(?:-(\d+))?$/i
    : /(?:-(?:unsigned|signed|aligned))+(?:-(\d+))?$/i;
  const previous = stem.match(marker);
  let base = previous?.index ? stem.slice(0, previous.index) : stem;
  if (action.id === "release") base = base.replace(/(?:-release)+$/i, "") || stem;

  const suffix = action.suffix.replace(/\.apk$/i, "");
  const extension = action.folder ? "" : ".apk";
  const ordinal = previous?.[1];
  const suggested = base + suffix + (ordinal ? "-" + ordinal : "") + extension;
  if (suggested.toLowerCase() !== name.toLowerCase()) return parent + suggested;
  // Re-signing, realigning or merging again must never target the input itself.
  return parent + base + suffix + "-" + (Number(ordinal || 1) + 1) + extension;
}
export function basename(path) {
  return path.split(/[\\/]/).filter(Boolean).at(-1) || path;
}
export function formatTools(tools, locale = "zh-CN") {
  if (!tools) return "";
  return locale === "en" ? tools.replaceAll("、", ", ") : tools;
}
