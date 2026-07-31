# WireType 生产词典格式 v1

状态：**格式、mmap 查询、完整性校验、内容寻址安装、回滚和 v1 兼容策略已实现；Windows 实机升级与发布验证仍待完成。**

研究主数据仍是 data/wiretype-v4.sqlite3。产品运行时使用 data/wiretype-v1.wtd，避免在输入法启动时装载研究数据库、实验表和 SQLite 索引。

## 1. 已实现的格式

运行时文件包含：

- 固定魔数 WTYPEIDX；
- 格式版本、来源 schema 版本和编码规则版本；
- 固定宽度候选记录；
- 去重 UTF-8 字符串表；
- 按文本排序的反向查询索引；
- u、uu、uuu、uuuu 的预计算候选排序；
- 候选数量、各段偏移、文件长度；
- 对 header 之后全部负载计算的 SHA-256 完整性校验。

每条候选保留：文本、正式码、音首长度、单字或词组类型、基础频率、词库层级、简繁类别、来源、主码标记、别名成本、稳定 ID 和编码解释。

运行时打开文件时会验证：

- 魔数、格式版本、header 和记录尺寸；
- 文件声明长度与实际长度；
- SHA-256 负载校验；
- 各数据段边界；
- 索引下标、排序顺序和 UTF-8；
- 候选码只包含小写 ASCII 字母。
- 格式和编码规则过旧、过新会给出不同错误；当前支持区间均为 `[1, 1]`。

损坏文件会返回错误，不会继续提供候选，也不会修改独立的用户数据库。

## 2. 当前生产产物

| 项目 | 当前值 |
| --- | ---: |
| 文件 | data/wiretype-v1.wtd |
| 格式版本 | 1 |
| 来源 SQLite schema | 4 |
| 候选记录 | 346,310 |
| 文件大小 | 33,486,487 字节 |
| 负载 SHA-256 | a530aa79dfea208d86a72a1e76d560553b0e7a03c734d573c1e490a93d87bfdb |
| 整文件 SHA-256 | 9e8997b17bc61f504110a30a2097857512c1a632246049d817f45e62642b1d8b |

负载 SHA-256 是写入文件 header 的运行时校验值；整文件 SHA-256 包含 header 中的校验字段。两者用途不同，发布说明不得混写。

## 3. 正确性验证

当前验证结果：

- SQLite 与 WTD 的 346,310 条候选逐字段一致；
- 以 5,000 个确定性样本进行验证，其中 4,981 个文本完成反向查询；
- 从这些样本生成 125,676 个普通前缀、通配、过滤和非法查询，结果一致；
- Python golden、Rust SQLite 查询和 Rust WTD 查询一致；
- 单元测试会篡改文件负载并确认加载被拒绝；
- 编译时先写临时文件，再原子替换目标文件。
- 5,000 组确定性随机合法/非法查询在研究索引和 mmap WTD 上结果一致；
- `required_initials_length` 的边界键过滤在研究索引和 WTD 上一致。

常用命令：

    wiretype compile --output data/wiretype-v1.wtd
    wiretype --database data/wiretype-v1.wtd validate
    wiretype parity-check --runtime data/wiretype-v1.wtd --samples 5000
    wiretype --database data/wiretype-v1.wtd golden-check

## 4. 当前性能

本机环境为 macOS arm64、Rust 1.87.0、release 构建。

| 项目 | SQLite v4 | WTD v1 |
| --- | ---: | ---: |
| 单次进程启动并查询 | 约 2.02 秒 | 约 0.22 秒 |
| 最大常驻内存 | 约 237 MB | 约 35.9 MB |
| 查询 P50 | — | 约 0.033 ms |
| 查询 P95 | — | 约 0.629 ms |
| 查询 P99 | — | 约 0.669 ms |
| 带上下文排序的按键 P95 | — | 约 1.299 ms |

查询样本包含普通前缀以及 u、uu、uuu、uuuu，共 10,500 次；上下文样本使用真实 WTD 组合词证据，共 4,800 次按键。两者均达到当前核心门槛。

## 5. 安装、后台替换和回滚

`DictionaryStore` 已实现：

- 以整文件 SHA-256 命名不可变 WTD；
- staging、fsync、重新打开校验后发布；
- `current.json` 和 `current.backup.json`；
- 当前与 previous 版本；
- 后台线程安装；
- 当前损坏时尝试 previous，再回退包内词典；
- 显式 rollback；
- manifest 文件名安全检查，拒绝路径穿越。

Windows 注册流程已经使用该仓库。macOS 设置页也已接入独立的词典安装和 rollback 操作；app 首次启动仍可使用 bundle 内词典作为安全后备。

## 6. 索引与兼容决策

Trie、FST、前缀物化表和当前排序码表已经完成比较。现有 mmap + 固定记录 + 二分前缀范围在延迟、内存和文件大小上均有明显余量；拥有所有权的候选结果还能统一系统词、用户词、上下文排序和 C ABI。WireType 1.0 因此不引入新索引，也不把借用生命周期扩散到整个引擎。详细数据和重新评估触发条件见[WTD 索引与升级决策](./runtime-index-decision.md)。

v1 之前没有发布过生产 WTD，所以不存在可转换的 v0 文件。1.0 通过完整新文件安装、原子 manifest 切换和 previous rollback 升级，不原地改写。未来 v2 发布前必须增加 v1 只读解码器和确定性的 v1→v2 单步转换器，至少保留一个产品大版本。

## 7. 尚未完成

- 已有 1 GiB 文件上限、结构校验、随机查询以及 `runtime_header`/`runtime_file` 两个 fuzz target；定时工作流已定义，2026-07-30 再次确认在线解析受 crates.io DNS 阻塞、离线环境缺 `libfuzzer-sys`，持续 campaign 尚不能记为通过；
- Windows 词典升级与回滚代码尚未实机验证；
- 数据能否随产品分发仍取决于最终许可证和署名审计。

这些项目未完成前，可以把 WTD v1 称为生产运行时词典初版，但不能据此宣称 WireType 1.0 发布链路完成。
