# WireType for Windows

WireType 的 Windows 外壳是原生 Rust TSF COM DLL，不依赖 Rime、WebView 或云服务。x64 与 ARM64 均已交叉构建并通过静态 PE 检查，但尚未在 Windows 实机或 VM 中执行；因此当前状态是“开发包”，不是已验证可用版本。

## 包内容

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
└── development/WireType-0.1.0-development-windows-x64-arm64.zip
```

输入法从 DLL 相邻目录读取 `wiretype-v1.wtd`。个人数据默认保存在：

```text
%LOCALAPPDATA%\WireType\user-v1.sqlite3
%LOCALAPPDATA%\WireType\settings.json
%LOCALAPPDATA%\WireType\logs\wiretype.log
```

文件名中的 `user-v1` 是历史名称，数据库内部 schema 当前为 v2。

## 构建

Windows 本机：

```powershell
.\platforms\windows\scripts\build.ps1 -Architecture x64
# ARM64 使用：-Architecture arm64
```

macOS 交叉构建 x64 与 ARM64：

```bash
rustup component add llvm-tools-preview
cargo install cargo-xwin --version 0.19.2 --locked
platforms/windows/scripts/build-cross.sh
```

产物写入 `dist/windows/x64` 与 `dist/windows/arm64`。

当前未签名开发 ZIP 位于 `dist/windows/development/`；它包含两个架构、安装/回滚/卸载脚本和包内校验清单，只用于开发验证。

重新生成并校验开发 ZIP：

```bash
make windows-package-development
```

## 静态验证

交叉构建后运行：

```bash
platforms/windows/scripts/verify-cross.sh
```

脚本会检查：

- x64/ARM64 PE Machine 类型；
- `DllMain`、`DllGetClassObject`、`DllCanUnloadNow`、`DllRegisterServer`、`DllUnregisterServer`；
- DLL/EXE 没有动态依赖 VCRUNTIME、MSVCP 或 UCRTBASE；
- 两个架构的 WTD 与主产物逐字节一致；
- `SHA256SUMS.txt` 全部匹配。

这些检查不能替代 Windows PowerShell 解析、COM/TSF 注册、真实按键、composition 或候选窗口测试。

## 安装、回滚与卸载

在 Windows PowerShell 中，从 `dist/windows` 运行：

```powershell
.\install.ps1
.\rollback.ps1
.\uninstall.ps1
```

安装脚本自动选择 x64 或 ARM64，并把版本放在：

```text
%LOCALAPPDATA%\WireType\versions\<version-hash>
```

新版本注册失败时会尝试恢复上一 DLL；`rollback.ps1` 可显式恢复上一版。卸载默认保留用户数据：

```powershell
.\uninstall.ps1 -RemoveInstalledFiles
.\uninstall.ps1 -RemoveInstalledFiles -RemoveUserData
```

第二条命令会删除用户词典、设置和诊断日志，执行前应先导出需要保留的用户词。

安装器从 `SHA256SUMS.txt` 读取当前架构的 DLL、设置程序和 WTD 校验值，并会修复已损坏的不可变版本。`current.json` 原子写入失败时也会恢复旧注册。自动测试或受控环境可传入 `-SkipCtfmon`，普通用户不需要。

Windows 原生事务测试入口：

```powershell
.\platforms\windows\scripts\test-install-transaction.ps1 -PackageRoot dist\windows
```

它覆盖 COM 注册、损坏版本 repair、故意无效 DLL 的失败恢复、升级、rollback 和 uninstall。工作流已经定义，但尚未在真实 Windows runner 执行，不能算作已通过。

## 正式签名与打包

`sign.ps1` 对 x64/ARM64 DLL 与 EXE 做 Authenticode 签名、时间戳和验签；`package.ps1` 默认拒绝未签名二进制，然后生成双架构发布 ZIP。当前没有 Windows 正式证书，因此只有未签名开发包，没有可公开发布的 Windows 包。

## 设置与输入规则

安装后可从开始菜单打开“WireType 设置”，或直接运行当前版本目录中的 `WireTypeSettings.exe`。设置程序包含：

- 候选数量、简繁、标点、学习、扩展词和专名；
- 翻页键、可配置的单 Control / 单 Shift 内部中英文快捷键、候选主题和编码显示；
- 可选边界键；
- 三分钟教程；
- 用户词增删改、冲突提示、编码解释和 JSON 导入导出；
- 清空学习或彻底清空个人数据。

边界键默认关闭。开启后：

```text
yh'r
显示预编辑：yh'r
实际查询：  yhr
候选约束：  音首长度必须为 2
```

边界符不会写入学习记录，也不会在 Enter 提交原码时输出。关闭设置或没有预编辑时，单引号仍是普通标点。

## Windows 实机验收

首次验证按以下最短顺序进行：

1. 在干净 Windows x64 VM 运行 `install.ps1`；
2. 确认语言配置中出现 WireType；
3. 在 Notepad 输入 `yh`，检查候选、Down、Space 和中文逗号；
4. 开启边界键测试 `yh'r`；
5. 验证设置、用户词和学习重启持久化；
6. 验证升级、失败恢复、显式回滚和卸载；
7. 再覆盖浏览器、Office、VS Code、Windows Terminal、WinUI、高 DPI、多显示器、远程桌面和锁屏恢复；
8. 最后在 ARM64 重复核心矩阵并完成正式代码签名。

正式 1.0 还必须完成 Windows 代码签名、干净机器安装/升级/卸载和主要应用兼容矩阵。详细状态见 [`specs/windows-implementation.md`](../../specs/windows-implementation.md)。
