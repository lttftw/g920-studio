# G920 Studio

<img src="docs/screenshots/app-icon.png" width="88" alt="G920 Studio icon">

面向 **XST G920PRO**（PMW3395 + JM03）的 Windows 本地配置与备份工具。

- 配置 DPI、回报率、按键映射、主灯与休眠等设备参数
- 修改仅进入本地草稿；确认“应用更改”后才写入，写入前自动备份、写入后逐字节回读校验
- 只读写鼠标配置，不读取、不修改、不刷写固件，不包含原版 OemDrv.exe 或任何驱动/固件
- Windows 10 / 11 x64；安装包见 [Releases](../../releases)（Windows 安装器，per-user，无需管理员，不含 CLI）

## 许可与证书

- **许可证**：MIT License，Copyright (c) 2026 G920 Studio contributors。全文见 [LICENSE](LICENSE)。
- **第三方组件**：Lucide 图标（ISC）、GPUI（Apache-2.0）及 Rust 依赖；完整许可与依赖清单见 [THIRD-PARTY-NOTICES.txt](installer/payload/THIRD-PARTY-NOTICES.txt)。
- **代码签名**：当前安装器与可执行文件未使用 Authenticode 代码签名证书，未签名。
