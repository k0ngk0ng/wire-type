# WireType 许可证与署名审计

状态：**代码依赖自动清单已通过；词典数据与项目自身许可证仍有发布阻断项。本文不是法律意见。**

## 代码依赖

`make license-audit` 从锁定的 Cargo metadata 生成：

- `reports/licenses/dependencies.json`；
- `reports/licenses/dependencies.md`。

当前 68 个 Cargo/构建依赖均声明 MIT、Apache-2.0、BSD、ISC、Zlib、Unlicense、Unicode 或 NCSA 等许可组合，自动策略未发现缺失许可证或强 copyleft 代码依赖。

该自动检查只核对声明字段，正式发布仍需随包生成完整 notice/license 文本，并确认打包工具实际带入的原生代码，例如 bundled SQLite。

## 数据来源

| 数据 | 当前用途 | 声明许可证 | 发布状态 |
| --- | --- | --- | --- |
| jieba `dict.txt` | 词条、词频、词性 | MIT | 产品候选；需保留 MIT notice |
| OpenCC 单字表 | 简繁关系 | Apache-2.0 | 产品候选；需附许可证与 notices |
| phrase-pinyin-data | 词级读音 | MIT，项目说明还引用上游来源 | 最终传递性署名审查未完成 |
| Make Me a Hanzi | 单字拼音、IDS、部件 | LGPL-3.0-or-later | 必须完成衍生数据分发义务与法律审查 |
| WireType 人工 TSV | 读音修订、拆分别名 | WireType 项目自有 | 等待项目总许可证确定 |

数据库 metadata 已保存每个固定来源的提交、SHA-256、许可证、`distribution_class` 和分发说明。

## 当前阻断项

1. 仓库根目录尚未声明 WireType 自身采用哪种许可证；该选择属于项目所有者，不能由实现代码代替决定。
2. Make Me a Hanzi 的 LGPL 数据如何随 WTD/SQLite/Excel 分发，需要确定 notice、对应源数据和修改/重建能力是否满足义务。
3. phrase-pinyin-data 文档提到的上游来源需要逐项确认署名和再分发边界。
4. 正式安装包尚未附完整第三方许可证正文。

在这些项目完成前，可以发布内部开发包，但不能把数据许可证审计标记为完成，也不能对外发布 WireType 1.0。

已知来源、固定提交和哈希见 [data/SOURCES.md](../data/SOURCES.md)，面向用户的简要 notice 见 [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md)。
