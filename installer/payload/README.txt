G920 Studio 0.6.1
=================

面向 XST G920PRO（PMW3395 + JM03）的本地配置与备份工具。
Rust + GPUI 原生界面，安装包只包含 GUI（不含 CLI）。

系统要求
--------
- Windows 10 / 11，64 位（x64）
- 一台 XST G920PRO 鼠标（2.4G 接收器或 USB 线）
- 无需 .NET / WebView2 / Python / Node，也无需单独安装 VC++ 运行库
  （本安装包的 G920Studio.exe 使用静态 CRT 链接）
- 无需管理员权限；默认安装到当前用户目录

安装位置
--------
默认：%LOCALAPPDATA%\Programs\G920 Studio\
开始菜单快捷方式：G920 Studio

使用
----
1. 退出原版 OemDrv 或其它占用鼠标 HID 的程序。
2. 启动 G920 Studio；右上角可切换深/浅主题、刷新设备状态。
3. 在线时直接编辑设置，修改只进入本地草稿。
4. 查看底栏“待应用项”，点击“应用更改”确认写入。
   写入前自动备份完整 190 字节 EEPROM，写入后逐字节回读验证。
5. 按键映射 K1–K6 可写已验证的直接动作；K6 当前为媒体键“静音”（只读）；
   媒体/键盘复合动作、组合键、宏与 K7 起不存在的按键槽保持只读。

用户数据（卸载不会删除）
------------------------
%LOCALAPPDATA%\G920Studio\
  settings.json        主题、轮询间隔等本机偏好
  activity.log         运行日志
  backups\             每次写入前自动保存的 EEPROM 备份（.bin + .json）

本程序不读取、不修改、不刷写固件，不包含原版 OemDrv.exe 或任何驱动/固件。

卸载
----
在 Windows“设置 → 应用”或开始菜单卸载 G920 Studio。
安装目录、快捷方式与卸载项会被移除；%LOCALAPPDATA%\G920Studio\ 中的
设置、日志与备份默认保留。如需彻底清理，可手动删除该目录。

许可
----
G920 Studio 以 MIT License 发布，见 LICENSE.txt。
第三方组件声明见 THIRD-PARTY-NOTICES.txt（含 Lucide ISC、GPUI Apache-2.0
与 Rust 依赖清单）。

提示
----
- 安装/升级前请先关闭正在运行的 G920 Studio；安装器会尝试通过 Restart
  Manager 关闭占用文件的旧实例。
- 本安装包未做 Authenticode 数字签名；公开分发前建议签名，当前如遇
  SmartScreen 提示，请核对来源与 SHA-256。
