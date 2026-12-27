import { invoke } from "@tauri-apps/api/core";
import { escapeHtml as esc, tHtml as tr, t } from "../i18n";
import type { AccountKey, ManagerSnapshot } from "../types";
import sample from "../../examples/message-lab.dhx.json?raw";
import desk from "../../examples/writing-desk.dhx.json?raw";
import { mountView, type Control } from "./webview";
import { bindCodeSearch, codeEntry, codeMenu, codePage, codePalette, codeReady, runCode } from "./code";
import "./workbench.css";

type Menu = "commandPalette" | "chatMessage" | "sidebar" | "tool";
type SettingValue = string | number | boolean;
interface Command { command: string; title: string; menu: Menu; keybinding: string | null; exportTo: string[] }
interface Manifest {
  id: string; name: string; description: string; version: string;
  permissions: string[]; activationEvents: string[]; imports: string[];
  contributes: { commands: Command[]; configuration: { key: string; title: string; default: SettingValue }[] };
}
interface Preview { manifest: Manifest; digest: string }
interface Installed extends Preview {
  lastEvent?: Output["panel"];
  enabled: boolean; active: boolean; error: string | null; settings: Record<string, SettingValue>;
}
type Approval = { token: string } & (
  | { kind: "agent"; prompt: string }
  | { kind: "command"; command: string; args: unknown; digest: string }
  | { kind: "view"; title: string; controls: Control[] }
);
interface Output { id: string; approval?: Approval | null; panel: { title?: string; text: string } | null }
interface Snapshot { items: Installed[] }
type Page =
  | { kind: "manage" }
  | { kind: "code" | "statusBar" }
  | { kind: "sidebar" }
  | { kind: "message"; text: string }
  | { kind: "review"; preview: Preview; raw: string }
  | { kind: "settings"; item: Installed; values: Record<string, SettingValue> }
  | { kind: "remove"; item: Installed }
  | { kind: "input"; command: string; value: string }
  | { kind: "approval"; id: string; pending: Approval; account: string; values: Record<string, string> }
  | { kind: "output"; result: Output };

const permissions: Record<string, string> = {
  "chat.readSelectedMessage": "仅在手动调用时读取选中的一条消息",
  "chat.readReceivedMessages": "后台读取单聊和群聊中每条已完成的助手回复正文",
  "chat.readSentMessages": "后台读取你从单聊和群聊发送的每条新消息正文",
  "accounts.readActiveProvider": "切换账号时读取服务标识",
  "agents.invoke": "请求调用 Agent 并接收回复。每次发送前都要由你确认提示词和账号",
  "agents.listProviders": "获取已启用的服务名称与标识",
  "window.webview": "展示交互面板并读取你在面板中提交的内容",
  "commands.call": "经你逐次确认后向指定扩展发送参数并读取返回值",
  storage: "在本机保存本扩展的数据",
};
const menus: Record<Menu, string> = {
  commandPalette: "命令面板", chatMessage: "消息菜单", sidebar: "侧边栏", tool: "文本工具",
};
const request = <T>(request: object) => invoke<T>("extension_workbench", { request });
let installed: Installed[] = [];
let available = false;
let lastAccount = "";
const accountKey = (key: AccountKey | null) => JSON.stringify([key?.providerId, key?.uuid]);

export async function startWorkbench(account: AccountKey | null): Promise<boolean> {
  lastAccount = accountKey(account);
  const snap = await request<Snapshot>({ op: "start" });
  available = true;
  installed = snap.items;
  return installed.some(item => item.enabled);
}

export function observeAccount(account: AccountKey | null): void {
  const key = accountKey(account);
  if (lastAccount === key) return;
  lastAccount = key;
  if (!installed.some(i => i.enabled && i.manifest.activationEvents.includes("onDidChangeActiveAccount"))) return;
  void request({ op: "accountChanged", provider: account?.providerId ?? null }).catch(() => {});
}

function contributions() {
  return installed.flatMap(item => item.enabled
    ? item.manifest.contributes.commands.map(c => ({ ...c, owner: item.manifest.name }))
    : []);
}

