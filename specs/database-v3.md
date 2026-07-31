# WireType SQLite v3 数据规格

状态：**第一版 schema、全量数据库和 Excel 已生成并通过完整性检查**。

目标：让研究数据库不再只有单字实验码，而是能够直接表达词级读音、词组正式码、词库层级和可解释部件归一。

## 1. 版本边界

- v2：保存全量单字编码和原始 jieba 词典；
- v3：新增词级拼音、词组编码、词库层级、部件归一和 v1 可解释后备码；
- v2 文件保留，不原地迁移；
- v3 通过完整重建生成，`PRAGMA user_version = 3`。

默认产物：

```text
data/wiretype-v3.sqlite3
reports/all-characters-v3/
reports/wiretype-codebook.xlsx（当时的文件名；当前路径已更新为 v4 内容）
```

v3 SQLite 和报告仍作为历史快照保留；v3 Excel 没有另存独立文件。当前 `reports/wiretype-codebook.xlsx` 必须按 v4 解读，不能把它当作仍然冻结的 v3 工作簿。

## 2. 新增数据表

### `phrase_pronunciations`

| 字段 | 含义 |
| --- | --- |
| `word` | jieba 词条 |
| `pronunciation_index` | 同一写法的读音序号 |
| `syllables_json` | 与汉字逐字对齐的完整拼音音节 |
| `initials` | 由词级音节生成的音首 |
| `source` | `phrase-pinyin-data` 或 `character-fallback` |
| `is_primary` | 是否主读音 |

约束：音节数必须等于词语字数；相同词语和相同读音不得重复。

### `phrase_codes`

| 字段 | 含义 |
| --- | --- |
| `word` / `pronunciation_index` | 对应词级读音 |
| `code` | 完整 WireType 词码 |
| `initials` | 词级音首段 |
| `shape_suffix` | 各字可解释形码的轮流后缀 |
| `scheme_version` | 当前为 `wiretype-v1-draft` |
| `is_primary` | 主码或读音别名码 |

生成规则：

```text
code = 词级 initials + RoundRobin(每个字的 readable shape suffix)
```

### `lexicon_tiers`

第一版分层：

```text
single       单字词条
core         2～4 字、频率 ≥ 5，且不是 nr 人名
proper-name  jieba 词性 nr
extended     低频词或 5 字以上词
```

层级只影响候选参与和排序，不删除原始词条。

### `component_normalizations`

保存：

- 原始部件；
- 归一汉字；
- 公开名称；
- 输入码；
- 说明。

这是一张小型、透明的变体表，不是五笔式键根表。

## 3. 新增编码方案

`readable-fallback-full`：

1. 使用渐进部件流；
2. 常见变体先归一；
3. 跳过无法命名的部件；
4. 如果没有任何可用形码，回退完整拼音；
5. `v` 只允许作为拼音 `ü` 的键盘写法。

`character_codebook` 新增 `readable_fallback_code`。

## 4. 新增视图

`phrase_codebook` 直接展示：

```text
词语
原始频率和排名
词性和字数
词库层级
词级音节
词级音首
读音来源
完整词码
形码后缀
规则版本
```

它是 Excel、Rust 词典编译器和人工抽查的主要输入。

## 5. 读音优先级

```text
人工修订（后续加入）
> phrase-pinyin-data
> character-fallback
```

没有词级来源时必须明确保存 `character-fallback`。后续加入更好的来源时，可以按优先级重新生成，而不静默覆盖历史含义。

## 6. Excel v3

“汉字编码”增加：

- `v1 可解释后备码`。

“jieba词典”增加：

- 词库层级；
- 词级拼音；
- 词级音首；
- WireType v1 草案码；
- 形码后缀；
- 读音来源。

单字独立词频和词组原始词频仍保持各自语义，不互相累加。

## 7. 全量生成验收

- `PRAGMA integrity_check` 返回 `ok`；
- 外键检查为空；
- 核心词编码覆盖率不低于 `99.99%`；
- 多音词回归样本全部正确；
- 词组主码、别名码和来源可查询；
- Excel 行数与 SQLite 一致；
- 数据库和 Excel 都能重复生成；
- 当前测试套件全部通过。

当前结果见 [实验 004](./experiment-004.md)。核心词编码覆盖率为 `99.99594%`，SQLite 完整性和外键检查通过。

## 8. v3 边界与后续 schema

v3 已实现词级读音、词组编码、词库层级、部件归一和可解释后备码。以下内容在路线图中已经提出，但**尚未进入当前 v3 schema**：

- 人工词级读音修订表及其最高优先级覆盖；
- `character_code_variants`：单字主拆分与少量合理拆分别名；
- `script_variants`：简体、繁体、兼容字、部件字和异体关系；
- 更完整的单字多音来源与排序成本。

这些缺项不能被当前 `user_version = 3` 或“完整性检查通过”误解为已经完成。它们完成后应提升 schema 或数据版本，并重新生成 SQLite、Excel、报告和 golden corpus。
