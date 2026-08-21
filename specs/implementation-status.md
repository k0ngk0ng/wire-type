# WireType 当前实现状态

更新日期：2026-07-30。

## 结论

WireType 已经从研究原型推进到“双平台原生代码、开发包和可重复安装事务均已建立”的阶段，但 **1.0 仍未完成**。macOS 已在当前用户的 TextEdit 中完成真实输入源、实体键盘、预编辑、候选和中文上屏闭环，仍需完成其余应用矩阵；Windows 还需要真实 x64/ARM64 机器或 VM 完成 PowerShell、COM/TSF、设置和输入闭环。Developer ID、公证、Windows 正式签名、真人复测和数据法律审查也仍是发布门。

当前产品方向保持不变：不基于 Rime，从零实现 Rust 共享核心，只支持 macOS 和 Windows。

## 已实现

### 数据、编码和 Excel

- 研究主库为 `data/wiretype-v4.sqlite3`，含 9,565 个汉字、348,974 个 jieba 中文词条和 336,695 条词码；
- 人工词级表覆盖 102 个词、103 条读音；另有 499 个复合词通过“唯一且会改变音首”的人工短语片段修正，`长江大桥` 已从错误的 `zjdq` 修正为 `cjdq`；
- 当前词库层级为 `core` 97,139、`extended` 141,328、`proper-name` 98,927、`single` 11,580；人名 `nr/nrt/nrfg` 进入专名层，低频或长 `ns/nt/nz` 进入专名层，高频常用地名仍可留在核心层；
- 19 项部件归一、9,752 个单字编码变体、6,824 条简繁映射和 702 条失败记录均可追溯；
- `phrase_codes.scheme_version` 与 golden 文件头均为 `wiretype-v1`；正式技术规则见 `encoding-v1.md`；
- `reports/wiretype-codebook.xlsx` 已从最新 v4 SQLite 重建，含 10 个工作表，ZIP/XML 完整性通过；
- 当前 SHA-256：SQLite `22a9b7f56921681dba536fa79efb8f29142fd5c3ecb905a329e6b9049f3d60c2`，Excel `74a6c9bb501ca8b1448f12a4e2b9cfd167abde9f8f55bc628a2423ff46bef568`；Excel 已固定文档创建时间并通过连续两次字节一致导出。

### 生产词典和查询

- WTD v1 使用只读 mmap，保存格式版本、SQLite schema 版本、编码规则版本和负载 SHA-256；
- SQLite 与 WTD 的 346,310 条候选逐字段一致；5,000 个确定性样本形成 4,981 次文本反查和 125,676 次查询，结果全部一致；
- 普通前缀、`u` 单位置通配、字面 `u` 优先、简繁/层级过滤、稳定排序和有界 Top K 已实现；
- Trie/FST/前缀物化表与当前索引已经比较；v1 决定保留 mmap 固定记录 + 二分范围，并明确不引入端到端借用式零拷贝；
- WTD 格式与编码规则的支持区间均为 `[1,1]`，过旧和过新错误可区分；未来 v2 的兼容门已写入规格；
- 运行时词典有内容寻址安装、后台安装、manifest 备份、损坏回退和显式回滚；
- 当前 WTD 整文件 SHA-256 为 `9e8997b17bc61f504110a30a2097857512c1a632246049d817f45e62642b1d8b`，header 内负载 SHA-256 为 `a530aa79dfea208d86a72a1e76d560553b0e7a03c734d573c1e490a93d87bfdb`。

### 输入核心、用户数据和诊断

