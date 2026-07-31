# WireType SQLite v4 数据规格

状态：**第一版已生成并通过完整性检查**。

v4 在 v3 的词级拼音、词组编码和词库分层基础上，补齐 1.0 数据门中尚缺的人工读音优先级、单字多音、简繁关系、拆分别名和失败原因。

当前重建版还把正式词码版本统一为 `wiretype-v1`，并扩大专名识别：`nr/nrt/nrfg` 人名全部进入专名层；`ns/nt/nz` 只有在不满足核心词频和长度条件时进入专名层，因此“中国”等高频常用地名仍保留在核心层。

默认产物：

```text
data/wiretype-v4.sqlite3
reports/all-characters-v4/
reports/phrase-analysis-v4/
reports/wildcard-analysis-v1/
reports/wiretype-codebook.xlsx
tests/golden/wiretype-v1.json
```

## 1. 读音优先级

词组读音固定为：

```text
人工修订 priority 0
> phrase-pinyin-data priority 10
> 唯一且会改变音首的人工短语片段 priority 15
> 单字主读音后备 priority 20
```

`phrase_pronunciations` 新增 `source_priority` 和 `note`；`phrase_codes` 新增 `match_cost`。当前人工表覆盖 102 个词语、103 条读音，“朝阳”同时保存 `zy` 主码和 `cy` 别名码。

完整词人工修订和完整词外部读音始终优先。只有读音唯一、并且相对逐字主读音确实会改变音首的人工短语，才允许传播到更长复合词；多读音的“朝阳”不会传播。当前共有 499 个复合词使用该后备，`长江大桥` 因此得到 `cjdq`。边界误分与独立读音对照见[人工短语片段审计](../reports/manual-segment-audit-v1.md)。

## 2. 单字多音

新增 `character_pronunciations`：

- 主读音来自 Make Me a Hanzi；
- 其他读音从固定词级拼音中按字位反推；
- 保存词频证据及证据占比；
- 证据频率 ≥ 300 且占比 ≥ 0.5% 时默认启用；
- 低频读音保留，但默认关闭，匹配成本为 3；
- 常用别名成本为 1，主读音成本为 0。

当前共 9,864 条单字读音记录，默认启用 88 条别名，其中 45 条会改变音首。

## 3. 单字编码变体

新增 `character_code_variants`：

- `primary`：9,564 个可编码字的正式主码；
- `pronunciation-alias`：由单字读音别名产生；
- `decomposition-alias`：少量人工审查过的合理拆分别名；
- 每条保存来源、部件、解释、默认状态和匹配成本。

第一版人工拆分别名有 6 条，例如：

```text
想 xmmx   木、目、心
照 zrdkh  日、刀、口、火
赢 ywkybf 亡、口、月、贝、凡
```

## 4. 简繁关系

新增：

- `script_variants`：OpenCC 1.4.1 的单字双向映射；
- `characters.script_class`；
- `lexicon_scripts`。

汉字类别：`common`、`simplified`、`traditional`、`ambiguous`、`compatibility`、`component`。

词条类别：`common`、`simplified`、`traditional`、`mixed`、`ambiguous`。

默认简体模式不展示纯繁体或混合词；繁体模式反向过滤；`all` 模式保留全部。

## 5. 失败记录

新增 `encoding_failures`，不再只报告一个总数：

- 1 个汉字缺少主拼音；
- 701 个词组包含无法生成读音的字；
- 每条保存原因和具体缺失字符。

## 6. 可解释部件

`component_normalizations` 新增：

- 数据来源；
- 高频示例字；
- 原有名称、归一汉字、编码和说明。

当前为 19 项。第 19 项是 `⺮→竹(z)`：它不改变既有编码，只把原本来自上游部件拼音的 `z` 明确固化到可追溯归一表。归一表仍保持小而透明，避免发展成需要背诵的键根表。

## 7. 当前数量

| 项目 | 数量 |
| --- | ---: |
| 汉字 | 9,565 |
| 可编码汉字 | 9,564 |
| jieba 中文词条 | 348,974 |
| 多字词 | 337,394 |
| 词组读音/编码记录 | 336,695 |
| `core` | 97,139 |
| `extended` | 141,328 |
| `proper-name` | 98,927 |
| `single` | 11,580 |
| 人工读音词 | 102 |
| 人工读音记录 | 103 |
| 人工片段修正复合词 | 499 |
| 单字读音记录 | 9,864 |
| 默认单字读音别名 | 88 |
| 单字编码变体 | 9,752 |
| 简繁映射 | 6,824 |
| 部件归一 | 19 |
| 未编码记录 | 702 |

## 8. 验收

- `PRAGMA user_version = 4`；
- `PRAGMA integrity_check = ok`；
- 外键检查为空；
- 多音词回归全部正确；
- SQLite、报告、Excel 和 golden corpus 可重复生成；
- `phrase_codes.scheme_version = wiretype-v1`，golden 文件头也使用同一标识；
- 当前 35 项 Python 自动测试全部通过；
- 高频 3,500 字工程清单由 `make character-audit` 生成；真人自然拆分状态仍为 pending；
- 固定 30 字 + 30 词真人评测语料逐项匹配 SQLite；这不替代真实参与者测试；
- SQLite SHA-256 为 `22a9b7f56921681dba536fa79efb8f29142fd5c3ecb905a329e6b9049f3d60c2`；
- Excel 固定文档创建时间后连续两次导出字节一致，SHA-256 为 `74a6c9bb501ca8b1448f12a4e2b9cfd167abde9f8f55bc628a2423ff46bef568`。

量化结果见[实验 005](./experiment-005.md)，`u` 行为见[实验 006](./experiment-006.md)。
