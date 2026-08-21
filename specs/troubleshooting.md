# WireType 安装与故障排查

## 先确认一件事

只有系统里已经出现并启用了 WireType 输入源，切换快捷键才有意义。没有这个输入源时，反复按 `Control + Space`、地球键或 Windows 切换键都不会把它变出来。

## macOS

### 输入源列表里没有 WireType

1. 确认 `~/Library/Input Methods/WireType.app` 存在；
2. 确认 app 能通过 `codesign --verify --deep --strict`；
3. 打开“系统设置 → 键盘 → 文本输入 → 编辑”；
4. 在简体中文或第三方输入法列表中明确添加 WireType；
5. 添加成功后，先从菜单栏输入法菜单直接选择一次 WireType；
6. 此后再使用系统已配置的切换键。macOS 的 `Control + Space` 默认动作是“选择上一个输入源”，新加入的 WireType 尚未成为最近输入源时，它可能仍只在原来的两个输入源之间切换。

`TISRegisterInputSource`/`TISEnableInputSource` 返回成功不等于用户已经在系统设置中添加，也不等于它是当前输入源。

`wiretype-register` 的查询和选择模式不会再隐式调用 enable；重复安装也只会在 TIS 确认尚未启用时请求一次授权，避免仅为诊断反复弹出“Allow wiretype-register to enable WireType”。

若 WireType 已在输入法菜单中出现但呈灰色，先保存工作并注销、重新登录一次。macOS 会在登录时重建 Text Services、`IMKLaunchAgent` 和每个文稿的输入上下文缓存；反复点击 Allow、重复 enable 或删除重加不能代替这一步。重新登录后应先在 TextEdit 正文中放置光标，再从菜单选择 WireType。

### 能看到但没有输入

- 先在 TextEdit 新建普通文档，确认不是密码框或 Secure Input；
- 用实体键盘输入，合成按键和 UI 自动化不能证明 InputMethodKit 事件链；
- 切换到其他输入源再切回，确认菜单栏真实显示 WireType；
- 打开 WireType 设置，导出诊断包；
- 若候选窗口异常关闭，按 Escape 或重新聚焦后再输入；核心会清空旧 composition。

macOS 26 的 `IMKLaunchAgent` 可能在输入法 XPC endpoint 尚未就绪时记录 `unrecognized 'InputMethodConnectionName' value`；人工 smoke client 对已正常工作的输入法也可能触发同一条日志。不要只凭这一行判断连接失败，应继续确认后续是否出现 endpoint 注册和 `Activate Server`。

### 升级或回滚

`install.sh` 会把每个 app 保存到内容哈希标识的不可变版本目录，再原子替换活动 app；注册失败时恢复上一份。运行 `rollback.sh` 可显式切回上一版。词典更新与 app 更新彼此独立，设置页也可单独回滚 WTD。

`uninstall.sh` 默认把输入法 app 移入废纸篓并保留设置、词典、学习和 app 回滚历史。只有显式传入 `--purge-app-history` 或 `--remove-user-data` 才清理对应内容，删除个人数据前应先导出需要保留的用户词。

正式发布包必须是 universal、Developer ID 签名并经过 Apple 公证；Apple Development 或 ad-hoc 包只用于本机开发测试。

## Windows

### 安装后没有 WireType

1. 使用与系统架构匹配的包：x64 或 ARM64；
2. 在 PowerShell 中运行 `install.ps1`，记录任何 `regsvr32` 错误；
3. 打开“设置 → 时间和语言 → 语言和区域”，在中文输入法中添加 WireType；
4. 必要时注销登录或重启 `ctfmon.exe`；
5. 输入源出现后再使用 `Win + Space` 选择。

安装器会先按 `SHA256SUMS.txt` 校验 DLL、设置程序和 WTD，并尝试修复损坏的不可变版本。普通安装不要使用 `-SkipCtfmon`；该参数只用于事务测试或明确不希望脚本启动 `ctfmon.exe` 的受控环境。

### 设置程序或学习失效

- 从开始菜单打开“WireType 设置”；
- 确认 `%LOCALAPPDATA%\WireType` 可写；
- 用户库损坏时，输入核心会禁用学习但继续提供系统候选，不会覆盖损坏原文件；
- 导出诊断包查看用户库完整性和计数，不会导出词语正文；
- `rollback.ps1` 切换到上一不可变安装版本；
- `uninstall.ps1` 默认保留个人数据，只有 `-RemoveUserData` 会删除。

Windows 交叉构建和 PE 静态检查不能替代真实 PowerShell、COM/TSF、Notepad 和应用兼容测试。

## 报告问题时提供

- 平台、系统版本和 CPU 架构；
- WireType 版本；
- 出问题的应用名和版本；
- 是否能在 TextEdit/Notepad 复现；
- 不包含敏感正文的复现步骤；
- 用户主动导出的诊断包。

不要在公开问题中上传完整用户数据库或用户词导出，除非已经人工检查并确认可公开。