- `EngineSession` 支持输入、编辑、翻页、数字选择、Space/Enter/Escape、焦点、中英文模式和中文标点；
- 词组完整音首后的形码支持保序跳跃匹配；完整前缀优先，SQLite、WTD 与用户词保持一致；
- 可选边界键已经生效：启用后 `yh'r` 实际查询 `yhr`，并把候选音首长度锁定为 2；边界符不会写入学习键或 Enter 原码；
- 上下文排序已实现：最多 32 个字符的短前文、4 个连续汉字后缀、词典组合词证据；用户学习和精确匹配始终优先，FocusOut 清空且不持久化正文；
- 用户数据库 schema v2 支持 v1 迁移前备份、选择学习、时间衰减、用户词、压制/恢复、JSON 导入导出、仅清空学习和清空全部；
- `SQLITE_FULL`、超过 busy timeout 的长期写锁、空闲 writer 唤醒和写失败内存降级均有专项测试；
- macOS 与 Windows 设置程序均已实现旧规则用户词的交互迁移：展示系统推荐码和解释，只修改用户明确选择的词；
- 设置 schema v1 支持原子保存、上一份备份、旧格式迁移、损坏降级和字段归一；
- 隐私保护诊断包已实现，只输出版本、校验、设置和计数，不输出输入正文、候选或用户词；
- 稳定 C ABI 覆盖 engine/session、设置、用户数据、系统码推荐、词典安装/回滚和诊断，跨边界 panic 会转成错误。

### macOS

- 原生 Swift + InputMethodKit 外壳、marked text、commit、`IMKCandidates`、菜单、焦点热重载和内部中英文切换已实现；默认轻按 Control，可改轻按 Shift 或关闭，组合键不误触发；新 composition 前会在客户端允许时读取短前文；
- 候选只渲染文字与正式编码，不再显示英文 annotation；
- 原生 AppKit 设置窗口包含常规设置、用户词典、规则迁移、词典更新/回滚、诊断导出和三分钟教程；
- `dist/macos/WireType.app` 的主程序和 Rust dylib 均为 `x86_64 arm64` universal；
- 当前开发 app 使用 ad-hoc 签名并通过严格验签；正式发布仍需 Developer ID、公证与 staple；包内 WTD 与主产物一致；
- 临时 HOME、禁止平台注册的事务测试已覆盖首次安装、故意注册失败后的旧版恢复、升级、显式 rollback 和默认保留个人数据的卸载；
- `package-development.sh` 会固定时间与文件顺序、拒绝 AppleDouble 元数据、解包后重新严格验签；连续两次打包一致；
- 开发包 `dist/macos/development/WireType-0.1.0-5-development-universal.zip` 的 SHA-256 为 `d5bd4c4dd98b5b877bd26fd31955188e3e6f051ba785c9ea04a4d4a997ddaed5`；
- build 5 已安装并选中，输入源 ID 为 `com.k0ngk0ng.inputmethod.WireType.Hans`；build 4 作为不可变回滚版本保留。

### Windows

- Rust TSF COM DLL 已实现 `ITfTextInputProcessorEx`、`ITfKeyEventSink`、composition、焦点、选区前短文本读取和 UTF-16 文本提交；
- 候选窗口使用原生 Win32 LISTBOX，支持光标定位、翻页/高亮、每显示器 DPI、工作区避让、主题和基础辅助功能桥接；
- 原生 `WireTypeSettings.exe` 已实现设置、教程、用户词、规则迁移和诊断导出；
- 安装脚本使用包内 `SHA256SUMS.txt`，支持损坏不可变版本修复、原子 manifest、注册失败恢复、显式 rollback、默认保留个人数据的卸载和 `-SkipCtfmon`；
- x64 与 ARM64 均已重新交叉构建；静态检查确认架构、五个 COM 导出、WTD 一致，且 DLL/EXE 不动态依赖 VCRUNTIME、MSVCP 或 UCRTBASE；
- 开发包 `dist/windows/development/WireType-0.1.0-development-windows-x64-arm64.zip` 已通过两次可重复打包和 ZIP 完整性检查，SHA-256 为 `520cf6cf44f815b94d09761e0e6c78882b7de3732037277d9958ad7c8010b5ae`；
- 原生 Windows CI 已定义 PowerShell 解析和安装/修复/失败恢复/升级/rollback/uninstall 事务测试，但尚未在 GitHub Actions 或本地 Windows 实际运行。

