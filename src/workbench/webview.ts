// These controls are the entire view protocol. The extension never supplies
// HTML, styles, URLs or scripts. Event handlers belong to the manager.
export type Control =
  | { type: "heading" | "text"; text: string }
  | { type: "input"; key: string; label: string; value: string; multiline: boolean }
  | { type: "select"; key: string; label: string; options: string[]; value: string }
  | { type: "button"; key: string; label: string }
  | { type: "section"; label: string; controls: Control[] };

export function mountView(frame: HTMLIFrameElement, controls: Control[], values: Record<string, string>,
  disabled: boolean, submit: (key: string) => void) {
  // about:blank inherits the parent origin. The sandbox allows only the
  // manager to populate its DOM, with scripts, forms and popups disabled.
  const doc = frame.contentDocument;
  if (!doc?.body) return;
  const policy = doc.createElement("meta");
  policy.httpEquiv = "Content-Security-Policy";
  policy.content = "default-src 'none'; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'";
  const style = doc.createElement("style");
  style.textContent = `
    :root { color-scheme: light dark; font: 14px/1.55 system-ui, sans-serif; }
    body { padding: 10px 12px; margin: 0; color: CanvasText; background: Canvas; overflow-wrap: anywhere; }
    h3, p, details, label { display: block; margin: 0 0 12px; }
    h3 { font-size: 1.1em; }
    p { white-space: pre-wrap; }
    summary { cursor: pointer; font-weight: 600; margin: 8px 0; }
    details { padding-inline-start: 12px; border-inline-start: 2px solid #8885; }
    input, textarea, select, button { color: inherit; font: inherit; border: 1px solid #8888;
      border-radius: 7px; padding: 7px 10px; background: transparent; }
    input, textarea, select { box-sizing: border-box; width: 100%; display: block; margin-top: 4px; }
    textarea { resize: vertical; min-height: 94px; }
    button { margin: 0 7px 7px 0; cursor: pointer; }
    button:first-of-type { background: #18665d; color: white; border-color: #18665d; }
    button:hover { box-shadow: inset 0 0 0 20px #8882; }
  `;
  doc.head.replaceChildren(policy, style);
  const populate = (container: HTMLElement, items: Control[]) => {
    for (const item of items) {
      switch (item.type) {
        case "heading":
        case "text": {
          const text = doc.createElement(item.type === "heading" ? "h3" : "p");
          text.textContent = item.text;
          container.append(text);
          break;
        }
        case "section": {
          const group = doc.createElement("details");
          const summary = doc.createElement("summary");
          summary.textContent = item.label;
          group.append(summary);
          populate(group, item.controls);
          container.append(group);
          break;
        }
        case "select":
        case "input": {
          const label = doc.createElement("label");
          label.textContent = item.label;
          let field: HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement;
          if (item.type === "select") {
            const select = doc.createElement("select");
            for (const option of item.options) {
              const node = doc.createElement("option");
              node.value = node.textContent = option;
              select.append(node);
            }
            field = select;
          } else {
            const input = item.multiline ? doc.createElement("textarea") : doc.createElement("input");
            input.autocomplete = "off";
            input.maxLength = 8192;
            input.spellcheck = false;
            field = input;
          }
          field.disabled = disabled;
          field.value = values[item.key] ?? item.value;
          const save = () => { values[item.key] = field.value; };
          field.oninput = field.onchange = save;
          save();
          label.append(field);
          container.append(label);
          break;
        }
        case "button": {
          const button = doc.createElement("button");
          button.textContent = item.label;
          button.type = "button";
          button.disabled = disabled;
          button.onclick = () => submit(item.key);
          container.append(button);
          break;
        }
      }
    }
  };
  doc.body.replaceChildren();
  populate(doc.body, controls);
  // Let the frame fit short views and scroll internally for long ones.
  const resize = () => { frame.style.height = Math.min(460, doc.body.offsetHeight + 4) + "px"; };
  doc.body.addEventListener("toggle", resize, true);
  resize();
}
