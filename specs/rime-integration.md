# Rime 集成架构评估（已否决）

> **状态：已否决作为实现基础。** 2026-07-30 决定改为 Rust 原生实现，只把 Rime 当作可阅读的参考项目。当前方案见 [Rust 原生双平台架构](./rust-native-architecture.md)。本文保留为调研记录。

后续曾用两份本地 Rime Ice 词表对 499 个“人工短语片段传播”结果做独立读音核对，但没有批量导入词典，也没有增加运行、构建或数据格式依赖；结果见[人工短语片段审计](../reports/manual-segment-audit-v1.md)。

## 原结论（已废弃）

本次调研曾建议采用 **“自研输入核心 + Rime 宿主”**。该建议现已废弃，WireType 不会在运行时、构建时或数据格式上依赖 Rime。

```text
WireType Core
├── 编码规则
├── 单字与词组索引
├── u 的字面/通配双重匹配
├── 候选排序
└── 用户学习
        ↓
rime-wiretype translator
        ↓
librime
        ↓
Squirrel / Weasel / Linux 前端
```

这能把 WireType 的核心规则保持独立，同时复用 Rime 已解决的系统输入法接入、预编辑、候选窗口、分页选择、标点、中英文模式、上屏和 OpenCC 等通用能力。

## 方案选择

| 方案 | 判断 | 用途 |
| --- | --- | --- |
| Rime YAML + `table_translator` | 只能部分承载 | 快速验证普通精确码和前缀输入 |
| 自定义 translator + WireType Core | **推荐** | 正式实现 `u`、词组规则和自定义排序 |
| fork librime | 不推荐 | 会把升级、构建和内部数据结构包袱带入项目 |
| 整套输入法从零开发 | 暂不推荐 | 系统前端和兼容性成本远高于编码算法本身 |

## 为什么可以使用 Rime

Rime 的引擎由 processors、segmentors、translators 和 filters 组成。自定义 translator 只需接收当前输入段并产生候选，因此 WireType 不需要修改 Rime 的核心查询器。

Rime 前端通过 C API 获取以下统一状态：

- 原始输入和光标；
- 预编辑文本；
- 候选、注释和分页信息；
- 待上屏文本；
- 中英文模式及其他选项。

因此 Squirrel、Weasel 等前端不需要理解 WireType 的编码规则。

## 为什么不能只用现成码表

Rime 的普通表查询适合精确匹配和字面前缀。WireType 的 `u` 则需要逐位置解释：

```text
查询字母与词典码相同：成本 0
查询字母为 u、词典码不是 u：通配成本 1
其他不同：不匹配
```

静态生成所有 `u` 别名，最坏会随码长接近 `2^n` 增长；把每个 `u` 运行时展开为字母，则会接近 `26^k`。词组增长后，这两种方法都不适合作为正式实现。

自定义查询器应直接在 Trie 或候选集合中分支，并按以下顺序排序：

1. 字面匹配优先于通配展开；
2. 完整匹配优先于较长码的前缀补全；
3. 用户使用分和基础词频；
4. 剩余码长及稳定的最终排序键。

## 数据和索引选择

第一版 translator 可以只读访问 `data/wiretype-v2.sqlite3`：

- 单字规模较小，按位通配即使有限扫描也可接受；
- 普通前缀可以使用 `(scheme, code)` 索引；
- SQLite 继续作为可检查、可重复生成的研究主数据。

词组扩展到几十万条后，再根据实测延迟决定是否生成紧凑 Trie。可以参考 Rime 的 Prism/Darts 双数组 Trie 和映射文件，但不应让 WireType Core 依赖 Rime 私有对象模型。

## 用户学习

Rime 自带用户词典与 `Phrase`、`Memory`、Prism 和内部词典格式绑定较深。第一版不建议直接复用。

WireType 应自行保存：

- 候选选择次数；
- 最近使用时间；
- 用户新增词；
- 可选的前文关联分数。

translator 在生成候选时合并这些分数，Rime 继续负责候选选择和上屏流程。

## 构建、平台和许可证风险

- librime 使用 BSD-3-Clause，适合作为通用引擎依赖。
- Squirrel 使用 GPLv3；如果修改并分发 Squirrel，需要按 GPLv3 处理。
- translator 插件依赖 librime 的 C++ 头文件，应固定一个 librime 版本并随版本重新构建，不跟随 master 自动漂移。
- macOS/Linux 可加载外部动态插件；Windows 的外部插件加载支持不完整，可能需要把 WireType 插件合并进自定义 librime 构建。
- Squirrel 打包外部 dylib 时还需要处理复制、签名和发布流程。

## 原实施顺序（不执行）

1. 从当前 SQLite 导出普通 Rime 表，先验证真实输入手感，不实现 `u`。
2. 建立独立的 `wiretype-core` 查询接口和测试，SQLite 作为第一版索引。
3. 编写 `rime-wiretype` translator 适配层，实现字面 `u` 成本 0、通配成本 1。
4. 给 jieba 多字词生成 WireType 词组码，测量候选膨胀和 Top K。
5. 只有性能数据证明 SQLite 不足时，才生成紧凑 Trie 或评估复用 Prism/Darts。

## 原重新评估条件（已被新决策取代）

出现以下情况时，才重新考虑替换 Rime：

- WireType 需要 Rime 无法表达的按键状态机或候选交互；
- translator 必须频繁修改 librime 核心才能工作；
- 产品许可证不能接受所选前端的许可证；
- 目标平台不受现有 Rime 前端支持。

以上是当时支持 Rime 宿主方案的判断。当前决策已经反转：WireType 从零实现 Rust 核心和原生平台层，Rime 只作为参考资料。
