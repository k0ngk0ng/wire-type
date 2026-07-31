# Rust 原生双平台架构

## 决策

WireType 从零开发，不基于 Rime，只支持：

- macOS；
- Windows。

共享输入核心、词典查询、候选排序和用户学习全部使用 Rust。平台层只负责把系统按键和文本服务转换成统一事件。

macOS 第一版允许使用很薄的 Swift/InputMethodKit 适配层。这样可以直接使用 Apple 官方对象模型，同时不把任何输入规则放进 Swift。Windows 平台直接由 Rust 实现 TSF 组件。

```text
                  ┌──────────────────────┐
                  │   wiretype-core      │
                  │ 状态机 / 查询 / 排序 │
                  └──────────┬───────────┘
                             │
                ┌────────────┴────────────┐
                │                         │
       macOS Swift + C ABI        Windows Rust TSF
        InputMethodKit                COM DLL
```

## 不采用 Rime 的边界

WireType 不会：

- 链接 librime；
- 使用 Rime schema 作为产品配置格式；
- 使用 Rime 的编译词典或用户词典格式；
- 通过 translator 插件运行；
- 要求用户安装 Squirrel 或 Weasel。

可以参考 Rime 已验证的工程思想：

- 输入状态、候选生成和平台 UI 分层；
- Trie、映射文件和惰性候选；
- 预编辑、选词、上屏的状态转换；
- 用户词频的时间衰减；
- macOS 与 Windows 平台中的兼容性处理。

参考思想后重新实现，不复制不必要的历史接口。如果以后直接使用 BSD 代码片段，必须单独记录来源和许可证。

## 当前仓库结构

```text
Cargo.toml
crates/
  wiretype-core/          # 与平台无关的输入状态机
  wiretype-encoder/       # 从 IDS/拼音独立重算编码并校验 SQLite
  wiretype-dictionary/    # 单字、词组、通配查询和运行时索引
  wiretype-user-data/     # 用户词频、新词和迁移
  wiretype-settings/      # 双平台同义设置 schema、迁移和原子保存
  wiretype-diagnostics/   # 不含正文的诊断包与数据完整性摘要
  wiretype-ffi/           # 稳定 C ABI，供 macOS Swift 调用
tools/
  wiretype-cli/           # 编码、查询、调试和性能基准
platforms/
  macos/                  # InputMethodKit App 与候选窗口
  windows/                # TSF COM DLL、注册和安装
  windows-settings/       # 原生 Win32 设置与用户词管理
```

crate 之间只通过公开 Rust 类型交互。平台代码不能直接访问词典内部结构。

## 共享核心

### 输入状态

每个系统输入上下文持有独立的 `EngineSession`：

```text
EngineSession
├── raw_input
├── caret
├── selected_candidate
├── current_page
├── input_mode
└── surrounding_text（平台允许时）
```

核心接收统一事件：

```text
KeyEvent
SelectCandidate
ChangePage
MoveCaret
Cancel
Commit
FocusIn / FocusOut
```

核心返回完整状态快照，而不是让平台猜测变化：

```text
EngineUpdate
├── handled
├── preedit
├── candidates
├── highlighted_index
├── commit_text
└── visibility
```

这种接口可以先在 CLI 和单元测试中验证，再接入两个操作系统。

### 查询规则

查询器必须原生实现当前的 `u` 规则：

```text
相同字母                 cost = 0
查询为 u、实际不是 u     cost = 1
其他不同                 不匹配
```

排序至少使用以下稳定元组：

```text
wildcard_cost
主码/别名 match_cost
词库层级
用户分数（个性化层）
上下文组合词证据
音首段匹配状态与基础词频
remaining_code_length
stable_id
```

这样 `yue` 中的真实 `u` 会排在把 `u` 当通配符得到的候选之前。

用户开启可选边界键后，`yh'r` 的显示预编辑保持原样，实际查询为 `yhr`，并通过 `required_initials_length = 2` 在 SQLite、WTD 和用户词进入 Top K 前过滤。关闭边界键或没有预编辑时，单引号仍是普通标点。

上下文只读取光标前短文本：核心最多保留 32 个字符、只检查最后 4 个连续汉字，并在 FocusOut 清空。macOS 使用 `NSTextInputClient`，Windows 使用 TSF `ITfRange`；客户端不允许读取时保持基础排序。上下文原文不序列化、不写日志、不进入用户数据库。

### 词典数据

`data/wiretype-v4.sqlite3` 是当前可检查、可重复生成的研究主数据；v2、v3 只保留为历史快照。研究 SQLite 不直接作为平台输入法的产品运行时。

实际性能测试显示 SQLite 单次启动查询约 2.02 秒、最大常驻内存约 237 MB，因此已经生成紧凑的 `data/wiretype-v1.wtd`。WTD 最新复测启动约 0.22 秒、最大常驻内存约 35.9 MB，查询 P95/P99 约为 0.629/0.669 ms，带上下文的完整按键 P95 约 1.299 ms。

Trie、FST、前缀物化表和当前排序码表已经比较；当前 mmap 固定记录 + 二分范围达到门槛且结构最简单。候选字符串保持拥有所有权，以统一 mmap 系统词、用户词和 C ABI。v1 不再把 Trie/FST 或借用式零拷贝列为待办，只有 profiler 或门槛回退才重开决策。详见[WTD 索引与升级决策](./runtime-index-decision.md)。

运行时只携带最终选定的编码方案，不携带全部实验方案和统计表。

### 用户数据

用户数据与只读系统词典分离，至少保存：

- 候选选择次数；
- 最近选择时间；
- 用户新增词及编码；
- 删除或降权记录；
- 数据格式版本。

