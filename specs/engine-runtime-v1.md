# WireType 输入核心、用户数据与 C ABI v1

状态：**核心功能、设置、迁移、诊断和压力测试已实现；AddressSanitizer 已通过，平台异常矩阵、Miri 与 ThreadSanitizer 仍待完整执行。**

## 1. EngineSession

每个系统输入上下文拥有独立 `EngineSession`，共享只读系统词典和线程安全的用户数据服务。核心不接触 InputMethodKit、COM、窗口句柄或平台键码。

状态包括原始输入、ASCII 字节光标、候选、高亮、页码、中英文模式、标点模式、简繁与词库开关、焦点、周边文本和中文引号开合状态。

已实现事件：

- 字母、Boundary、退格、Delete、左右、Home、End；
- 上下选择、PageUp/PageDown、数字选择；
- Space 选择、Enter 提交原码、Escape/Cancel；
- FocusIn/FocusOut、SetInputMode/ToggleInputMode；
- SetSettings、SetSurroundingText、直接选候选和相对翻页。

每次返回完整 `EngineUpdate`，平台层不推测状态变化。

周边文本只保留光标前最多 32 个 Unicode 字符，不进入 session 序列化、日志或用户库，FocusOut 立即清除。候选上下文分数来自词典中真实存在的“前文后缀 + 候选”组合词；最多使用 4 个连续汉字后缀。排序保持以下硬边界：通配成本、主码/别名、词库层级、用户学习分数均优先于上下文，然后才回到基础词频顺序。macOS 会在新 composition 前通过 `NSTextInputClient` 读取短前文，Windows 会在 TSF edit session 中读取选区前文本；安全字段或客户端拒绝读取时直接退回无外部上下文。

## 2. 可选边界键

边界键默认关闭，由产品设置控制平台是否把普通单引号映射为 `Key::Boundary`。

启用后的语义：

```text
yh'r
显示预编辑：yh'r
实际查询：  yhr
候选约束：  initials_length = 2
```

规则：

- 只允许一个边界；再次按键会把边界移动到当前光标；
- 边界前至少有一个字母；
- 删除边界后恢复混合词长查询；
- 学习记录和 Enter 原码会移除 `'`；
- 关闭设置或无预编辑时，`'` 仍走普通中文/ASCII 标点逻辑；
- 边界只是可选消歧工具，原编码和不使用边界的输入保持不变。

查询层通过 `QueryOptions.required_initials_length` 在 SQLite、WTD 和用户词合并前过滤，避免先截 Top K 再过滤造成漏候选。

## 3. 用户数据

用户数据使用独立 SQLite，当前 schema 与导出格式均为 v2。

已实现：

- 选择次数、最近使用时间和时间衰减；
- 用户词新增、更新、删除；
- 系统候选压制和恢复；
- JSON 导出、导入、仅清空学习、清空全部；
- 内存即时生效，后台线程短写入，`flush` 屏障；
- SQLite 写锁超过 2 秒时保留待写事件并异步重试，不阻塞输入线程；
- `SQLITE_FULL` 或其他永久写失败会返回 warning，内存模型仍可继续查询和导出；
- v1 → v2 迁移，迁移前创建 SQLite 备份；
- 数据库损坏时保留原文件并降级为禁用学习；
- 10,000 条用户词事务导入、2,000 次多线程学习、持久化重开压力测试。

macOS 存储位置：

```text
~/Library/Application Support/WireType/user.sqlite3
```

Windows 存储位置：

```text
%LOCALAPPDATA%\WireType\user-v1.sqlite3
```

Windows 文件名仍为 `user-v1.sqlite3`，内部 SQLite schema 已为 v2；后续如改名必须提供迁移，不能静默丢失旧数据。

## 4. 产品设置

`wiretype-settings` 的 schema v1 已实现：

- 每页与最大候选数；
- 简体/繁体/全部；
- 扩展词、专名、学习和标点；
- PageUp/PageDown、减号等号、方括号三组翻页键；
- 轻按一次 `Control`（默认）、轻按一次 `Shift` 或关闭内部切换；组合键不会触发切换；
- 系统/亮色/暗色候选主题；
- 编码提示、可选边界键、教程完成状态；旧 `control-backquote` 配置会迁移为轻按 `Control`。

保存使用临时文件、fsync、原子替换和上一份备份；旧 engine-only JSON 会迁移，未来 schema 会被安全拒绝，损坏文件降级默认值并返回 warning。

## 5. 稳定 C ABI

公开头文件位于 `crates/wiretype-ffi/include/wiretype.h`。ABI 使用 opaque engine/session 指针和显式 `WireTypeBuffer` 所有权。

已覆盖：

- ABI 版本、engine/session 创建释放；
- JSON `EngineEvent`、`EngineUpdate` 和 snapshot；
- 用户数据 warning、导入导出、CRUD、压制/恢复、清空学习、清空全部、flush；
- 设置加载、保存、重置；
- 当前系统词典的推荐码查询，供旧规则用户词交互迁移；
- WTD 内容寻址安装、活动路径解析、安全 rollback 和错误返回；
- 用户主动生成的隐私保护诊断 JSON；
- 空指针、UTF-8、JSON、panic 和错误 buffer 处理。

两个真实 C 程序已动态链接 macOS dylib：基础 smoke 覆盖打开 WTD、输入事件、读取中文候选和释放对象；扩展 smoke 覆盖词典安装、系统码推荐和无上一版本时的安全 rollback 错误。

## 6. 自动验证

- 100,000 事件确定性回放覆盖编辑、候选、边界、焦点、模式和标点，并检查状态不变量；
- 相同事件序列两次摘要一致；
- 边界键由核心、WTD 和用户词三层测试覆盖；
- 大用户词库和并发学习压力通过；
- 候选窗口被平台强制关闭、`SQLITE_FULL`、超过 busy timeout 的长期锁、后台空闲恢复、数据库损坏和迁移备份均有自动测试；
- 10,000 次 FocusOut/FocusIn 专项循环后无残留 composition 或跨上下文文本；
- Rust workspace 当前共 48 项测试通过，其中核心 16、用户数据 10、FFI 6、诊断 2、词典 8、设置 3、编码器 3；
- AddressSanitizer 本地通过核心 16 / 16 和用户数据 10 / 10；
- Rust 1.87、当前 stable 和当前 nightly 均已在本机通过基础/扩展 C ABI smoke；CI 也已定义 Miri、AddressSanitizer、ThreadSanitizer 和三编译器 C ABI 矩阵，但尚未在 GitHub Actions 实际跑通。

## 7. 尚未完成

- ThreadSanitizer 与 Miri 仍需在可下载依赖的环境实际跑完；本地三编译器 ABI smoke 已通过，但 GitHub Actions 矩阵仍未运行；Miri sysroot、TSan `-Zbuild-std` 分别被 crates.io DNS 和缺失的 `rustc-demangle 0.1.28` 阻塞；
- 真实系统睡眠/唤醒仍需在 macOS 和 Windows 应用矩阵执行；核心的空闲 writer 与 10,000 次焦点恢复已自动通过；
- Windows 的 UTF-8/UTF-16 实现已编译，但必须在真实 TSF 编辑上下文验证 emoji、扩展平面字符和复杂选区；
- 用户词交互迁移已实现，但仍需在两个平台真实设置窗口验证；系统不会静默批量改码。
