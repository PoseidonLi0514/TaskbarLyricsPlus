# AGENTS.md

## 测试包构建与打包（默认约定）

本地打测试包时，**默认使用 `fast` 配置并打包到 `Temp` 目录**（不要默认编译 `release` 或覆盖 `publish/v2/`，除非用户明确要求正式发布打包）：

```powershell
cargo build --profile fast
python -B bench/package.py --fast
```

- 默认测试包输出路径：`Temp/cp3-fast/TaskbarLyrics.exe`（已通过 `bench/package.py --fast` 嵌入清单、图标与版本资源）。
- 如需覆盖替换该文件，请先确认没有正在运行的 `TaskbarLyrics.exe` 进程占用文件。

## 常用本地校验

```powershell
# 运行内置单元测试（因使用 windows subsystem，建议等待进程退出并检查 ExitCode）
Start-Process -FilePath .\target\fast\taskbar-lyrics.exe -ArgumentList '--test' -Wait -PassThru
```

- 其他内置测试入口：`--motion-test <dir>`、`--alignment-shots <dir>`、`--parity <dir>`。
- 正式发布构建与打包才使用 `cargo build --release --locked` 与 `python -B bench/package.py`（输出到 `publish/v2/TaskbarLyrics.exe`）。
