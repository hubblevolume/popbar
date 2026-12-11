# PopBar

**A lightweight selection toolbar for macOS.** Select text in any app and a small
action bar appears next to the cursor — search, open a link, copy, cut, paste,
look up a word, or run a PopClip-style extension.

Built with Rust and [egui](https://github.com/emilk/egui), with a few small
Objective-C shims for the parts of macOS that egui does not cover (`NSPanel`,
the menu-bar status item, Accessibility and clipboard APIs).

[中文说明](#中文说明) · [Releases](../../releases) · [Contributing](CONTRIBUTING.md)

![PopBar screenshot](docs/screenshot.png)

> **Disclaimer** — PopBar is an independent project. It is not affiliated with,
> endorsed by, or connected to PopClip or Pilotmoon Software. "PopClip" is a
> trademark of its respective owner, used here only to describe the extension
> format. Extension support is an independent implementation: PopBar reads
> `.popclipext` bundles at the file-format level so that existing extensions keep
> working, and contains no PopClip code, artwork, fonts or other resources.

## Features

- **Try a selection** — the 520 × 332 pt workspace opens with “书店” selected. Switch between editable text, link and email examples; each remembers its draft and selection for the session. A folded-paper mark and the nine fixed commands respond to what you select. Hover a disabled command to see what it needs. Reduce Motion keeps the cues without moving the icons.
- **Customize the cross-app toolbar** — in **操作 → 自定义浮条**, drag a command by its six-dot grip or name. Release at the insertion line to save; press Esc to cancel. Hold near the list edge to scroll, or select a row and use Option–↑/↓ or the arrow buttons. Row checkboxes only control visibility. The new order survives a restart and leaves the practice grid unchanged.
- **Selection toolbar** — appears next to the cursor when you select text.
- **Nine built-in actions** — Search, Open Link, Cut, Copy, Paste, Reveal in
  Finder, Dictionary, Email, Spelling.
- **Two ways to trigger**
  - *Clipboard mode* (default, no permission needed): press ⌘C in any app and
    the bar appears with the copied text.
  - *Accessibility mode* (opt-in): watches real selections in other apps.
- **PopClip-style extensions** — discovers `.popclipext` bundles and runs their
  AppleScript or shell scripts. Drop a `.popclipext` folder or a
  `.popclipextz`/`.zip` onto the window to install one.
- **Appearance** — adjustable size and opacity, automatic/light/dark colours or a custom colour wheel with live preview, Apply and Cancel,
  bar above or below the selection, optional labels.
- **Menu-bar mode** — hide the Dock icon even when macOS temporarily hides the menu-bar item. To reopen the window, open PopBar again from Finder or Spotlight. Opening the window does not turn the mode off. Launch at login is a separate setting.
- **Microsoft Word aware** — asks Word for the full selection so translating a
  paragraph that spans a page break still sends the whole text.

The interface is currently in Simplified Chinese. Localisation PRs are welcome.

## Requirements

- macOS 11 Big Sur or later (Apple Silicon or Intel)
- To build: Xcode Command Line Tools and a recent stable Rust toolchain

## Install

### Prebuilt app

Download the latest `PopBar-*.zip` from [Releases](../../releases), unzip it,
and move `PopBar.app` to `/Applications`. The build is ad-hoc signed, so the
first launch needs **Right-click → Open** (or *System Settings → Privacy &
Security → Open Anyway*).

### Build from source

```sh
xcode-select --install     # if the Command Line Tools are missing
cargo run                  # development build, opens the main window

./package.sh               # build dist/PopBar.app
./package.sh --install     # build and copy it to /Applications
```

`package.sh` compiles the release binary, renders the app icon into an
`.iconset`, writes `Info.plist`, and ad-hoc signs the bundle.

## Permissions

PopBar is usable without granting anything:

| Mode | Permission | Why |
| --- | --- | --- |
| Clipboard mode (default) | none | Watches the pasteboard; the app only reads text you copy yourself. |
| Read selections in other apps | Accessibility | Needed to ask the focused app what is selected. |
| Microsoft Word integration | Automation (Apple Events) | Reads the complete selection across page breaks. |

Concealed pasteboard types (password managers) are never read.

## Extensions

PopBar looks for extensions in, in order:

```
~/Library/Application Support/PopBar/Extensions
~/Library/Application Support/PopClip/Extensions   (read-only)
/Library/Application Support/PopClip/Extensions    (read-only)
```

An extension is a `.popclipext` folder with a `Config.json` and either an
AppleScript file, a shell script, or an inline script string. `{popclip text}`
and `{popclip full text}` are substituted in place. `javascriptFile` and
`requirements` beyond application checks are not supported yet.

## Where things live

| What | Path |
| --- | --- |
| Settings | `~/Library/Application Support/PopBar/settings.json` |
| Installed extensions | `~/Library/Application Support/PopBar/Extensions` |
| Launch-at-login agent | `~/Library/LaunchAgents/com.popbar.app.plist` |

Settings are plain JSON; deleting the file restores the defaults.

## Project layout

```
src/
  main.rs            app entry point, icon export, activation policy
  app.rs             main window, selection handling, action execution
  bar.rs             the floating action bar and its layout
  prefs.rs           inline settings sections
  theme.rs           palette and fonts
  widgets.rs         custom drawing helpers
  model.rs           settings and action definitions
  icons.rs           the app icon and action glyphs (drawn in code)
  extensions.rs      .popclipext discovery, installation, script running
  clipwatch.rs       pasteboard watcher
  selectionwatch.rs  Accessibility-based selection watching
  word.rs            Microsoft Word Apple Events bridge
  mac.rs / *.m       Objective-C shims (panel, status item, pasteboard, AX)
build.rs             compiles the Objective-C sources and links frameworks
package.sh           builds and signs dist/PopBar.app
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Bug reports and PRs are welcome; this
is a macOS-only project, so the CI runs on macOS.

## License

[MIT](LICENSE) © 2026 PopBar contributors.

---

## 中文说明

**PopBar 是一个 macOS 划词工具条**：在任意 App 里选中文字，光标旁会浮出一排操作按钮，
不必先去菜单栏找命令。

### 功能

- **划词试验台**：520 × 332 pt 的主窗口默认选中「书店」。文字、链接和邮箱示例都可以编辑，切换后再回来，草稿和选区仍在。右侧折签和九个固定位置的命令会随选区改变；悬停在灰色命令上可查看启用条件。「减少动态效果」保留提示，图标不再位移。
- **自定义跨 App 浮条**：在「操作 → 自定义浮条」按住六点抓手或命令名称拖动，在插入线处松手即保存，重开后顺序仍在。贴近列表边缘可自动滚动，按 Esc 可取消；也能选中一行后用 ⌥↑ / ⌥↓ 或列表上方箭头微调。行尾开关只管显隐，首页九格不跟着换位。
- 内置 9 个操作：搜索、打开链接、剪切、拷贝、粘贴、在访达中显示、词典、电子邮件、拼写。
- **两种唤起方式**
  - 剪贴板模式（默认，**无需授权**）：在任意 App 里按 ⌘C，操作栏就会出现在光标旁。
  - 辅助功能模式（可选开启）：直接监听其他 App 的选区，选中即出现。
- **兼容 PopClip 扩展**：自动读取 `.popclipext`，运行其中的 AppleScript 或 shell 脚本；
  把 `.popclipext` 文件夹或 `.popclipextz`/`.zip` 拖进窗口即可安装。
- **外观可调**：可输入或微调大小与不透明度，支持自动、浅色、深色配色，也可用色环和方块直接取色，预览后应用或取消。可选浮条位置和文字标签。
- **菜单栏模式**：隐藏 Dock 图标。即使 macOS 暂时不显示菜单栏图标，这个选项也会保留。可以从访达或聚焦搜索再次打开 PopBar 窗口，不必关闭菜单栏模式。支持开机自启。
- 针对 Word 做了适配：跨页选中时通过 Apple Events 取回完整选区。

界面目前是简体中文，欢迎提交其他语言的本地化。

### 安装

- 从 [Releases](../../releases) 下载 `PopBar-*.zip`，解压后把 `PopBar.app` 拖进“应用程序”。
  构建使用 ad-hoc 签名，第一次打开需要 **右键 → 打开**（或到“系统设置 → 隐私与安全性”里点“仍要打开”）。
- 或从源码构建：

```sh
xcode-select --install     # 如果还没装命令行工具
cargo run                  # 开发运行
./package.sh               # 生成 dist/PopBar.app
./package.sh --install     # 生成并安装到 /Applications
```

### 权限

- 剪贴板模式不需要任何权限；密码管理器标记为隐藏的剪贴板内容不会被读取。
- 要监听其他 App 的实时选区，需要在“系统设置 → 隐私与安全性 → 辅助功能”里允许 PopBar。
- Word 适配会请求“自动化”权限。

### 数据位置

- 设置：`~/Library/Application Support/PopBar/settings.json`（纯 JSON，删掉即恢复默认）
- 扩展：`~/Library/Application Support/PopBar/Extensions`

### 声明

PopBar 是独立项目，与 PopClip / Pilotmoon Software 没有关联，也未获其背书。
“PopClip” 是其权利人的商标，此处只用于说明扩展格式。
对 `.popclipext` 的支持是独立实现：只在文件格式层面读取扩展包，让已有扩展能继续使用；
本项目不包含 PopClip 的任何代码、美术资源、字体或其他资源。

### 许可

[MIT](LICENSE)。