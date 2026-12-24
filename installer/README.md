# G920 Studio Windows 安装包

面向最终用户的 **per-user** 安装器（Inno Setup 6.5+，本机 6.7.3）：

- 只包含 GUI（`G920Studio.exe`），**不包含 `xstctl.exe`**
- GUI 使用 **静态 CRT** 构建，不依赖 VC++ Redistributable（导入表无 `VCRUNTIME140.dll` / UCRT API）
- 默认安装到 `%LOCALAPPDATA%\Programs\G920 Studio\`，无需管理员权限
- 固定 `AppId`，升级会覆盖旧版本；安装/升级前通过 Restart Manager 关闭运行中的 G920 Studio
- 开始菜单快捷方式 + 可选桌面快捷方式 + 卸载程序 + 控制面板卸载项
- 卸载只删除安装目录，**保留** `%LOCALAPPDATA%\G920Studio\`（设置、日志、备份）
- MIT License（安装时显示许可页）；附带 Lucide ISC、GPUI Apache-2.0、317 个 Rust 依赖的许可清单

## 目录

```text
installer/
  G920Studio.iss               Inno Setup 脚本
  ChineseSimplified.isl        安装向导简体中文（Inno Setup 官方仓库，6.5.0+）
  payload/                     安装器实际打包的 6 个文件
    G920Studio.exe             v0.6.1 静态 CRT + 图标/版本资源
    LICENSE.txt                MIT
    LICENSE-LUCIDE.txt         Lucide ISC
    LICENSE-GPUI-APACHE.txt    GPUI Apache-2.0
    THIRD-PARTY-NOTICES.txt    tools/make_notices.py 生成（317 crates）
    README.txt                 最终用户说明
```

安装器输出：`dist/installer/G920Studio-Setup-0.6.1.exe`。

## 构建步骤（PowerShell，仓库 `g920-studio/` 下）

1. **生成图标**（只有修改 `assets/app-icon.svg` 时需要；`assets/app.ico` 已提交）：

   ```powershell
   python tools\make_icon.py
   ```

   依赖：Pillow + 本机 Edge/Chrome（无头渲染 SVG → 1024 PNG → 多尺寸 ICO）。

2. **静态 CRT 构建 GUI 并嵌入图标/版本资源**：

   ```powershell
   $env:CC = "clang-cl"
   $env:AR = "llvm-lib"
   $env:CC_x86_64_pc_windows_msvc = "clang-cl"
   $env:RUSTFLAGS = "-C target-feature=+crt-static"
   cargo build --release --bin g920-studio
   ```

   `build.rs` 调用 LLVM 自带的 `llvm-rc` 编译 ICON + VERSIONINFO 资源并链接进 GUI。
   构建后应确认导入表不含 `VCRUNTIME140.dll`。

3. **更新 payload**：

   ```powershell
   copy target\release\g920-studio.exe installer\payload\G920Studio.exe
   python tools\make_notices.py
   ```

4. **编译安装器**（Inno Setup 6.5+，仅构建时工具）：

   ```powershell
   & "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" installer\G920Studio.iss
   ```

   输出 `dist\installer\G920Studio-Setup-0.6.1.exe`。

## 安装器关键设置

| 设置 | 值 / 作用 |
|---|---|
| `AppId` | `{{D9C4A7E2-3B61-4F8A-9E52-7A1C6D0B8F34}`，升级保持同一 ID |
| `PrivilegesRequired` | `lowest`（当前用户） |
| `DefaultDirName` | `{localappdata}\Programs\G920 Studio` |
| `MinVersion` / 架构 | Windows 10 / x64 |
| `CloseApplications` | `yes`（Restart Manager；升级时关闭运行中的旧实例） |
| `RestartApplications` | `no`（安装后不自动重启旧窗口） |
| `LicenseFile` | `payload\LICENSE.txt`（MIT） |
| 用户数据 | 不写入安装目录、不删除 `%LOCALAPPDATA%\G920Studio` |

## 验证记录

- 版本资源：`FileVersion/ProductVersion 0.6.1`、`G920 Studio`、`XINSHUNTIAN`、`MIT License`；
  exe 资源含 ICON/GROUP_ICON/VERSIONINFO/MANIFEST（16–256 多尺寸 ICO）。
- 静态导入表：仅系统 DLL（kernel32/user32/d3d11/dcomp/dwrite/…），**无 `VCRUNTIME140.dll`、无 `api-ms-win-crt-*`**。
- 静默安装到隔离目录：6 个 payload 文件 + `unins000.*`；无 `xstctl.exe`；开始菜单 3 个快捷方式；`HKCU` 卸载项正常。
- 已安装程序可启动（DEMO 渲染正常，窗口截图见 `_analysis/installer/installed_overview_light.png`）。
- 运行中再次安装：Restart Manager 关闭旧实例并成功覆盖，`exit=0`、无需重启。
- 静默卸载：安装目录、开始菜单组、HKCU 卸载项全部移除；用户数据 `%LOCALAPPDATA%\G920Studio`（70 文件 / 68 备份）前后不变。
- 安装器未签名（无 Authenticode 证书）；公开分发前建议签名。详细证据：`../../_analysis/installer/installer_v061.md`。
