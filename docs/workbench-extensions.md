# 叠号 QuickJS 工作台扩展开发指南

要安装 VSIX、运行 Node 扩展或打开完整的编辑器和调试器，请使用桌面端的 [Code 工作台](code-workbench.md)。本文介绍轻量的 `.dhx.json` 扩展。

工作台扩展为单聊、群聊、侧边栏和命令面板添加功能。要接入一个新的 AI 服务，请继续使用 [DAP 协议插件](agent-plugin-system-design.md)。两套插件使用独立的安装目录和生命周期。工作台扩展可以请求已安装的协议服务处理文本。

## 先试用

1. 打开「插件中心 → 工作台扩展」，或按 Ctrl + K（macOS 用 ⌘ + K）搜索「管理工作台扩展」。
2. 点击「试用示例 · 消息统计」，核对权限、命令和摘要，确认安装。
3. 在单聊的消息操作区点击「扩展」，或在群聊的消息操作区点击「⋯」。选择「统计这条消息」。也可以直接在扩展列表选择「统计输入的文本」。
4. 在桌面端按 Alt + Shift + M 查看累计次数。修改「将空白字符计入总数」后保存，再处理同一条消息。
5. 点击「试用示例 · 写作台」并安装。运行「打开写作台」或按 Alt + Shift + W，输入多行文字，选择「合并为一段」并点击「整理空白」。点击「统计字数」，核对目标命令和草稿后确认调用。写作台会显示统计结果。点击「完成」查看最终文本。此流程无需登录账号。
6. 字数统计要求「消息统计」1.1 版。旧版用户可点击「更新示例 · 消息统计」。覆盖安装会重置统计次数和配置。单独安装写作台也可以整理文本。
7. 要验证 Agent 调用，导入 [消息翻译](../examples/chat-translator.dhx.json)，选中一条消息后点击「翻译这条消息」。检查提示词，选择已登录的协议账号，点击「确认并发送一次」。发送可能消耗该账号的额度。关闭确认页可以放弃未发送的请求。

受限发行渠道遵循现有的本地插件开关。工作台的导入入口仅接受本地 `.dhx.json` 扩展包。现有 Agent 市场和 `.dhpkg` 安装流程保持独立。

## 编写第一个扩展

运行 `npm ci`，复制 [写作台源码](../examples/writing-desk)、[消息统计源码](../examples/message-lab) 或 [消息翻译源码](../examples/chat-translator)。编辑扩展目录里的 `package.json` 和 `src/extension.ts`。仓库的 [类型声明](../extension-sdk/index.d.ts) 支持编辑器补全。

```json
{
  "name": "greeting",
  "version": "1.0.0",
  "main": "src/extension.ts",
  "diehao": {
    "schema": "diehao.extension/1",
    "id": "example.greeting",
    "name": "问候",
    "permissions": [],
    "contributes": {
      "commands": [
        { "command": "example.greeting.hello", "title": "打个招呼", "menu": "commandPalette" }
      ]
    }
  }
}
```

```ts
import * as app from "diehao";

export function activate(ctx: app.ExtensionContext) {
  app.commands.registerCommand(ctx.extensionId + ".hello", () => {
    app.window.showInformationMessage("你好！");
  });
}

export function deactivate() {
  // 在这里做必要的清理。宿主随后释放已登记的订阅。
}
```

在仓库根目录打包。最后一个参数可选，默认在扩展目录旁生成同名包。

```sh
npm run extension:pack -- examples/message-lab
npm run extension:pack -- examples/chat-translator
npm run extension:pack -- examples/writing-desk
```

打包器从 TypeScript 入口开始类型检查，再通过 esbuild 把静态导入的本地模块和已安装的纯 JavaScript 依赖打成单个 CommonJS 文件。可以像[写作台](../examples/writing-desk/src/extension.ts)那样拆分文件。第三方库需要在扩展开发目录安装，打包前请检查来源和体积。选择可在 QuickJS 中运行的依赖。运行时只提供 `diehao` 模块，没有 Node.js 内置模块、动态包加载器或浏览器对象。

生成的 JSON 包含 `manifest` 和 `code`。导入时，宿主校验实际清单并只编译脚本。用户确认时，宿主重新核验同一包的 SHA-256。摘要用于检测文件变化，无法证明作者身份。

## 清单和生命周期

