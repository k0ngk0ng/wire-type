# WireType macOS InputMethodKit 实现状态

状态：**universal 开发包、严格验签和安装事务已完成；2026-08-01 已在当前用户的 TextEdit 中通过真实输入源、实体键盘、预编辑、候选与中文上屏闭环，完整应用矩阵仍未完成。**

在本文件的实机门槛完成前，不得把 macOS 版本描述为已发布或可日用。

## 1. 当前开发包

| 项目 | 当前值 |
| --- | --- |
| Bundle ID | `com.k0ngk0ng.inputmethod.WireType` |
| 输入模式 ID | `com.k0ngk0ng.inputmethod.WireType.Hans` |
| 最低系统 | macOS 13.0 |
| 当前架构 | `x86_64 arm64` universal |
| 版本 | 0.1.0 (5) |
| 开发签名 | ad-hoc |
| TeamIdentifier | 无 |
| 工作区 app | `dist/macos/WireType.app` |
| 开发 ZIP | `dist/macos/development/WireType-0.1.0-5-development-universal.zip` |
| ZIP SHA-256 | `d5bd4c4dd98b5b877bd26fd31955188e3e6f051ba785c9ea04a4d4a997ddaed5` |
| 包内 WTD SHA-256 | `9e8997b17bc61f504110a30a2097857512c1a632246049d817f45e62642b1d8b` |
| 用户数据 | `~/Library/Application Support/WireType/` |

当前开发 app 使用可重复构建所需的 ad-hoc 签名。主程序与 `libwiretype_ffi.dylib` 均通过 `lipo` 双架构检查，`codesign --verify --deep --strict` 通过。该签名不是 Developer ID，也不等于 Apple 公证。

主程序只通过 `@rpath/libwiretype_ffi.dylib` 加载包内 Rust 动态库，不含工作区绝对依赖。包内 WTD 与主数据产物一致。

## 2. 已实现

- `NSApplication`、`IMKServer` 和 `WireTypeInputController`；
- 每个输入上下文独立 Rust session；
- NSEvent → JSON `EngineEvent`；
- marked text、光标、commit、FocusIn/FocusOut；
- 新 composition 前通过 `NSTextInputClient` 尝试读取光标前短文本；客户端拒绝或安全字段不可读时退回基础排序；
- `IMKCandidates`、上下选择、翻页、数字键、点击选择；
- 中文标点，以及可配置为轻按 `Control`（默认）、轻按 `Shift` 或关闭的内部中英文切换；组合键不会误触发；
- 可配置翻页键和可选边界键；
- 焦点激活时重新读取设置并重建 session；
- 输入法菜单中的设置和教程入口；
- 原生 AppKit 常规设置、用户词典、三分钟教程；
- 用户词 CRUD、冲突提示、编码解释、JSON 导入导出、清空学习和清空全部个人数据；
- 旧规则用户词的交互迁移：读取系统推荐码与解释，由用户确认后只迁移所选词；
- WTD 安装、活动词典解析和显式 rollback；
- 用户主动导出的隐私保护诊断 JSON；
- 设置损坏降级、用户数据库损坏降级和不记录正文的生命周期日志。

候选通过 `IMKCandidates` 只显示文字与正式编码，不再拼接英文解释。显式 Light/Dark 主题字段会保存，但 `IMKCandidates` 不提供可靠的自定义主题接口，所以 macOS 当前只保证系统候选面板行为；如实机证明不足，再切换自有 `NSPanel`。

## 3. 安装、升级、回滚和卸载事务

脚本使用不可变 app 版本仓库并原子替换活动 app：

- `install.sh`：staging、验签、内容哈希版本、原子安装，注册失败时恢复旧 app；
- `rollback.sh`：显式恢复 previous app 版本；
- `uninstall.sh`：默认把 app 移入废纸篓并保留个人数据；
- `--purge-app-history`：同时清理不可变 app 历史；
- `--remove-user-data`：显式删除设置、词典、学习和诊断数据；
- `package-release.sh`：要求 Developer ID Application、hardened runtime、`WIRETYPE_NOTARY_PROFILE`、notarytool、staple 和 Gatekeeper 验证。
- `package-development.sh`：固定 ZIP 时间与排序、移除扩展属性、拒绝 `._*`/`__MACOSX`、解包后重新严格验签并生成 SHA-256。

`test-install-transaction.sh` 已在临时 HOME、禁止平台注册的环境完成：首次安装、故意注册失败后恢复旧 app、升级、显式 rollback、默认保留个人数据的卸载。该测试验证文件事务，不验证系统设置中的输入源授权或真实按键。

`make macos-package-development` 连续两次生成同一 SHA-256，旧开发 ZIP 中的 AppleDouble 元数据已经清除。

## 4. 输入源注册结论

现代 macOS 要求用户在“系统设置 → 键盘 → 文本输入 → 编辑”中明确添加第三方输入法。`TISRegisterInputSource`、`TISEnableInputSource` 或签名成功都不能代替这一步授权。

历史测试曾出现 `TISSelectInputSource` 返回成功但真实当前源仍是其他输入法，因此以后必须区分：

1. app 已构建、签名和复制；
2. 输入模式能被 API 查询；
3. 系统设置中真实存在并启用了 WireType；
4. `TISCopyCurrentKeyboardInputSource` 的真实值是 WireType；
5. 实体键盘事件确实进入 WireType controller。

2026-08-01 已在当前用户会话确认第 3～5 项：WireType 输入模式真实启用，注销重登后菜单项可选择且 `TISCopyCurrentKeyboardInputSource` 返回 WireType；TextEdit 的实体按键触发了 InputMethodKit marked text、候选面板和文本插入，用户确认能够中文输入。首次安装后若菜单项呈灰色，需要注销并重新登录，让 macOS 重建 Text Services 会话。合成文本或 UI 自动化按键仍不能代替这份实体输入证据。

## 5. 解锁后的最短验证

先只做 TextEdit：

1. 在系统设置中确认列表里真实存在 WireType；若不存在，先明确添加，不能直接尝试切换；
2. 从菜单栏明确选择 WireType，并读取真实当前输入源；
3. 实体键盘输入 `y`、`h`；
4. 候选应包含“以后”和“银行”；
5. 按 Down，再按 Space，应上屏“银行”；
6. 空预编辑时按 `,`，应上屏 `，`；
7. 开启边界键后输入 `yh'r`，确认只保留二字解析；
8. 打开设置、教程、用户词、规则迁移、词典维护和诊断，保存后切回 TextEdit 验证热重载。

随后扩展到 Safari/Chrome、VS Code、Terminal、Word 或同类办公软件、密码框/Secure Input、多桌面、多显示器、深色模式、辅助功能和休眠恢复。

## 6. 尚未通过的发布门

- build 5 新增宽松形码、单修饰键切换和精简候选的实体键盘复验；
- 主要应用、Retina/多显示器、深色模式、辅助功能和一周日用；
- Developer ID Application 与 hardened runtime；
- notarization、stapling 和 Gatekeeper；
- 干净用户真实安装、添加输入源、升级、失败恢复、回滚、卸载和重装；
- 正式包许可证正文、隐私说明、版本说明和发布 SHA-256。

universal 和 ad-hoc 双架构开发验签已经完成，不再列为缺口；它们也不能替代上述正式发布门。
