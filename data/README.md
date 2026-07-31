# WireType 数据库

生成命令：

```bash
make database
```

生成的数据库、运行时词典和 Excel 不提交到 Git。当前数据库路径为 `data/wiretype-v4.sqlite3`。

## 快速查看

```bash
sqlite3 -header -column data/wiretype-v4.sqlite3 \
  "SELECT * FROM character_codebook WHERE character = '明';"
```

查看最大重码组：

```bash
sqlite3 -header -column data/wiretype-v4.sqlite3 \
  "SELECT code, group_size, characters_json
   FROM collision_groups
   WHERE scope = 'frequency-known'
     AND scheme = 'pinyin-fallback-full'
   ORDER BY group_size DESC, total_weight DESC
   LIMIT 20;"
```

比较编码方案：

```bash
sqlite3 -header -column data/wiretype-v4.sqlite3 \
  "SELECT scope, scheme,
          ROUND(unique_entry_rate * 100, 1) AS unique_percent,
          ROUND(weighted_top5_at_3 * 100, 1) AS top5_at_3_percent
   FROM scheme_stats
   ORDER BY scope, scheme;"
```

## 主要表

| 表或视图 | 内容 |
| --- | --- |
| `characters` | 9,565 个汉字及原始属性 |
| `character_pronunciations` | 单字主读音、常用/低频别名和词级证据 |
| `character_code_variants` | 主码、读音别名码和少量拆分别名码 |
| `jieba_lexicon` | jieba 中全部纯中文单字和词组及其原始词频 |
| `jieba_phrases` | 只包含多字词组的便捷视图 |
| `phrase_pronunciations` / `phrase_codes` | 人工完整词、外部词级拼音、保守片段传播和逐字后备生成的正式词码 |
| `script_variants` / `lexicon_scripts` | 简繁映射与词条字形分类 |
| `encoding_failures` | 无法编码的字词及明确原因 |
| `schemes` | 23 个编码变体 |
| `codes` | 汉字与编码，一共约 22 万行 |
| `character_codebook` | 主要编码的横向查看视图 |
| `scopes` | 全量、有频率、前 3,500、前 500 |
| `scheme_stats` | 各范围的重码和前缀候选指标 |
| `collision_groups` | 主要方案的具体重码组 |
| `metadata` | 数据版本、校验和与许可证信息 |

这是研究数据库，包含 LGPL 数据的衍生内容。分发或用于产品前，请阅读并遵守 [SOURCES.md](./SOURCES.md) 中的数据许可证说明。

## 导出 Excel

```bash
make excel
```

生成的 `reports/wiretype-codebook.xlsx` 来自 v4 数据库，可以直接筛选和排序全部汉字编码、编码变体、简繁映射及 jieba 中文词条。汉字页的“单字独立词频”不会累加包含该字的词组频率。

固定真人评测基线位于 [human-evaluation-v1.tsv](./human-evaluation-v1.tsv)，可用 `make human-evaluation-check` 确认 30 字、30 词及其别名和解释仍匹配当前数据库。

运行 `make character-audit` 会在 `reports/character-audit-v1/` 生成高频 3,500 字逐项工程清单和审查报告。该清单不会把自动启发式结果冒充真人自然拆分结论。