- ID 格式为 `作者.名称`。每段以小写英文字母开头，可使用小写字母、数字和短横线，每段最多 48 个字符。本地包不可使用 `official` 作者名。版本格式为三个以点分隔的非负整数。
- 命令 ID 为 `扩展ID.动作名`。动作名遵守上述单段规则。最多 32 个命令，每个命令须在激活完成前注册。首次调用会自动激活。
- `activationEvents` 可包含 `onStartupFinished`、`onDidSendMessage`、`onDidReceiveMessage`、`onDidChangeActiveAccount`。启动事件触发 `activate`。其余事件首次触发时先激活，再投递给对应监听器。未声明的事件不会投递。
- `contributes.configuration` 中每项包括 `key`、`title` 和 `default`。默认值为字符串、布尔或 32 位整数，最多 16 项。调用 `app.configuration.get("key")` 读取。保存配置后宿主销毁原上下文，根据激活条件重新启动。
- 各插件使用独立的 QuickJS 上下文。命令和事件订阅会自动登记，可以调用返回句柄的 `dispose()` 提前释放。也可以把自己的可释放对象加入 `ctx.subscriptions`。停用、重载、卸载、正常退出时宿主尝试执行 `deactivate` 并清理资源。超时或执行失败时会丢弃异常上下文。重新加载使用已安装的代码，修改源码后需要重新打包导入。
- 停用和重载保留扩展的本地配置与数据。卸载或以同 ID 的本地包覆盖安装会清除原扩展数据。工作台扩展没有跨设备同步。最近的事件输出仅保留在内存中，可从工作台列表查看。

| 扩展位置 | menu | 注册方式 | 输入 |
|---|---|---|---|
| 命令面板 | `commandPalette` | `commands.registerCommand` | 空输入 |
| 桌面侧边栏 | `sidebar` | `commands.registerCommand` | 空输入 |
| 消息操作 | `chatMessage` | `commands.registerCommand` | `{ text }` |
| 文本工具 | `tool` | `tools.registerTool` | `{ input }` |

命令面板也会列出侧边栏和文本工具命令。除消息命令外可声明 `keybinding`，例如 `Alt+Shift+M`。启用的扩展之间不能重复。快捷键仅在桌面应用获得焦点且用户未编辑文本、未打开弹窗时触发。文本工具默认供用户或同一扩展调用。可以通过 `exportTo` 开放给指定扩展。模型不会自动获得此工具。

## 权限与数据

| 权限 | 提供的能力 |
|---|---|
| `chat.readSelectedMessage` | 仅将用户手动选中消息的正文交给对应消息命令 |
| `chat.readSentMessages` | 订阅 `app.chat.onDidSendMessage`，获得管理页通过单聊或群聊发送命令提交成功的文本和范围。提交成功不代表模型已回复 |
| `chat.readReceivedMessages` | 订阅 `app.chat.onDidReceiveMessage`，接收单聊或群聊助手消息进入完成状态时的非空正文和范围，不包含流式片段、账号或附件 |
| `accounts.readActiveProvider` | 订阅 `app.accounts.onDidChangeActiveAccount`，获得活动服务 ID 或 null |
| `agents.listProviders` | `app.agents.listProviders()` 返回激活时可用服务的名称和 ID |
| `agents.invoke` | 交互命令可依次请求多轮文本对话，每轮都要单独选择账号并确认提示词 |
| `window.webview` | 声明交互面板，接收用户点击按钮时提交的表单值 |
| `commands.call` | 结合 `imports` 请求其他扩展明确开放的命令，逐次批准后传参并取得返回值 |
| `storage` | `ctx.storage.get(key, fallback)` 和 `ctx.storage.update(key, value)` 读写独立 JSON 数据，传入 undefined 删除键 |

宿主不会向工作台脚本提供原始账号凭据、代理设置、文件系统、直接网络访问或 Tauri 命令。扩展配置和本地数据以 JSON 保存，不能用于保存密钥。桌面端在独立子进程中预编译包，每个激活的扩展各占一个 QuickJS 子进程。进程异常退出时，可从列表重新加载该扩展。管道通信限制为每帧 2 MiB，每次往返最多等待 8 秒。主进程负责检查权限、管理本地数据和调用账号。移动端在应用进程内使用 QuickJS 上下文。桌面子进程与应用使用同一系统用户，未配置额外的操作系统权限沙箱。请只安装来自可信来源的包。

