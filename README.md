<p align="center">
  <img src="macos/AppIcon-dario.png" alt="达里奥提肛小助手 Logo" width="148" />
</p>

<h1 align="center">达里奥提肛小助手 (DarioTiGang)</h1>

<p align="center">
  <strong>AI-Synced macOS &amp; Windows Tray Kegel Pacer</strong><br />
  趁 Claude / Codex / Gemini 思考的间隙，让北美御三家在菜单栏 / 系统托盘里陪你一起向心伸缩、科学提肛。
</p>

<p align="center">
  <img src="assets/gifs/beimei_yusanjia.gif" alt="北美御三家同步向心伸缩动图" width="384" />
</p>

## 灵感与简介

每天写代码都在等 AI 思考、跑工具、改重构？与其干瞪着终端里的旋转字符发呆，不如把这段碎片时间交给骨盆底肌健康。

**达里奥提肛小助手**是一款纯 Rust 编写的轻量级跨平台托盘应用（支持 **macOS 11.0+ 通用版**与 **Windows 10/11 x64**，无窗口驻留、极低内存与 CPU 占用）：

- **北美御三家无旋转向心伸缩**：内置 4 套纯解析 SDF 矢量皮肤，全部严格采用**零旋转、纯向心伸缩**节拍动效。
- **零冲突 AI 运行联动**：只读监听本地 Claude Code / Codex / Gemini CLI 会话文件（macOS 上额外只读兼容 Vibe Island 日志与会话状态，绝不写入或抢占任何 Hook / Socket），哪个 AI 在干活，托盘自动切换对应 Logo 并跟着呼吸伸缩，或自动拉起一组提肛节拍。
- **原生深浅色主题自适应**：macOS 使用 AppKit 模板图标；Windows 自动读取系统任务栏深/浅色模式（`SystemUsesLightTheme`）并在切换主题时实时刷新高对比度托盘图标。
- **双毛绒 App 图标一键切换（macOS）**：内置「达里奥（橘毛绒）」与「奥特曼（绿毛绒）」两款应用图标，macOS 菜单内随时热切换；Windows 可执行文件内置多分辨率 `app.ico`（16–256px）与 Per-Monitor V2 高 DPI Manifest。
- **演示模式（持续伸缩）**：不跑 AI 也能随时在托盘菜单开启演示模式，自动轮播御三家伸缩效果，或锁定单一皮肤持续展示。
- **久坐提醒 & 科学提肛节拍**：基于系统空闲计时（macOS `IOKit HIDIdleTime` / Windows `GetLastInputInfo`）的智能久坐提醒（离开电脑自动暂停/重置）、三档训练强度（轻/中/重）、macOS 菜单栏原生 CoreText 清晰倒数 / Windows 托盘悬停倒数提示、纯代码合成的柔和办公向提示音（静音友好，3 秒空闲自动释放音频流），以及每日打卡与连续天数统计。
- **一键导出透明 GIF 表情包**：菜单一键导出 5 张透明背景循环 GIF（单图 + 御三家合体波浪）到桌面，微信/群聊/文档即插即用。

## 北美御三家动效预览

| Claude · 达里奥 | Claude Code 字符星芒 | OpenAI · 奥特曼 | Gemini · 四角星 |
| :---: | :---: | :---: | :---: |
| <img src="assets/gifs/claude.gif" alt="Claude" width="88" /> | <img src="assets/gifs/claude_code.gif" alt="Claude Code" width="88" /> | <img src="assets/gifs/openai.gif" alt="OpenAI" width="88" /> | <img src="assets/gifs/gemini.gif" alt="Gemini" width="88" /> |
| 12 瓣星芒向心收缩 (`#D97757`) | 6 阶 CLI 字符星芒平滑形变 (`#D97757`) | 六瓣织结中心孔径收缩 (`#10A37F`) | 四角星弧面内收 (`#4285F4`) |

## 安装与首次打开

### macOS（11.0+，Apple Silicon & Intel 通用）

1. 下载发布包 `DarioTiGang-mac-universal.dmg`（或 `.zip`），将 **`达里奥提肛小助手.app`** 拖入 `Applications（应用程序）` 文件夹。
2. 首次启动若遇到 macOS Gatekeeper 提示「无法验证开发者」或「已损坏」（因未经过 Apple 公证且下载文件带有隔离属性），请任选其一放行：
   - **方法一**：打开「系统设置 → 隐私与安全性」，在底部点击「仍要打开」；
   - **方法二**：在终端执行：
     ```bash
     xattr -cr /Applications/达里奥提肛小助手.app
     ```
