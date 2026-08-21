# WireType Windows TSF 实现状态

状态：**x64/ARM64 代码、设置程序、安装事务和签名/打包脚本已实现，双架构产物通过静态检查；尚未在 Windows 实机、VM 或 GitHub Actions 实际执行。**

静态编译成功不能证明 TSF 注册、composition 或候选窗口在真实应用中可用。本文件明确记录两者边界。

## 1. 产物

```text
dist/windows/
├── x64/WireType.dll
├── x64/WireTypeSettings.exe
├── x64/wiretype-v1.wtd
├── arm64/WireType.dll
├── arm64/WireTypeSettings.exe
├── arm64/wiretype-v1.wtd
├── install.ps1
├── rollback.ps1
├── uninstall.ps1
├── sign.ps1
├── package.ps1
├── SHA256SUMS.txt
└── development/
    ├── WireType-0.1.0-development-windows-x64-arm64.zip
    └── SHA256SUMS.txt
```

最新 SHA-256：

| 文件 | SHA-256 |
| --- | --- |
| x64/WireType.dll | `0603089342f3699f8a9e3d305794178c7e87b859cb37b8f427caa61d05eb76af` |
| x64/WireTypeSettings.exe | `c92c3f8aae231563391fd1a008ad61ab0f176e13ffaa908fceda5a966c6d2f57` |
| arm64/WireType.dll | `e2f3fc6feb8fa1f946d9bd1273651a3d1f6087214c3f20e7d9f05e6d4afe43af` |
| arm64/WireTypeSettings.exe | `13639dc845e670fc613d384824f6b948e2c7814288cfe8d95136fc69adc754d2` |
| wiretype-v1.wtd | `9e8997b17bc61f504110a30a2097857512c1a632246049d817f45e62642b1d8b` |
| development ZIP | `520cf6cf44f815b94d09761e0e6c78882b7de3732037277d9958ad7c8010b5ae` |

开发 ZIP 由 `package-development.sh`（或 `make windows-package-development`）生成；固定文件时间和排序后连续两次打包得到相同 SHA-256，并通过 `unzip -t`，且不含 macOS AppleDouble `._*` 文件。它是未签名开发包，不是公开发布包。

## 2. TSF/COM 已实现代码

- `DllMain`、`DllGetClassObject`、`DllCanUnloadNow`、`DllRegisterServer`、`DllUnregisterServer`；
- 当前用户 COM InprocServer32 注册；
- 简体中文 TSF language profile 与 keyboard TIP category；
- `ITfTextInputProcessorEx`、`ITfKeyEventSink`、`ITfThreadMgrEventSink`；
- synchronous read/write edit session；
- composition 创建、marked text 更新、UTF-8 → UTF-16 光标换算、上屏与结束；
- 在同步 TSF edit session 内读取选区前最多 64 个 UTF-16 单元，交给核心截断和上下文排序；读取失败不影响输入；
- 焦点、context push/pop、取消残留 composition；
- 共享 WTD、学习数据库、设置热重载、内部中英文切换和边界键；
- 注册时把包内 WTD 安装到内容寻址词典仓库，损坏时回退上一版或包内版本。

## 3. 候选窗口

当前使用无激活、置顶的原生 Win32 LISTBOX：

- 由 TSF `GetTextExt` 跟随 composition/选区；
- 超出工作区时左右夹紧、下方不足时翻到上方；
- 按所属窗口 DPI 缩放；
- 系统/亮色/暗色主题；
- 候选编号、高亮和可选正式编码，不显示英文解释；
- 原生 LISTBOX 提供基础 MSAA/UIA 桥接。

尚未在真实多显示器、远程桌面、全屏应用、缩放切换和读屏器中验证。

## 4. 设置程序

`WireTypeSettings.exe` 是原生 Win32 程序，不使用浏览器或 WebView。已实现：

- 候选数量、简繁、标点、学习、扩展词、专名；
- 翻页键、内部快捷键、主题、编码提示、边界键；
- 三分钟教程；
- 用户词新增、编辑、删除、冲突提示、编码解释；
- JSON 导入导出、清空学习、清空全部个人数据；
- 旧规则用户词的系统码推荐与用户确认迁移；
- 用户主动导出的隐私保护诊断 JSON；
- schema/规则版本提示和设置备份。

## 5. 安装、修复、升级、回滚和卸载

安装脚本按当前系统选择 x64 或 ARM64，把版本安装到：

```text
%LOCALAPPDATA%\WireType\versions\<version-hash>
```

流程包括：

- 从包内 `SHA256SUMS.txt` 读取并校验当前架构 DLL、EXE 和 WTD；
- staging 复制和损坏不可变版本修复；
- `regsvr32` 注册；
- 新版注册失败时恢复上一 DLL；
- 原子写入 `current.json`，manifest 写失败也恢复旧注册；
- 开始菜单“WireType 设置”快捷方式；
- `rollback.ps1` 显式恢复上一版；
- `uninstall.ps1` 注销并默认保留个人数据；
- `-RemoveInstalledFiles` 删除版本目录；
- `-RemoveUserData` 删除用户库、设置和诊断日志；
- `-SkipCtfmon` 供测试或受控环境跳过启动 `ctfmon.exe`。

`test-install-transaction.ps1` 覆盖原生 COM 注册、损坏版本 repair、故意无效 DLL 注册失败后的恢复、升级、rollback 和 uninstall。该脚本已加入 Windows 原生 CI，但尚未在 Windows runner 实际执行。

## 6. 签名和正式打包

- `sign.ps1` 对 x64/ARM64 DLL 与 EXE 做 Authenticode 签名、时间戳、验签并重算包内 SHA-256；
- `package.ps1` 生成双架构正式 ZIP，默认拒绝任何没有有效 Authenticode 签名的 DLL/EXE；
- `-AllowUnsigned` 只允许内部开发打包，不能用于正式发布。

当前没有可用的 Windows 正式签名证书，因此本节只完成了代码和脚本，未完成正式签名验证。

## 7. 已完成的非 Windows 验证

- x64 严格 Clippy；
- ARM64 `cargo xwin check`；
- x64/ARM64 release 交叉构建；
- PE Machine 架构正确；
- DLL 五个预期导出存在；
- DLL/EXE 未发现动态 VCRUNTIME、MSVCP、UCRTBASE 依赖；
- 两个架构的 WTD 与主产物逐字节一致；
- `SHA256SUMS.txt` 全部通过；
- 开发 ZIP 结构和压缩数据完整；
- 可重复脚本：`build-cross.sh` 与 `verify-cross.sh`。

CI YAML 已通过本地解析，但“Windows 原生测试工作流已定义”不等于该工作流已经通过。

## 8. 实机验收顺序

1. 在干净 Windows x64 VM 运行 `install.ps1`；
2. 检查语言配置、注册表和 TSF profile；
3. Notepad 输入 `yh`，验证候选、Down、Space、中文逗号和边界键；
4. 验证设置程序、用户词、规则迁移、诊断和学习重启持久化；
5. 运行完整安装事务，验证 repair、失败恢复、升级、rollback 和两种卸载；
6. 验证 Edge/Chrome、Office、VS Code、Windows Terminal、WinUI；
7. 验证高 DPI、多显示器、深浅色、读屏器、远程桌面和锁屏恢复；
8. 在 ARM64 真机或 VM 重复核心矩阵；
9. 最后完成 Authenticode、时间戳、SmartScreen 和干净机正式包验证。

以上实机步骤未完成前，不得称 Windows 版本可用、已发布或通过实机验收。