export function paletteItems(query: string) {
  const items = contributions().filter(c => c.menu !== "chatMessage").map(c => ({
    label: c.title, tag: c.owner, action: "workbench-run", payload: c.command,
  }));
  items.push(...codePalette());
  if (available) items.unshift({ label: t("管理工作台扩展"), tag: t("扩展"), action: "workbench", payload: "" });
  return items.filter(i => [i.label, i.tag, i.payload].some(s => s.toLowerCase().includes(query)));
}

export function boundCommand(ev: KeyboardEvent) {
  if (ev.repeat || ev.isComposing || ev.metaKey || ev.ctrlKey || !ev.shiftKey || !ev.altKey) return;
  if (ev.target instanceof HTMLElement && (ev.target.isContentEditable || ev.target.closest("input,textarea,select"))) return;
  if (!/^Key[A-Z]$/.test(ev.code)) return;
  return contributions().find(c => c.keybinding === "Alt+Shift+" + ev.code.slice(-1))?.command;
}

export function sidebarButton(): string {
  if (!codeReady() && !contributions().some(c => c.menu === "sidebar")) return "";
  return `<button type="button" class="wx-rail-util-btn" data-wb-sidebar title="${tr("工作台命令")}" aria-label="${tr("工作台命令")}">
    <span class="wx-rail-icon"><svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="4" width="18" height="16" rx="3"/><path d="m7 9 3 3-3 3m6 0h4"/></svg></span></button>`;
}

export function messageButton(mid: string, owner: string, provider?: string): string {
  if (!codeReady() && !installed.some(i => i.enabled && i.manifest.contributes.commands.some(c => c.menu === "chatMessage"))) return "";
  const group = provider === undefined;
  return `<button class="${group ? "group-pin-icon-btn" : "mini-link-btn"}" data-wb-message="${esc(mid)}"
    data-wb-owner="${esc(owner)}" ${group ? "" : `data-wb-provider="${esc(provider)}"`}
    aria-label="${tr("消息扩展")}" title="${tr("消息扩展")}" type="button">${group ? "⋯" : tr("扩展")}</button>`;
}

export function selectedMessage(button: HTMLElement, state: ManagerSnapshot) {
  const { wbProvider, wbMessage, wbOwner } = button.dataset;
  const chat = wbProvider === undefined
    ? state.groupChats.find(g => g.id === wbOwner)
    : state.cueDirectChats?.find(c => (c.providerId ?? "cue") === wbProvider && c.accountUuid === wbOwner);
  return chat?.messages.find(m => m.id === wbMessage)?.content;
}

function permissionList(m: Manifest, includeCommands = true): string {
  const grants = (includeCommands ? m.imports ?? [] : []).map(command => `<li>${tr("可请求调用")} · ${esc(command)}</li>`);
  for (const c of includeCommands ? m.contributes.commands : []) {
    if (c.exportTo?.length) grants.push(`<li>${esc(c.command)} · ${tr("允许以下扩展请求调用")} · ${esc(c.exportTo.join(", "))}</li>`);
  }
  return m.permissions.length || grants.length
    ? `<ul class="wb-perms">${m.permissions.map(p => `<li>${tr(permissions[p] ?? p)}</li>`).join("")}${grants.join("")}</ul>`
    : `<div class="modal-hint">${tr("无需其他权限")}</div>`;
}

function action(op: string, label: string, id = "", style = ""): string {
  return `<button class="mini-btn ${style}" type="button" data-wb-action="${op}" data-wb-id="${esc(id)}">${esc(label)}</button>`;
}

function commandList(items: Command[]): string {
  return items.map(c => c.menu === "chatMessage"
    ? `<span class="plugin-card-ver">${tr("消息菜单")} · ${esc(c.title)}</span>`
    : action("run", c.title + (c.keybinding ? "  " + c.keybinding : ""), c.command)).join("");
}