```ts
app.commands.registerCommand<app.SelectedMessage>("sample.translator.translate", async ({ text }) => {
  const reply = await app.agents.invoke({ prompt: "翻译为中文\\n" + text });
  app.window.showPanel("译文", reply.text);
});
```

## 连续交互与取消

在命令中依次 `await` 面板、跨扩展命令或 Agent。每条命令最多请求宿主 32 次。同一扩展只能有一个待处理请求。宿主等候用户或网络时，其他扩展仍能响应。激活、停用、事件回调和被其他扩展调用的命令都不能发起这三类交互。不要用 `Promise.all` 并行发起请求。

每一步的确认标识只用一次，且绑定到当前扩展实例。每一步最多等待 5 分钟，Agent 网络请求上限为 180 秒。关闭面板、返回列表、停用或重载会中止后续执行并释放当前上下文。已发给服务端的请求无法撤回，已经保存的本地更改不会回滚。Agent 请求失败会终止本次执行。跨扩展命令失败可以用 `try/catch` 处理。

### 交互面板

给清单添加 `window.webview` 权限。下面的代码放在异步命令回调里。

```ts
const { action, values } = await app.window.showWebviewPanel({
  title: "编辑标题",
  controls: [
    { type: "input", key: "title", label: "标题", value: "草稿" },
    { type: "button", key: "save", label: "完成" }
  ]
});
if (action === "save") app.window.showPanel("结果", values.title);
```

宿主在禁用脚本、表单提交和弹窗的 iframe 内绘制控件。插件只能提交[控件描述](../extension-sdk/index.d.ts)，不能直接插入 HTML、样式、脚本或外部链接。按钮决定返回的 `action`，所有输入框和下拉选项在 `values` 中按键名返回。再次调用可展示下一步。

- 支持 `heading`、`text`、`input`、`select`、`button` 和可折叠的 `section`。多行输入设置 `multiline: true`。至少提供一个顶层按钮。
- 控件最多 64 个，分组最多 3 层。输入框、下拉列表和按钮的键名必须唯一，格式与命令动作名相同。下拉列表最多 32 项，初始值须在选项中。
- 宿主校验按钮、字段、选项和 UTF-8 字节数。每项输入最多 8 KiB，整张表单最多 32 KiB。面板只在当前命令中有效。

### 跨扩展命令

[写作台清单](../examples/writing-desk/package.json)声明 `commands.call` 权限和 `"imports": ["sample.message-lab.analyze"]`。[消息统计清单](../examples/message-lab/package.json)在对应命令上声明 `"exportTo": ["sample.writing-desk"]`。两边都必须列出完整 ID，各最多 32 个，不接受通配符。消息菜单无法导出。

```ts
const summary = await app.commands.executeCommand("sample.message-lab.analyze", { input: "测试" });
if (typeof summary === "string") app.window.showInformationMessage(summary);
```

用户可查看调用方、目标命令、目标包摘要和完整 JSON 参数。确认后宿主重新校验目标包和开放范围，再激活目标扩展。参数上限为 16 KiB。调用方只能拿到处理函数显式返回的 JSON 值，未返回值时为 null。目标扩展的面板和内部报错不会作为结果转发。目标扩展不存在、被停用、忙碌、已更换版本或拒绝开放时，请求会失败。扩展 ID 由本地包自行声明，导出命令应检查输入并只返回必要数据。

## 资源限制和测试

每个上下文内存上限 32 MiB，单次 JS 执行预算 3 秒。最多安装 32 个、同时激活 8 个扩展。脚本连同运行时引导代码不得超过 128 KiB，扩展包不超过 256 KiB。每个扩展最多保存 256 个键、64 KiB 数据。所选消息和 Agent 回复上限为 256 KiB，Agent 提示词为 64 KiB，工具输入为 8 KiB。每次返回给宿主的 JSON 总计不超过 128 KiB。

事件为尽力投递。工作线程队列已满、扩展等待交互、扩展出错或消息超过大小限制时，事件可能跳过。不要依靠该机制进行完整聊天归档。

```sh
npm run build
npx tsc -p examples
cargo check --locked --tests --manifest-path src-tauri/Cargo.toml
cargo test --locked --manifest-path src-tauri/Cargo.toml --lib workbench::tests
cargo test --locked --manifest-path src-tauri/Cargo.toml --test workbench_process
```

工作台按包格式选择宿主。本文中的 `diehao.extension/1` 使用独立的 QuickJS API。标准 VSIX 使用 [Code OSS 和 Node 宿主](code-workbench.md)。
