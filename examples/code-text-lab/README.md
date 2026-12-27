# Text Lab

这是一个直接使用 `require("vscode")` 的 Node 扩展。可以在桌面 VS Code 中打开本目录并按 F5 调试，或运行 `npx @vscode/vsce package --allow-missing-repository` 生成 VSIX。在叠号的 Code 工作台安装后，从聊天消息菜单点击「Text Lab · 整理选中消息」。返回的字符串只在叠号中预览。

选中编辑器文本后按 Ctrl + Alt + L（macOS 为 ⌘ + Alt + L），可以在扩展自己的 Webview 中编辑、整理并交回文本。在没有叠号桥接扩展的 VS Code 中，按钮将结果复制到剪贴板。