function card(item: Installed): string {
  const { manifest: m, enabled, active, error } = item;
  const state = !enabled ? "已停用" : error ? "执行失败" : active ? "运行中" : "按需激活";
  return `<section class="plugin-card">
    <div class="plugin-card-title-row"><strong class="plugin-card-name">${esc(m.name)}</strong>
    <span class="plugin-card-ver">v${esc(m.version)}</span>
    <span class="plugin-trust-badge ${!enabled ? "unverified" : error ? "revoked" : "verified"}">${tr(state)}</span></div>
    <div class="plugin-card-desc">${esc(m.description)}</div>
    <details><summary>${esc(m.id)} · ${tr("查看权限")}</summary>${permissionList(m)}</details>
    ${item.lastEvent ? `<details><summary>${tr("最近的事件输出")}</summary>
      <pre class="wb-output">${esc(item.lastEvent.title ?? "")} ${esc(item.lastEvent.text)}</pre></details>` : ""}
    ${error ? `<div class="update-error-box">${esc(error)}</div>` : ""}
    ${enabled ? `<div class="wb-actions">${commandList(m.contributes.commands)}</div>` : ""}
    <div class="wb-actions wb-controls">
      ${action("toggle", t(enabled ? "停用" : "启用"), m.id)}
      ${enabled ? action("reload", t("重新加载"), m.id) : ""}
      ${m.contributes.configuration.length ? action("settings", t("配置"), m.id) : ""}
      ${action("remove", t("卸载"), m.id, "danger")}
    </div></section>`;
}

// Each modal owns its pending install and selected message. Closing it drops both.
export class WorkbenchView {
  private page: Page;
  private closed = false;
  private busy = false;

  private cancelApproval() {
    const p = this.page;
    if (p.kind === "approval") {
      void request({op:"cancel", id:p.id, token:p.pending.token}).catch(() => {});
    }
  }

  close() {
    this.closed = true;
    this.cancelApproval();
  }
  private error = "";
  private notice = "";
  constructor(private repaint: () => void, page: Page = { kind: "manage" }) { this.page = page; }

  private async task(fn: () => Promise<void>) {
    if (this.busy || this.closed) return;
    this.busy = true;
    this.error = this.notice = "";
    this.repaint();
    try { await fn(); }
    catch (err) { this.error = String(err); }
    finally { this.busy = false; this.repaint(); }
  }

  private async update(req: object) {
    installed = (await request<Snapshot>(req)).items;
    this.page = { kind: "manage" };
  }

  refresh() { return this.task(() => this.update({ op: "list" })); }

  private async preview(raw: string) {
    const preview = await request<Preview>({ op: "preview", raw });
    this.page = { kind: "review", preview, raw };
  }

  execute(command: string) {
    if (command.startsWith("code:")) {
      const message = this.page.kind === "message" ? this.page.text : undefined;
      return this.task(async () => {
        this.page = { kind: command === "code:status" ? "statusBar" : "code" };
        this.notice = await runCode(command, message);
      });
    }
    const c = contributions().find(item => item.command === command);
    const p = this.page;
    if (!c) return;
    if (c.menu === "tool" && p.kind !== "input") {
      this.page = { kind: "input", command, value: "" };
      this.repaint();
      return;
    }
    return this.task(async () => {
      const result = await request<Output>({ op: "run", command,
        message: c.menu === "chatMessage" && p.kind === "message" ? p.text : undefined,
        input: p.kind === "input" ? p.value : undefined });
      this.present(result);
    });
  }

  private present(result: Output) {
    if (result.approval) {
      this.page = { kind: "approval", id: result.id, pending: result.approval, account: "", values: Object.create(null) };
      if (this.closed) this.cancelApproval();
    } else {
      this.page = { kind: "output", result };
    }
  }

  private respond(p: Extract<Page, {kind: "approval"}>, response: object) {
    if (this.page !== p) return;
    return this.task(async () => {
      try {
        const result = await request<Output>({ ...response, id: p.id, token: p.pending.token });
        this.present(result);
      } catch (error) {
        this.cancelApproval();
        this.page = { kind: "manage" };
        throw error;
      }
    });
  }