## 当前自动验证

- Python：35 / 35；Rust workspace：54 / 54；
- Python golden、Rust SQLite golden、Rust WTD golden、SQLite 完整性/外键和全量 Rust 编码重算通过；
- SQLite/WTD：346,310 条候选、500 次文本反查、17,388 次包含宽松形码样本的查询全部一致；另有 5,000 次合成随机查询 parity 测试；
- 固定真人评测基线已选定 30 个结构字和 30 个二至四字词，并由 SQLite 自动校验；这只完成语料准备，不等于真人评测通过；
- 高频 3,500 字工程审查清单已生成并锁定：240 个 P0、1,755 个 P1、759 个 P2、746 个 P3；全部真人状态仍为 pending；
- 100,000 次平台无关事件回放两次结果一致，状态不变量通过；
- 10,000 条用户词、2,000 次并发学习、flush、重开和查询通过；
- 两个真实 C ABI smoke 程序通过，覆盖基本输入以及词典安装、系统码推荐和安全 rollback；Rust 1.87、当前 stable 和当前 nightly 三套本机编译器均已通过；
- `cargo fmt`、workspace 严格 Clippy、Windows x64 严格 Clippy 和 Windows ARM64 check 通过；
- AddressSanitizer 本地通过核心 16 / 16、用户数据 10 / 10；
- macOS 单修饰键状态测试、universal 架构、Info.plist、rpath、严格 codesign 和安装事务测试通过；
- Windows 双架构交叉构建、PE 静态校验、包内哈希和开发 ZIP 完整性通过；
- 68 个 Cargo/构建依赖的声明许可证自动审计通过；
- CI、定时 fuzz、Miri、ASan/TSan 和多 Rust 编译器 ABI 工作流已定义，YAML 可解析，但尚未在 GitHub Actions 实际跑通；本机三编译器 ABI smoke 通过不能替代该 CI 结果；
- 2026-07-30 再次尝试本地深度检查：Miri sysroot 更新因 `index.crates.io` DNS 失败；fuzz 离线缺 `libfuzzer-sys`；TSan `-Zbuild-std` 离线缺 `rustc-demangle 0.1.28`。三项均不能记为通过。

## 仍未完成，不能被自动检查替代

### macOS 实机继续验收

- 基础预编辑、候选和上屏已经用实体键盘确认；build 5 仍需人工确认 `wtk` / `wtrp` 召回“问题”、单 Control、单 Shift、组合键不误触发以及候选只显示文字与编码；
- 验证设置、教程、用户词、规则迁移、诊断、学习持久化和损坏降级；
- 完成 Safari/Chrome、VS Code、Terminal、办公软件、密码框/Secure Input、多显示器和休眠恢复矩阵；
- 使用 Developer ID Application 完成 hardened runtime、公证、staple 和干净用户发布包验收。

### Windows 实机或 VM

- 实际运行 PowerShell 解析、安装事务、COM/TSF 注册注销和语言配置显示；
- 验证 Notepad、浏览器、Office、VS Code、Windows Terminal、WinUI、全屏/远程桌面和锁屏恢复；
- 验证候选位置、DPI、深浅色、辅助功能、设置、迁移和诊断；
- 在 x64 与 ARM64 完成干净机安装、升级、失败恢复、回滚、卸载和 Authenticode 签名验证。

### 发布门

- 项目所有者选择 WireType 根许可证；
- 完成 Make Me a Hanzi LGPL 数据分发义务、phrase-pinyin-data 上游署名边界和正式包完整许可证正文审查；
- 完成首次使用和一周后真人可解释性复测；
- 完成真实 KSPC、Beta、阻断问题清零和上一稳定版本保留。

在以上实机与发布门完成前，不得把 WireType 1.0 标记为完成或宣称双平台实机通过。