3. 启动后图标出现在顶部菜单栏，按 **`⌥⇧T`**（Option + Shift + T）可随时开始或停止一组训练。

### Windows（10 / 11，x64 绿色单文件）

1. 下载发布包 `DarioTiGang-win-x64.zip`，解压后直接双击 **`达里奥提肛小助手.exe`** 启动（自带单实例互斥锁，重复双击不会产生多个托盘图标）。
2. 首次打开若遇到 Windows Defender SmartScreen 蓝色弹窗「Windows 已保护你的电脑」（因个人开源工具未购买商业签名证书）：
   - 点击窗口左侧的 **「更多信息」**；
   - 再点击底部出现的 **「仍要运行」** 即可。
3. 启动后图标出现在右下角系统托盘（若被折叠进溢出区，可点击任务栏右侧向上箭头 `^` 并将其拖到任务栏常驻）：
   - **全局快捷键**：按 **`Alt+Shift+T`** 随时开始或停止一组训练。
   - **训练倒数与主题适配**：Windows 托盘图标保持 1:1 清晰正方形不拉伸变形，训练倒数与次数进度实时显示在托盘图标悬停提示中；默认「跟随系统」颜色会自动检测 Windows 深色/浅色任务栏并实时切换高对比度图标。
   - **本地 AI 运行联动**：自动只读监听本地 `~/.claude/sessions`、`~/.codex/sessions` 与 `~/.gemini/tmp` 会话文件（支持 Windows `USERPROFILE` 路径）。

## 命令行与调试环境变量

```bash
# 导出全部 5 张透明 GIF 到指定目录（Windows 终端执行也会自动附着父控制台输出）
dario-tigang --export-gif ./assets/gifs

# 演示模式 / 快速预览（无需等待 AI 运行或久坐计时）
DARIO_TIGANG_DEMO=demo dario-tigang       # 自动轮播御三家持续伸缩
DARIO_TIGANG_DEMO=train dario-tigang      # 启动即进入提肛训练节拍
DARIO_TIGANG_DEMO=remind dario-tigang     # 触发久坐提醒小红点与脉冲
DARIO_TIGANG_DEMO=ai_claude dario-tigang  # 模拟 Claude 正在思考（另支持 ai_openai / ai_gemini）

# 打印状态与动画跟踪日志到 stderr
DARIO_TIGANG_TRACE=1 dario-tigang
```

## 从源码构建

### 环境要求

- **通用**：Rust 工具链（支持 `edition = "2024"`）
- **macOS**：macOS 11.0+；构建通用二进制（Universal Binary）需安装双架构目标：
  ```bash
  rustup target add aarch64-apple-darwin x86_64-apple-darwin
  ```
- **Windows**：Windows 10/11 + Visual Studio Build Tools（含 MSVC 与 Windows SDK `rc.exe`），安装目标：
  ```powershell
  rustup target add x86_64-pc-windows-msvc
  ```

### macOS 开发与打包

```bash
# 运行全部单元测试（严格 0 警告）
RUSTFLAGS="-D warnings" cargo test

# 本地发布构建
RUSTFLAGS="-D warnings" cargo build --release

# 打包 Universal .app / .dmg / .zip（输出至 ./release/）
./scripts/build_release.sh
```

可选使用自己的 Apple 开发者证书签名：

```bash
CODESIGN_IDENTITY="Developer ID Application: Your Team (TEAMID)" ./scripts/build_release.sh
```

### Windows 开发与打包（PowerShell）

```powershell
# 运行全部单元测试（严格 0 警告）
$env:RUSTFLAGS = "-D warnings"
cargo test

# 本地发布构建
cargo build --release

# 打包绿色版 ZIP（输出至 ./release/DarioTiGang-win-x64.zip，含 UTF-8 BOM 说明文件）
./scripts/build_windows.ps1
```

## 数据存储与卸载

- **macOS**：配置与打卡记录存储在 `~/Library/Application Support/DarioTiGang/state.json`。
- **Windows**：配置与打卡记录存储在 `%APPDATA%\DarioTiGang\state.json`（开机启动写入当前用户 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`）。
- 全部数据纯本地读写，无任何联网或遥测。
- 如需彻底清理，可在托盘菜单点击 **卸载 → 确认卸载（删除记录和开机启动）**（Windows 会在进程退出后静默删除可执行文件本身）。

## 免责声明

本项目是一个趣味与健康习惯辅助提醒工具，与 Anthropic、OpenAI 或 Google 无任何官方关联；相关名称与视觉灵感仅用于致敬与趣味互动。

## License

[MIT](LICENSE)
