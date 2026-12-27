import { chat, commands, window, ExtensionContext, PageControl, SelectedMessage } from "diehao";

type Snippet = { id: number; text: string };

export function activate({ extensionId, storage }: ExtensionContext) {
  const recent = extensionId + ".recent";
  let items = storage.get<Snippet[]>("items", []);
  let sequence = storage.get<number>("sequence", 0);
  let oldestFirst = storage.get<boolean>("oldest", false);
  let filter = "";
  const updateStatus = () => window.setStatusBarText(recent, "片段 " + items.length);
  updateStatus();

  function persist(next: Snippet[]) {
    items = next;
    storage.update("items", items);
    storage.update("sequence", sequence);
    updateStatus();
  }

  function add(raw: string) {
    const text = raw.trim();
    if (!text) return "请填写内容";
    if (text.length > 500) return "每条片段最多 500 个字符";
    if (items.length >= 20) return "片段架已满，请先删除一条";
    persist([{ id: ++sequence, text }, ...items]);
    return "已收藏到片段架";
  }

  commands.registerCommand<SelectedMessage>(extensionId + ".save", ({ text }) => add(text));
  commands.registerCommand(recent, () => window.showPanel("最近收藏", items[0]?.text ?? "还没有收藏"));

  commands.registerCommand(extensionId + ".order", () => {
    oldestFirst = !oldestFirst;
    storage.update("oldest", oldestFirst);
    window.refreshView(extensionId + ".open");
    return oldestFirst ? "按收藏时间从早到晚排列" : "按收藏时间从晚到早排列";
  });

  window.registerView(extensionId + ".open", ({ action, values }) => {
    const query = values.query ?? filter;
    filter = query;
    let draft = values.content ?? "";
    let notice = "";
    if (action === "add") {
      const before = items.length;
      notice = add(draft);
      if (before !== items.length) draft = "";
    }
    if (action?.startsWith("remove-")) {
      persist(items.filter(item => action !== "remove-" + item.id));
    }
    if (action?.startsWith("copy-")) {
      draft = items.find(item => action === "copy-" + item.id)?.text ?? draft;
    }
    const matches = items.filter(item => item.text.toLowerCase().includes(query.trim().toLowerCase()));
    if (oldestFirst) matches.reverse();
    const cards = matches.map(({ id, text }): PageControl => ({
      type: "element", tag: "article",
      style: { border: "1px solid #8899aa66", "border-radius": "12px", padding: "16px" },
      controls: [
        { type: "text", text },
        { type: "button", key: "copy-" + id, label: "用作新片段" },
        { type: "button", key: "remove-" + id, label: "删除" },
      ]
    }));
    return [
      { type: "element", tag: "header", style: { display: "flex", "flex-wrap": "wrap", "align-items": "center", "justify-content": "space-between", margin: "0 0 16px" }, controls: [
        { type: "heading", text: "我的片段 · " + items.length + " / 20" },
        { type: "element", tag: "div", controls: [
          { type: "command", command: extensionId + ".order", label: oldestFirst ? "最新优先" : "最早优先" },
          { type: "command", command: recent, label: "查看最近收藏" }
        ] }
      ] },
      { type: "element", tag: "div",
        style: { display: "grid", "grid-template-columns": "repeat(auto-fit, minmax(240px, 1fr))", gap: "24px", margin: "0 0 24px" },
        controls: [
          { type: "element", tag: "section", style: { padding: "18px", "background-color": "#1782730d", "border-radius": "12px" }, controls: [
            { type: "input", key: "content", label: "新片段", value: draft, multiline: true },
            { type: "button", key: "add", label: "收藏" }
          ] },
          { type: "element", tag: "aside", style: { padding: "18px" }, controls: [
            { type: "input", key: "query", label: "筛选内容", value: query },
            { type: "button", key: "search", label: "搜索" },
            { type: "text", text: notice || "也可以从聊天消息的「扩展」菜单收藏。" }
          ] }
        ] },
      { type: "element", tag: "section",
        style: { display: "grid", "grid-template-columns": "repeat(auto-fit, minmax(210px, 1fr))", gap: "12px" },
        controls: cards.length ? cards : [{ type: "text", text: "暂无匹配片段" }] }
    ];
  });

  chat.registerDraftAction(extensionId + ".insert", async ({ draft }) => {
    if (!items.length) return window.showInformationMessage("请先在片段架收藏一条消息");
    const options = items.map(({ text }, i) => (i + 1) + ". " + Array.from(text.replace(/[\x00-\x1f\x7f-\x9f]/g, " ")).slice(0, 40).join(""));
    const { values } = await window.showWebviewPanel({ title: "选择片段", controls: [
      { type: "select", key: "snippet", label: "收藏", options, value: options[0] },
      { type: "button", key: "preview", label: "预览草稿" }
    ] });
    return (draft ? draft + "\n" : "") + items[options.indexOf(values.snippet)].text;
  });
}