  private body(state: ManagerSnapshot): string {
    const p = this.page;
    switch (p.kind) {
      case "code": return codePage();
      case "statusBar": return `<strong>${tr("扩展状态栏命令")}</strong><div class="wb-actions">${codeMenu("statusBar")}</div>`;
      case "manage": {
        const lab = installed.find(i => i.manifest.id === "sample.message-lab");
        return `${codeEntry()}<div class="modal-desc">${tr("安装本地扩展，为命令面板、侧边栏和聊天消息添加操作。")}</div>
          <div class="wb-actions">
            ${action("pick", t("导入 .dhx.json"), "", "primary")}
            ${!lab || lab.manifest.version === "1.0.0" ? action("demo", t(lab ? "更新示例 · 消息统计" : "试用示例 · 消息统计")) : ""}
            ${!installed.some(i => i.manifest.id === "sample.writing-desk") ? action("desk", t("试用示例 · 写作台")) : ""}
            <input hidden type="file" accept=".json" id="wb-package">
          </div>
          <div class="plugins-scroll-list">${installed.map(card).join("") ||
            `<div class="wb-empty">${tr("暂无工作台扩展。可以先试用消息统计，体验从聊天消息运行命令。")}</div>`}</div>`;
      }
      case "message":
      case "sidebar":
        return `<div class="modal-desc">${p.kind === "message" ? tr("仅将这条消息的正文交给你选择的扩展。") : tr("选择要运行的侧边栏命令。")}</div>
          <div class="plugins-scroll-list">${codeMenu(p.kind)}${contributions().filter(c => c.menu === (p.kind === "message" ? "chatMessage" : "sidebar"))
            .map(c => action("run", c.owner + "  ·  " + c.title, c.command)).join("")}</div>`;
      case "review": {
        const m = p.preview.manifest;
        const old = installed.find(i => i.manifest.id === m.id);
        const added = m.permissions.filter(p => !old?.manifest.permissions.includes(p));
        return `<div class="plugin-perm-box">
          <strong>${esc(m.name)} · v${esc(m.version)} · ${tr("本地未签名扩展")}</strong>
          <div>${esc(m.id)} · ${esc(m.description)}</div>
          ${old ? `<div class="update-error-box">${tr("将替换现有版本并清除旧扩展的配置与数据。")}</div>` : ""}
          ${old && added.length ? `<strong>${tr("新增权限")}</strong>${permissionList({ ...m, permissions: added }, false)}` : ""}
          <strong>${tr("请求权限")}</strong>${permissionList(m)}
          <strong>${tr("新增操作")}</strong>
          ${m.contributes.commands.map(c => `<div>${tr(menus[c.menu])} · ${esc(c.title)} ${esc(c.keybinding ?? "")}</div>`).join("")}
          <div>${tr("自动激活")} · ${esc(m.activationEvents.join(", ") || t("仅运行命令时"))}</div>
          <code>SHA-256 ${esc(p.preview.digest)}</code>
          <div>${tr("请确认来源可信。扩展在独立的 QuickJS 上下文运行。")}</div>
          <div class="wb-actions">${action("install", t("确认授权并安装"), "", "primary")}</div></div>`;
      }
      case "settings":
        return `<strong>${esc(p.item.manifest.name)}</strong>
          ${p.item.manifest.contributes.configuration.map(f => {
            const value = p.values[f.key];
            const attr = typeof value === "boolean" ? `type="checkbox" ${value ? "checked" : ""}`
              : `class="modal-input" type="${typeof value === "number" ? "number" : "text"}" value="${esc(String(value))}"`;
            return `<label class="wb-field">${esc(f.title)}<input ${attr} data-wb-setting="${esc(f.key)}"></label>`;
          }).join("")}
          <div>${action("save", t("保存并重新加载"), "", "primary")}</div>`;
      case "remove":
        return `<div>${tr("卸载「{0}」并删除其本地配置与数据？", esc(p.item.manifest.name))}</div>
          <div>${action("uninstall", t("确认卸载"), p.item.manifest.id, "danger")}</div>`;
      case "input":
        return `<strong>${esc(contributions().find(c => c.command === p.command)?.title ?? p.command)}</strong>
          <textarea id="wb-tool-input" class="modal-input" rows="6" maxlength="8192" placeholder="${tr("输入要处理的文本")}">${esc(p.value)}</textarea>
          <div>${action("run", t("运行工具"), p.command, "primary")}</div>`;
      case "approval": {
        const pending = p.pending;
        if (pending.kind === "view") {
          return `<span class="plugin-card-ver">${esc(p.id)} · ${tr("扩展交互面板，请勿输入密码或密钥")}</span>
            <strong>${esc(pending.title)}</strong>
            <iframe class="wb-view" title="${esc(pending.title)}" sandbox="allow-same-origin"></iframe>`;
        }
        if (pending.kind === "command") {
          return `<strong>${tr("扩展请求调用其他扩展")}</strong>
            <div>${esc(p.id)} → ${esc(pending.command)}</div>
            <div class="modal-desc">${tr("目标扩展将收到以下参数，命令返回值会交给调用方。")}</div>
            <pre class="wb-output wb-transfer">${esc(JSON.stringify(pending.args, null, 2))}</pre>
            <code>SHA-256 ${esc(pending.digest)}</code>
            <div>${action("approveCommand", t("确认并调用一次"), "", "primary")}</div>`;
        }
        const options = state.accounts.flatMap(a => {
          if (a.authState !== "authenticated") return [];
          const provider = state.providers.find(candidate => candidate.id === a.providerId && candidate.enabled);
          if (!provider || (!["muse", "dot", "hark", "cue", "xiaodou"].includes(a.providerId) &&
            provider.pluginMode !== "protocol" && provider.pluginMode !== "local_bridge")) return [];
          const key = JSON.stringify([a.providerId, a.uuid]);
          const label = provider.shortName + " · " + a.alias + " (" + a.uuid.slice(0, 6) + ")";
          return [`<option value="${esc(key)}" ${p.account === key ? "selected" : ""}>${esc(label)}</option>`];
        });
        return `<strong>${tr("扩展请求调用 Agent")}</strong>
          <div>${esc(p.id)}</div>
          <div class="modal-desc">${tr("你选择的服务将收到下方完整提示词，回复正文将交给该扩展。可能消耗账号额度。")}</div>
          <pre class="wb-output" dir="auto">${esc(pending.prompt)}</pre>
          <select id="wb-account" class="modal-input" aria-label="${tr("选择账号")}">
            <option value="">${options.length ? tr("请选择发送账号") : tr("没有已登录的协议账号")}</option>
            ${options.join("")}</select>
          <div class="wb-actions">${action("approve", t("确认并发送一次"), "", "primary")}</div>`;
      }
      case "output":
        return `<span class="plugin-card-ver">${esc(p.result.id)}</span>
          <strong>${esc(p.result.panel?.title ?? t("命令结果"))}</strong>
          <pre class="wb-output">${esc(p.result.panel?.text ?? t("命令已完成"))}</pre>`;
    }
  }

