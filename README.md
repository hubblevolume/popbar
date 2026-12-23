# 拾字 Shizi

**A lightweight selection toolbar for macOS**, called PopBar before 0.8. Select text in any app and a small
action bar appears next to the cursor — search, open a link, copy, cut, paste,
look up a word, tidy the text, ask an AI service of your own, or run a
PopClip-style extension.

Built with Rust and [egui](https://github.com/emilk/egui), with a few small
Objective-C shims for the parts of macOS that egui does not cover (`NSPanel`,
the menu-bar status item, Accessibility and clipboard APIs).

[中文说明](#中文说明) · [Releases](../../releases) · [Contributing](CONTRIBUTING.md)

![The Shizi bar above selected text: light running round its edge, an icon swelling under the pointer, and the text row with a preview](docs/screenshot.png)

> **Disclaimer** — Shizi is an independent project. It is not affiliated with,
> endorsed by, or connected to PopClip or Pilotmoon Software. "PopClip" is a
> trademark of its respective owner, used here only to describe the extension
> format. Extension support is an independent implementation: Shizi reads
> `.popclipext` bundles at the file-format level so that existing extensions keep
> working, and contains no PopClip code, artwork, fonts or other resources.

## Features

- **Try a selection** — the window opens on a practice page with “书店” selected. Switch between editable text, link and email examples; each remembers its draft and selection for the session. A small label names the kind of text, and nine fixed commands light up to match what you select. Hover a disabled command to see what it needs. Reduce Motion keeps the cues without moving the icons.
- **Settings** — the gear at the top right (or ⌘,) opens six separate pages: actions, extensions, AI, triggers, appearance and software. The back arrow or Esc returns to the practice page.
- **Customize the cross-app toolbar** — in **设置 → 操作**, drag a command by its six-dot grip or name. Release at the insertion line to save; press Esc to cancel. Hold near the list edge to scroll, or select a row and use Option–↑/↓ or the arrow buttons. Row checkboxes only control visibility. The new order survives a restart and leaves the practice grid unchanged.
- **Frosted-glass selection toolbar** — appears next to the cursor with macOS `NSVisualEffectView` vibrancy, a shared spring-sliding highlight pill across buttons, and key-press auto-dismissal.
- **Nine built-in actions** — Search (with selectable Google / Bing / Baidu / DuckDuckGo / custom URL template), Open Link, Cut, Copy, Paste, Reveal in Finder, Dictionary, Email, Spelling.
- **Text tools** — *文本* turns the bar into a second row: join lines, collapse spaces, space Chinese and Latin text apart, upper / lower / title case, and a count. Everything runs on this Mac. The result replaces the selection where the app allows it and is copied otherwise.
- **AI commands with your own interface** — translate, rewrite, summarize and explain, or up to eight commands with your own prompts. Works with any OpenAI- or Anthropic-compatible address: pick a preset (a local [Magpie](https://github.com/yetone/magpie) gateway, OpenAI, Anthropic, DeepSeek, Kimi, GLM, Qwen, SiliconFlow, OpenRouter, Ollama, LM Studio) or enter one, detect the protocol, load the model list and test it.
  - The answer streams into a glass window that names the host and model it was sent to. Replace, copy, stop, retry, or switch to another command for the same text. If a request fails, one button opens that interface in settings.
  - Optional `⌃⌥1` … `⌃⌥8` run the commands on the current selection without opening the bar (off by default). Without the Accessibility permission they use the text you just copied, and show it before sending.
- **Three ways to trigger**
  - *Clipboard mode* (default, no permission needed): press ⌘C in any app and the bar appears with the copied text.
  - *Global summon hotkey* (optional, permission-free): press `⌥P`, `⌥Space`, `⌃⌥P`, or `⌘⇧P` to summon the bar on demand.
  - *Accessibility mode* (opt-in): watches real selections in other apps with adaptive idle backoff.
- **PopClip-style extensions** — discovers `.popclipext` bundles and runs their AppleScript or shell scripts. Drop a `.popclipext` folder or a `.popclipextz`/`.zip` onto the window to install one, or refresh / reveal the extensions folder from settings.
- **Appearance** — adjustable size and opacity, automatic/light/dark vibrancy or custom colour presets and colour wheel with interactive live preview, Apply and Cancel, bar above or below the selection, optional labels, and macOS pill switches.
- **Native launch at login & persistent local signing** — uses `SMAppService` on macOS 13+ with automatic legacy LaunchAgent migration, single-instance activation, and an optional helper script (`scripts/ensure-local-signing-cert.sh`) for local builds so Accessibility grants survive rebuilds and restarts.
- **Menu-bar mode** — hide the Dock icon even when macOS temporarily hides the menu-bar item. To reopen the window, open Shizi again from Finder or Spotlight. Opening the window does not turn the mode off.
- **Microsoft Word aware** — asks Word for the full selection so translating a paragraph that spans a page break still sends the whole text.

The interface is currently in Simplified Chinese. Localisation PRs are welcome.

## Requirements

- macOS 11 Big Sur or later (Apple Silicon or Intel)
- To build: Xcode Command Line Tools and a recent stable Rust toolchain

## Install

### Prebuilt app

Download the latest `Shizi-*.zip` from [Releases](../../releases), unzip it,
and move `Shizi.app` to `/Applications`. When you update from PopBar (before 0.8), also
delete `PopBar.app`; your settings, extensions and keys are kept. The build is ad-hoc signed, so the
first launch needs **Right-click → Open** (or *System Settings → Privacy &
Security → Open Anyway*).

### Build from source

```sh
xcode-select --install     # if the Command Line Tools are missing
cargo run                  # development build, opens the main window

./package.sh               # build dist/Shizi.app
./package.sh --install     # build and copy it to /Applications
```

`package.sh` compiles the release binary, renders the app icon into an
`.iconset`, writes `Info.plist`, and ad-hoc signs the bundle.

## Permissions

Shizi is usable without granting anything:

| Mode | Permission | Why |
| --- | --- | --- |
| Clipboard mode (default) | none | Watches the pasteboard; the app only reads text you copy yourself. |
| Read selections in other apps | Accessibility | Needed to ask the focused app what is selected. |
| Microsoft Word integration | Automation (Apple Events) | Reads the complete selection across page breaks. |

Concealed pasteboard types (password managers) are never read.

## Privacy

- Shizi has no server, account or analytics. Text tools never use the network.
- An AI command sends the selected text and its prompt to the interface you chose, and only when you click it or press its shortcut. Text over 20,000 characters asks first. The provider bills you and its privacy policy applies.
- API keys are kept in the macOS keychain, never in `settings.json`. Because the build has no Apple developer signature, macOS may ask for your login password once after an update.
- Plain `http` is accepted only for this Mac and the local network, and redirects are refused so that a key cannot follow one to another host.
- Questions and answers are not saved.

## Extensions

Shizi looks for extensions in, in order:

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
| API keys | login keychain, item “PopBar AI 接口密钥” |
| Launch-at-login agent | `~/Library/LaunchAgents/com.popbar.app.plist` |

Settings are plain JSON; deleting the file restores the defaults.
Keys stay in the keychain until you delete the interface or use **恢复默认设置**.

## Project layout

```
src/
  main.rs            app entry point, single-instance guard, icon export, activation policy
  app.rs             main window, selection handling, action dispatch, hotkey polling
  anim.rs            damped spring physics solver and stagger helpers
  bar.rs             floating bar preview and 3×3 practice grid
  lens.rs            practice page header, glass card, selection kinds
  prefs.rs           the six settings pages and live preview
  prefs/
    ai.rs            interfaces, presets, model list and command editor
    reorder.rs       drag-to-reorder geometry, spring insertion line, floating chip
    spectrum.rs      custom color ring, SV square, and color presets
  theme.rs           light/dark palette tokens and system font stack
  widgets.rs         macOS pill switches, spring segmented bars, tactile buttons
  model.rs           settings, search engine presets, hotkeys, atomic save
  icons.rs           the app icon and action glyphs (drawn in code)
  login.rs           SMAppService login item and legacy LaunchAgent migration
  textops.rs         text tools (pure functions)
  ai.rs              interfaces, commands, both protocols, streaming, error messages
  assist.rs          the state of one AI answer and its result window
  net.rs / net.m     streaming HTTP on NSURLSession
  secrets.rs         API keys in the macOS keychain
  extensions.rs      .popclipext discovery, installation, script running
  clipwatch.rs       pasteboard watcher, idle/keypress counters, pointer helpers
  selectionwatch.rs  Accessibility-based selection watching with idle backoff
  word.rs            Microsoft Word Apple Events bridge
  mac.rs / *.m       Objective-C shims (selection bar, result window, status item, hotkeys, login item)
scripts/
  ensure-local-signing-cert.sh  creates/verifies local code-signing cert for stable TCC grants
build.rs             compiles the Objective-C sources and links frameworks
package.sh           builds and signs dist/Shizi.app
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Bug reports and PRs are welcome; this
is a macOS-only project, so the CI runs on macOS.

## License

[MIT](LICENSE) © 2026 Shizi contributors.

---

## 中文说明

**拾字（Shizi，0.8 之前叫 PopBar）是一个 macOS 划词工具条**：在任意 App 里选中文字，光标旁会浮出一排操作按钮，
不必先去菜单栏找命令。

### 功能

- **划词试验台**：主窗口打开就是试验台，默认选中「书店」。文字、链接和邮箱示例都可以编辑，切换后再回来，草稿和选区仍在。试验台是一张玻璃卡片，左下角标出选区类型，九个固定位置的命令会随选区亮起；悬停在灰色命令上可查看启用条件。「减少动态效果」保留全部提示，图标不再位移。
- **设置**：点首页右上角的齿轮或按 ⌘, 进入，操作、扩展、AI、触发与权限、外观、软件各占一页；左上角箭头或 Esc 返回首页。
- **自定义跨 App 浮条**：在「设置 → 操作」按住六点抓手或命令名称拖动，弹簧插入线会跟随缝隙，在目标位置松手即保存，重开后顺序仍在。贴近列表边缘可自动滚动，按 Esc 可取消；也能选中一行后用 ⌥↑ / ⌥↓ 或列表上方箭头微调。行尾胶囊开关只管显隐，首页九格不跟着换位。
- **毛玻璃原生浮条**：浅色/深色模式下使用 macOS `NSVisualEffectView` 毛玻璃，按下键盘即可顺滑收起。浮条只排出当前能用的命令：选到链接才有「打开链接」，选到邮箱才有「电子邮件」。
- **指向时放大**：指到的图标像 Dock 一样鼓出玻璃边缘，旁边的略微放大，名字立即显示在外侧。点击范围始终不动。可在「设置 → 外观」关闭；系统开启「减少动态效果」时只保留颜色高亮。
- **流光**：浮条弹出时，一道光沿边缘走一圈就停。可在「设置 → 外观」选晚霞、虹彩、极光、霓虹、鎏金，或关闭；系统开启「减少动态效果」时不播放。
- **悬停展开**：在「AI」「文本」「拼写」上稍停，第二排就从图标外侧长出来，第一排保留；点一下则立即展开。指向文本命令时，先看到处理后的结果。悬停不会发送任何内容给 AI。
- **完成与撤销**：拷贝、搜索等成功后，浮条收成一个对勾。直接替换原文后，约 5 秒内可点「撤销」；如果那段文字又被改动过，拾字不会动它。只能靠粘贴写入的 App 不显示「撤销」，可按 ⌘Z。
- **内置 9 个操作**：搜索（支持切换 Google / Bing / 百度 / DuckDuckGo / 自定义 `{q}` URL 模板）、打开链接、剪切、拷贝、粘贴、在访达中显示、词典、电子邮件、拼写。
- **文本处理**：「文本」的第二排里有：合并换行、去多余空格、中英空格、大写、小写、首字母大写和字数。全部在本机完成；能替换就直接替换原文，不能就拷贝。
- **AI 命令，接口自己定**：自带翻译、改写、总结、解释，可改名、排序、改提示词，最多 8 个。支持任意 OpenAI 或 Anthropic 兼容地址：可选预设（本机 [Magpie](https://github.com/yetone/magpie)、OpenAI、Anthropic、DeepSeek、Kimi、智谱、通义千问、硅基流动、OpenRouter、Ollama、LM Studio），也可自己填写，并能检测协议、读取模型列表、测试连接。
  - 结果在光标旁的玻璃窗里逐步显示，顶部写明发往哪个地址、哪个模型。可替换、拷贝、停止、重试，也可直接换一个命令处理同一段文字；请求失败时可一键打开该接口的设置。
  - 可开启 `⌃⌥1` 至 `⌃⌥8`，选中文字后直接执行对应命令（默认关闭）。没有辅助功能权限时改用刚拷贝的文字，并会先显示内容、由你确认后再发送。
- **三种唤起方式**
  - 剪贴板模式（默认，**无需授权**）：在任意 App 里按 ⌘C，操作栏就会出现在光标旁。
  - 全局快捷键模式（可选，**无需授权**）：按 `⌥P` / `⌥Space` / `⌃⌥P` / `⌘⇧P` 随时呼出当前剪贴板文字的操作栏。
  - 辅助功能模式（可选开启）：以空闲自适应降频轮询监听其他 App 的实时选区，选中即出现。微信、QQ 等不提供选区的 App 由“兼容取词”（默认开启）代为拷贝并立即还原剪贴板；Finder、表格、密码管理器和远程桌面不会这样做。Cage 需另外开启，因为它会把 ⌘C 传给里面的 Linux，在终端里会中断正在运行的命令。
- **兼容 PopClip 扩展**：自动读取 `.popclipext`，运行其中的 AppleScript 或 shell 脚本；把 `.popclipext` 文件夹或 `.popclipextz`/`.zip` 拖进窗口即可安装，支持在设置中一键刷新或打开扩展目录。
- **外观可调**：可输入或微调大小与不透明度，支持自动、浅色、深色毛玻璃配色，也可用预设圆点、色环和方块直接取色，实时预览支持鼠标悬停试滑。
- **菜单栏与原生登录项**：隐藏 Dock 图标且支持单实例唤醒；macOS 13+ 使用系统原生 `SMAppService` 登录项开机自启，本地从源码构建可运行 `./scripts/ensure-local-signing-cert.sh` 建立持久签名证书，避免重启或更新后重复请求辅助功能授权。
- **Word 适配**：跨页选中时通过 Apple Events 取回完整选区。

界面目前是简体中文，欢迎提交其他语言的本地化。

### 安装

- 从 [Releases](../../releases) 下载 `Shizi-*.zip`，解压后把 `Shizi.app` 拖进“应用程序”。从 PopBar（0.8 之前）升级时，请删掉旧的 `PopBar.app`，设置、扩展和密钥都会保留。
  构建使用 ad-hoc 签名，第一次打开需要 **右键 → 打开**（或到“系统设置 → 隐私与安全性”里点“仍要打开”）。
- 或从源码构建：

```sh
xcode-select --install     # 如果还没装命令行工具
cargo run                  # 开发运行
./package.sh               # 生成 dist/Shizi.app
./package.sh --install     # 生成并安装到 /Applications
```

### 权限

- 剪贴板模式不需要任何权限；密码管理器标记为隐藏的剪贴板内容不会被读取。
- “兼容取词”只在拖选或双击文字后、且系统读不到选区时借用剪贴板，读完马上放回原内容；剪贴板里有隐藏内容或无法完整保存时不会动用。剪贴板历史类工具可能会记录到这次拷贝。
- 要监听其他 App 的实时选区，需要在“系统设置 → 隐私与安全性 → 辅助功能”里允许拾字。
- Word 适配会请求“自动化”权限。

### 隐私

- 拾字没有服务器、账号和统计。文本处理不联网。
- 只有点 AI 命令或按它的快捷键时，选中的文字和提示词才会发给你选的接口；超过 2 万字会先询问。费用由服务商收取，数据处理按服务商的隐私政策。
- 密钥只存在 macOS 钥匙串，不写入 `settings.json`。本构建没有苹果开发者签名，更新后系统可能要求输入一次登录密码。
- 普通 `http` 只允许本机和局域网地址；拒绝重定向，避免密钥被带到其他地址。
- 不保存提问和回答。

### 数据位置

- 设置：`~/Library/Application Support/PopBar/settings.json`（纯 JSON，删掉即恢复默认；文件夹沿用旧名，升级后设置不变）
- 密钥：登录钥匙串中的「PopBar AI 接口密钥」，删除接口或「恢复默认设置」时一并清除
- 扩展：`~/Library/Application Support/PopBar/Extensions`

### 声明

拾字是独立项目，与 PopClip / Pilotmoon Software 没有关联，也未获其背书。
“PopClip” 是其权利人的商标，此处只用于说明扩展格式。
对 `.popclipext` 的支持是独立实现：只在文件格式层面读取扩展包，让已有扩展能继续使用；
本项目不包含 PopClip 的任何代码、美术资源、字体或其他资源。

### 许可

[MIT](LICENSE)。