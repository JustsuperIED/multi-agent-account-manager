// Only the manager uses this channel. Code OSS webviews do not get Tauri IPC.
import { invoke } from "@tauri-apps/api/core";
import { escapeHtml as esc, tHtml as tr, t } from "../i18n";

interface Action {
  menu: "chatMessage" | "statusBar" | "commandPalette" | "sidebar";
  command: string;
  title: string;
  owner: string;
}
interface Status {
  ready: boolean;
  running: boolean;
  version: string;
  url: string;
  sha: string;
  actions: Action[];
  output: { id: string; text: string } | null;
}

let current: Status | undefined;
let changed: (() => void) | undefined;
let timer: number | undefined;
let search = "";
export function bindCodeSearch() {
  const input = document.querySelector<HTMLInputElement>("#wb-code-search");
  if (!input) return;
  input.oninput = () => { search = input.value; };
  input.onkeydown = ev => {
    if (ev.key === "Enter" && !ev.isComposing) {
      ev.preventDefault();
      document.querySelector<HTMLButtonElement>('[data-wb-id="code:extensions"]')?.click();
    }
  };
}
const request = (request: object) => invoke<Status>("code_workbench_request", { request });
const actionId = (a: Action) => "code:" + a.owner + ":" + a.command + ":" + a.menu;
const uniqueActions = () => (current?.actions ?? []).filter((a,i,all) => a.menu !== "chatMessage"
  && all.findIndex(b => b.menu !== "chatMessage" && b.owner === a.owner && b.command === a.command) === i);

function apply(status: Status) {
  const previous = current;
  current = status;
  if (timer !== undefined) window.clearTimeout(timer);
  if (current.running) timer = window.setTimeout(() => void refresh(), 1800);
  if (previous?.running !== current.running || previous?.output?.id !== current.output?.id ||
    previous?.ready !== current.ready || JSON.stringify(previous?.actions) !== JSON.stringify(current.actions)) changed?.();
}

async function refresh() {
  try { apply(await request({ op: "status" })); }
  catch {
    // A picker or installation may hold the backend lock.
    if (current?.running) timer = window.setTimeout(() => void refresh(), 3000);
  }
}

export async function initCodeWorkbench(repaint: () => void) {
  changed = repaint;
  await refresh();
}

export const codeReady = () => current?.ready === true;
export function codePalette() {
  if (!current) return [];
  return [
    { label: t("Code 工作台与 VSIX 扩展"), tag: "Code OSS", action: "workbench-run", payload: "code:home" },
    ...uniqueActions().map(a => ({ label: a.title, tag: a.owner, action: "workbench-run", payload: actionId(a) })),
  ];
}

function button(id: string, label: string, primary = false) {
  return `<button type="button" class="mini-btn ${primary ? "primary" : ""}" data-wb-action="run"
    data-wb-id="${esc("code:" + id)}">${esc(label)}</button>`;
}

export function codeStatusBar() {
  if (!current?.running && !current?.output) return "";
  const chip = (id: string, title: string, hint: string) => `<button type="button" class="glass-cmd-pill wb-code-chip"
    data-code-action="${esc(id)}" title="${esc(hint)}">${esc(title)}</button>`;
  return (current.output ? chip("code:home", t("查看扩展结果"), "Code OSS") : "") +
    (current.actions.find(a => a.menu === "statusBar")
      ? chip("code:status", "Code ●", t("扩展状态栏命令")) : "");
}

export function codeMenu(menu: "message" | "sidebar" | "statusBar") {
  if (!current?.ready) return "";
  const type = menu === "message" ? "chatMessage" : menu;
  const entries = current.actions.filter(a => a.menu === type).map(a =>
    button(actionId(a).slice(5), a.owner + "  ·  " + a.title)).join("");
  if (menu === "statusBar") return entries;
  if (menu === "message") return button("share", t("在 Code 工作台打开这条消息")) + entries;
  return button("open", t("打开 Code 工作台")) + entries;
}

export function codeEntry() {
  if (!current) return "";
  return `<section class="wb-code-intro"><div><strong>Code OSS</strong> · Node.js · VSIX
    <div class="modal-hint">${tr("使用 VS Code 扩展 API、编辑器、调试器和 Open VSX 市场。")}</div></div>
    ${button("home", t(current.output ? "查看扩展结果" : "Code 工作台与 VSIX 扩展"), true)}</section>`;
}