  render(overlay: string, state: ManagerSnapshot) {
    return `<div class="${overlay}" role="dialog" aria-modal="true" aria-labelledby="wb-title">
      <div class="modal-card plugins-modal-card wb-modal"><div id="wb-title" class="modal-title">${tr("工作台扩展")}</div>
      <fieldset ${this.busy ? "disabled" : ""}>${this.body(state)}</fieldset>
      ${this.busy ? `<div role="status">${this.page.kind === "approval" && this.page.pending.kind === "agent" ? tr("等待回复中。关闭窗口不会撤回已经发送的请求。") : tr("正在处理…")}</div>` : ""}
      ${this.error ? `<div class="update-error-box" role="alert">${esc(this.error)}</div>` : ""}
      ${this.notice ? `<div class="modal-hint" role="status">${esc(this.notice)}</div>` : ""}
      <div class="modal-footer">${!this.busy && this.page.kind !== "manage" ? action("back", t("返回扩展列表")) : ""}
      <button id="modal-cancel-btn" class="btn primary" type="button">${tr("关闭")}</button></div></div></div>`;
  }

  bind() {
    const p = this.page;
    if (p.kind === "code") bindCodeSearch();
    document.querySelector<HTMLInputElement>("#wb-package")?.addEventListener("change", ev => {
      const file = (ev.currentTarget as HTMLInputElement).files?.[0];
      if (file) void this.task(async () => {
        if (file.size > 256 * 1024) throw Error(t("扩展包超过 256 KiB"));
        await this.preview(await file.text());
      });
    });
    document.querySelectorAll<HTMLInputElement>("[data-wb-setting]").forEach(el => {
      el.oninput = () => {
        if (p.kind === "settings") p.values[el.dataset.wbSetting!] =
          el.type === "checkbox" ? el.checked : el.type === "number" ? el.valueAsNumber : el.value;
      };
    });
    const frame = document.querySelector<HTMLIFrameElement>("iframe.wb-view");
    if (frame && p.kind === "approval" && p.pending.kind === "view") {
      mountView(frame, p.pending.controls, p.values, this.busy, action => {
        const encoder = new TextEncoder();
        const sizes = Object.values(p.values).map(value => encoder.encode(value).length);
        if (sizes.some(size => size > 8192) || sizes.reduce((total, size) => total + size, 0) > 32768) {
          this.error = t("每项最多 8 KiB，合计最多 32 KiB。请缩短输入后重试。");
          this.repaint();
          return;
        }
        void this.respond(p, { op: "submitView", action, values: p.values });
      });
    }
    const account = document.querySelector<HTMLSelectElement>("#wb-account");
    const approve = document.querySelector<HTMLButtonElement>('[data-wb-action="approve"]');
    if (p.kind === "approval" && account && approve) {
      approve.disabled = !account.value;
      account.onchange = () => {
        p.account = account.value;
        approve.disabled = !account.value;
      };
    }
    const text = document.querySelector<HTMLTextAreaElement>("#wb-tool-input");
    if (text && p.kind === "input") text.oninput = () => { p.value = text.value; };
    document.querySelectorAll<HTMLButtonElement>("[data-wb-action]").forEach(btn => {
      btn.onclick = () => {
        if (this.busy || this.closed) return;
        const op = btn.dataset.wbAction;
        const id = btn.dataset.wbId ?? "";
        const item = installed.find(i => i.manifest.id === id);
        if (op === "pick") return document.getElementById("wb-package")?.click();
        if (op === "run") return void this.execute(id);
        if (op === "back") {
          this.cancelApproval();
          return void this.refresh();
        }
        if (op === "approveCommand" && p.kind === "approval" && p.pending.kind === "command") {
          return void this.respond(p, { op });
        }
        if (op === "approve" && p.kind === "approval" && p.pending.kind === "agent" && p.account) {
          const [provider, uuid] = JSON.parse(p.account);
          return void this.respond(p, { op, provider, uuid });
        }
        if (op === "settings" && item) this.page = { kind: "settings", item, values: { ...item.settings } };
        else if (op === "remove" && item) this.page = { kind: "remove", item };
        else return void this.task(async () => {
          if (op === "desk") await this.preview(desk);
          if (op === "demo") await this.preview(sample);
          if (op === "install" && p.kind === "review") {
            await this.update({ op, raw: p.raw, digest: p.preview.digest });
            this.notice = t("已安装，可从命令面板或扩展列表运行。");
          }
          if (op === "save" && p.kind === "settings") await this.update({ op: "configure", id: p.item.manifest.id, settings: p.values });
          if (op === "toggle" && item) await this.update({ op, id, enabled: !item.enabled });
          if (op === "reload" || op === "uninstall") await this.update({ op, id });
        });
        this.repaint();
      };
    });
  }
}