第一版独立 SQLite 数据库已经实现。按键路径读取内存模型，选择结果即时生效，持久化通过后台线程和短事务完成。已经支持时间衰减、用户词、压制/恢复、JSON 导入导出、清空、损坏降级、v1→v2 迁移备份和大用户库/并发压力测试。详见[输入核心、用户数据与 C ABI v1](./engine-runtime-v1.md)。

## macOS 实现

macOS 使用 InputMethodKit：

```text
IMKServer
└── WireTypeInputController
    ├── 接收 NSEvent
    ├── 转换为 Rust KeyEvent
    ├── 设置 marked text
    ├── 上屏 commit text
    └── 显示候选窗口
```

建议做法：

- Rust 构建 `cdylib`，暴露不含 Rust 类型的 C ABI；
- Swift 只负责 `IMKInputController`、应用生命周期和 UI；
- UTF-8 字符串由明确的创建/释放函数管理；
- 第一版优先评估 `IMKCandidates`，能力不足时再实现小型 `NSPanel`；
- 安装产物是标准 `.app` 输入法包；
- 发布需要代码签名、公证和升级机制。

不建议第一版强行用 Rust 直接继承所有 Objective-C 类。那会把风险集中到运行时绑定，而不会改善输入核心。

## Windows 实现

Windows 使用 Text Services Framework，由 Rust `cdylib` 实现 COM 组件。核心接口至少包括：

- `ITfTextInputProcessorEx`；
- `ITfKeyEventSink`；
- composition 生命周期相关接口；
- candidate UI element 或自有候选窗口；
- language profile 注册和注销。

使用 `windows` crate 生成 Win32/COM 绑定。TSF 层只做：

- 获取按键和编辑上下文；
- 开始、更新、结束 composition；
- 把 Rust 核心候选展示给系统或自有窗口；
- 提交文本；
- 处理线程、焦点和应用切换。

Windows TSF 代码和双架构产物已经建立，但仍是项目最高的未验证风险；必须尽快在 Windows VM/真机验证注册、按键接管和上屏。

## 跨平台约束

- 核心不接触 Objective-C、COM、窗口句柄或平台键码；
- 平台键码先转换为统一 `KeyEvent`；
- 所有字符串边界使用 UTF-8，平台层负责 UTF-16 转换；
- 每个输入上下文独立 session，共享只读词典；
- 核心结果必须可序列化，便于日志、回放和测试；
- 候选生成不能依赖 UI 是否已经显示。

## 第一版非目标

- Linux、Android、iOS 和 Web；
- 云同步；
- 完整整句语言模型；
- 手写、语音或触摸键盘；
- 与 Rime 配置或词典兼容；
- 一开始就追求完全无平台胶水的“纯 Rust UI”。

## 实施顺序

### M0：Rust 编码、查询 CLI（已完成第一版）

- 建立 Cargo workspace；
- 从 v4 SQLite 读取单字、读音别名、词级读音、词组码、简繁分类和词库层级；
- 从原始 IDS、拼音和部件归一独立重算单字与词组编码；
- 用固定 golden corpus 验证 Rust 编码结果与 Python 参考实现一致；
- 实现普通前缀和 `u` 通配查询；
- 输出候选、成本、频率和命中码；
- 建立延迟及候选膨胀基准。

### M1：共享输入状态机（已完成第一版）

- 实现 `EngineSession`；
- 支持输入、退格、清空、选词、翻页和上屏；
- 支持中间编辑、焦点、标点、中英文模式和可选边界键；
- 用 100,000 次确定性事件回放测试状态不变量；
- 定义稳定的 C ABI。

### M2：macOS MVP（代码、universal 开发签名和安装事务已完成；真实输入未验证）

- InputMethodKit 外壳；
- 预编辑、候选、选词和上屏；
- 中英文切换；
- 原生设置、教程和用户词管理；
- universal 本地构建与 Apple Development 严格验签；
- 不注册输入源的临时 HOME 安装、故意失败恢复、升级、显式回滚和卸载事务；
- 实体键盘、应用矩阵、Developer ID 和公证仍待完成。

### M3：Windows MVP（代码与交叉构建已完成，Windows 实机未开始）

- TSF 注册、composition、按键接管和 UTF-16 提交代码；
- 原生候选窗口、设置和用户词管理程序；
- x64/ARM64 安装、卸载、失败恢复和回滚脚本；
- Windows PowerShell、TSF 注册和常用应用兼容测试仍待实机完成。

### M4：学习、设置与发布（学习、设置和开发更新链路已完成第一版，正式发布未完成）

- 用户词频、新词、压制/恢复和导入导出已完成；
- 紧凑 mmap 运行时索引、内容寻址安装和回滚已完成；
- 用户数据 v1→v2 迁移备份和损坏降级已完成；
- 双平台用户词交互迁移、词典维护和隐私保护诊断已完成代码；
- macOS 公证、Windows 签名、平台实机更新验证和正式发布仍未完成。

## 第一阶段验收标准

- 同一组事件在 CLI、macOS 和 Windows 得到一致候选顺序；
- 字面 `u` 成本 0，通配展开成本 1；
- 单字和词组都支持渐进前缀输入；
- 常规查询 P95 小于 5 ms，P99 小于 15 ms；
- 平台失去焦点时不会遗留 composition；
- 用户数据损坏时仍可使用只读系统词典启动。

其中查询、`u`、渐进前缀、性能、事件回放和用户数据降级已经通过自动测试；“CLI、macOS、Windows 三端一致”和平台焦点/composition 行为仍必须分别在 macOS 实体键盘与 Windows VM/真机验证。
