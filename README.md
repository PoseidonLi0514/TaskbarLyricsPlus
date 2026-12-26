# 任务栏歌词 · TaskbarLyricsPlus

[![build](https://github.com/PoseidonLi0514/TaskbarLyricsPlus/actions/workflows/build.yml/badge.svg)](https://github.com/PoseidonLi0514/TaskbarLyricsPlus/actions/workflows/build.yml)
[![license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

面向 Windows 11 x64 的轻量任务栏音乐与天气小组件，基于 [ChissaQAQ/TaskbarLyrics](https://github.com/ChissaQAQ/TaskbarLyrics)（v2.0.0）二次开发，采用 Rust + CPUI 编写，无需安装 .NET 运行时。

![逐字歌词、译文、悬停播放控制和右对齐动画](docs/taskbar-v2.gif)

## 下载与快速上手

[下载 Windows x64 ZIP](https://github.com/PoseidonLi0514/TaskbarLyricsPlus/releases/latest/download/TaskbarLyrics-win-x64.zip) · [单文件 EXE](https://github.com/PoseidonLi0514/TaskbarLyricsPlus/releases/latest/download/TaskbarLyrics.exe) · [发布页](https://github.com/PoseidonLi0514/TaskbarLyricsPlus/releases/latest)

1. 解压运行 `TaskbarLyrics.exe`（默认支持任务栏自动避让嵌入，也可右键切换为独立置顶浮窗）。
2. 在音乐播放器中开启「系统媒体控件（SMTC）」；首次安装默认关闭联网，按需在「右键 → 设置 → 歌词」中开启在线搜词与配图。
3. 鼠标悬停查看歌名、封面与播控按钮，左键点击展开滚动歌词 / 天气浮窗，滚轮在歌词与天气槽位间平滑切换。

## 主要功能

- **任务栏歌词与播控**：双行/单行逐字歌词、译文/罗马音/下一句预览、单曲与全局时间偏移、底部可点击/拖拽进度条、悬停封面与播控按钮、全屏自动隐藏。
- **Fluent 媒体与滚动歌词浮窗**：点击歌词条弹出媒体卡片，实时同步滚动歌词，支持进度跳转、播控、随机/循环切换与收藏。
- **任务栏天气与 24h 预报浮窗**：任务栏集成天气槽位，支持自动轮播与鼠标滚轮切换（可反转滚轮方向），支持 Windows 原生定位或手动城市搜索（Open-Meteo 数据源），点击查看 24 小时逐时预报。
- **QQ 音乐专项适配**：支持 QRC 逐字歌词解析、SMTC 时间轴稳态防串台、UIA 进度跳转与底栏收藏状态同步。
- **听歌统计与年度报告**：本地记录听歌历史，按播放器与时间范围查看趋势、排行、时段热力图和年度汇总，支持导出/合并备份与分享图。

## 与原项目（TaskbarLyrics v2.0.0）的区别

| 方面 | TaskbarLyricsPlus（本仓库） |
| --- | --- |
| **任务栏天气** | 新增任务栏天气槽位、24h 天气浮窗、自动轮播与悬停滚轮平滑切换（支持滚轮方向反转） |
| **媒体与歌词浮窗** | 新增点击歌词条弹出的 Fluent 媒体控制与实时滚动歌词卡片，以及收藏按钮 |
| **底部进度条** | 新增任务栏底部可点击/拖拽进度条，支持自适应或自定义颜色与透明度 |
| **QQ 音乐适配** | 新增 QQ 音乐 QRC 逐字歌词、时间轴稳态修正、UIA 进度跳转与收藏状态同步 |
| **宽度与悬停体验** | 默认固定歌词宽度，悬停长歌名/歌手改为限宽单向无缝滚动，避免任务栏宽度抖动 |
| **发布与更新** | 内置检查更新指向本仓库 Releases，推送 `v2.*` 标签自动构建并发布；数据目录继续兼容 `%LOCALAPPDATA%\TaskbarLyrics\v2` |

## 从源码构建

准备 Windows x64 稳定版 Rust 工具链与 Python 3.11+（依赖 `Pillow`）：

```powershell
# 本地快速测试包（输出至 Temp/cp3-fast/TaskbarLyrics.exe）
cargo build --profile fast
python -B bench/package.py --fast

# 正式发布构建与校验（输出至 publish/v2/）
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=/build"
cargo build --release --locked
python -B bench/package.py
python -B bench/verify.py
python -B bench/migration.py
python -B bench/motion.py
```

## 致谢与协议

- 特别感谢原项目 **[ChissaQAQ/TaskbarLyrics](https://github.com/ChissaQAQ/TaskbarLyrics)** 及其作者，提供了出色的 Rust + CPUI 架构、任务栏嵌入方案、流畅动效、听歌统计与工程校验基石；本仓库的所有增强功能均在其 v2.0.0 之上演进。
- 感谢底层 UI 框架 **[CPUI](https://github.com/DEEIX-AI/cpui)**（见 [LICENSE](licenses/cpui/LICENSE) 与 [NOTICE](licenses/cpui/NOTICE)）。
- 本项目沿用原项目 [MIT 许可证](LICENSE)。遇到问题请[提交 Issue](https://github.com/PoseidonLi0514/TaskbarLyricsPlus/issues)。