export function codePage() {
  if (!current) return "";
  const { output, ready, running, version, url, sha } = current;
  const note = tr("Node 扩展以当前系统用户身份运行，可读写本机文件、启动进程和联网。请只安装你信任的扩展。");
  const header = `<div class="wb-code-title"><strong>Code OSS</strong><span>VSCodium ${esc(version)}</span>
    <span class="plugin-trust-badge ${running ? "verified" : ""}">${tr(running ? "运行中" : ready ? "已安装" : "未安装")}</span></div>`;
  if (!ready) return header + `
    <div>${tr("首次使用将从 VSCodium 官方发布页下载约 100 MB 的运行包，校验后在本机解压。")}</div>
    <div class="wb-code-note">${note}</div>
    <div class="wb-actions">${button("prepare", t("下载并安装运行包"), true)}${button("offline", t("选择离线运行包"))}</div>
    <details><summary>${tr("下载地址与校验值")}</summary><p><code>${esc(url)}</code></p>
      <code>SHA-256 ${esc(sha)}</code><p>${button("url", t("复制下载地址"))}</p></details>`;
  return header + `
    ${output ? `<section class="wb-code-output"><strong>${tr("来自 Code 工作台的文本")}</strong>
      <pre class="wb-output" dir="auto">${esc(output.text)}</pre>
      <div class="wb-actions">${button("copy", t("复制结果"), true)}${button("clear", t("清除结果"))}</div></section>` : ""}
    <div class="wb-actions">${button("open", t("打开 Code 工作台"), true)}${!running ? button("browser", t("使用系统浏览器打开")) : ""}
      ${button("installed", t("管理已安装扩展"))}
      ${button("starter", t("打开示例源码"))}${button("debug", t("查看运行中的扩展"))}</div>
    <div class="wb-code-search"><input type="search" id="wb-code-search" class="modal-input" maxlength="64"
      placeholder="${tr("搜索 Open VSX 扩展")}" aria-label="${tr("搜索 Open VSX 扩展")}" value="${esc(search)}">${button("extensions", t("扩展市场"))}</div>
    <div class="modal-hint">${tr("可从聊天消息菜单分享正文，在编辑器选区右键菜单中将文本交回叠号。")}</div>
    <div class="wb-code-note">${note}</div>
    ${running ? `<div class="modal-hint">${tr("导入本地 VSIX 前请保存工作并关闭 Code 工作台。")}</div>
      <div>${button("close", t("关闭 Code 工作台"))}</div>` :
      `<div>${tr("选择本地文件后将直接安装到独立的工作台配置中。")}</div>
       <div class="wb-actions">${button("installVsix", t("安装本地 VSIX"))}${button("sample", t("安装 Text Lab 示例"))}</div>`}
    <div class="wb-actions">${uniqueActions().map(a => button(actionId(a).slice(5), a.title)).join("")}</div>`;
}

export async function runCode(id: string, message?: string): Promise<string> {
  const s = current;
  if (!s) throw Error(t("Code 工作台不可用"));
  const key = id.slice(5);
  if (key === "home" || key === "status") { await refresh(); return ""; }
  if (key === "copy" || key === "url") {
    await navigator.clipboard.writeText(key === "url" ? s.url : s.output?.text ?? "");
    return t("已复制");
  }
  if (key === "clear" && s.output) {
    const result = await request({ op: "clear", id: s.output.id });
    apply(result);
    return "";
  }
  if (key === "prepare" || key === "offline") {
    apply(await request({ op: "prepare", offline: key === "offline" }));
    return "";
  }
  if (key === "installVsix" || key === "sample" || key === "close") {
    const result = await request({ op: key });
    apply(result);
    return key === "sample" ? t("示例已安装。打开 Code 工作台后可从消息菜单运行。") : "";
  }
  let intent: object | undefined;
  if (key === "extensions") intent = { kind: key, query: search.trim() };
  else if (["installed", "starter", "debug"].includes(key)) intent = { kind: key };
  else if (key === "share" && message) intent = { kind: "message", text: message };
  else if (key !== "open" && key !== "browser") {
    const a = s.actions.find(entry => actionId(entry) === id);
    if (!a || (a.menu === "chatMessage") !== !!message) throw Error(t("扩展命令已不可用"));
    intent = { kind: "command", owner: a.owner, command: a.command, text: message };
  }
  apply(await request({ op: "open", intent, browser: key === "browser" }));
  return "";
}
