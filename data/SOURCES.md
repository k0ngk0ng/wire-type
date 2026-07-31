# 实验数据来源

原始数据不提交到仓库。实验脚本按固定提交下载到 `.cache/wiretype/`，并校验 SHA-256。

## jieba 单字频率

- 项目：https://github.com/fxsjy/jieba
- 文件：`jieba/dict.txt`
- 提交：`67fa2e36e72f69d9134b8a1037b83fbb070b9775`
- SHA-256：`7197c3211ddd98962b036cdf40324d1ea2bfaa12bd028e68faa70111a88e12a8`
- 许可证：MIT（项目根目录 `LICENSE`）

数据库保留词典中的全部纯中文单字和词组。单字编码评估只使用“该字作为独立词条”的频次，不会把包含该字的词组频次累加进来；这样可以避免重叠词组被重复统计，但它仍不等于真实的汉字输入频率。

jieba 官方说明这些值用于基于词频的分词概率，但没有公开完整、可复现的默认词典语料来源和统计流程。因此它适合做可重复的粗略排序，不能作为最终产品词频。

## Make Me a Hanzi 字典

- 项目：https://github.com/skishore/makemeahanzi
- 文件：`dictionary.txt`
- 提交：`bddc96d41bef78427ed0e034e9f7e31d71fd1b92`
- SHA-256：`744bb05d5b0742e9ee35c37791f94d56a173349b3367569e7ca11e510364d203`
- 内容：拼音、IDS 拆分、部首信息
- 数据许可证：LGPL-3.0-or-later，详见该项目的 `COPYING` 与 `LGPL`

实验生成物必须保留本页中的来源说明。数据库 `metadata` 还记录每个固定来源的提交、SHA-256、许可证、`distribution_class` 和分发说明。产品发布前仍需要重新审核所有词典数据的许可证和署名要求。

## phrase-pinyin-data 词级拼音

- 项目：https://github.com/mozillazg/phrase-pinyin-data
- 文件：`pinyin.txt`
- 数据版本：`0.19.0`
- 提交：`cee0ed6e6e4898580cafd2bd5e3723e20b214aa0`
- SHA-256：`dcc769607c220b312fea3e71cb63421298b4b891b1f7356a95ab58f2c96fff81`
- 仓库许可证：MIT

选择 `pinyin.txt`，不直接选择 `large_pinyin.txt`。后者混合了汉典、CC-CEDICT 等更多来源，覆盖更高，但上游数据许可证和署名边界更复杂，不能在没有单独审计时直接作为产品数据。

当前固定文件包含：

- 有效读音行 `47,113`；
- 唯一词语 `47,111`；
- 两个额外读音别名；
- 覆盖 WireType 核心词库约 `19.84%` 的词条；
- 按 jieba 原始频率加权覆盖约 `37.72%`。

它能直接修复“银行、重庆、音乐、长江、重复、朝阳”等关键多音词。未覆盖词语必须明确标记为 `character-fallback`，不能伪装成已验证的词级读音。

该项目 README 说明初始数据参考了多个公开词典和拼音项目。即使仓库声明 MIT，1.0 发布前仍要对实际随包分发的数据和所需署名做最终法律审计。

## OpenCC 简繁单字映射

- 项目：https://github.com/BYVoid/OpenCC
- 文件：`data/dictionary/STCharacters.txt`、`data/dictionary/TSCharacters.txt`
- 版本：`1.4.1`
- 提交：`81223ed87ae53283ef518e2deac34b7971f8a39e`
- `STCharacters.txt` SHA-256：`81c27e6364fd164181276197b9215cf95f7f12a050aa207375248a5badf8d6fc`
- `TSCharacters.txt` SHA-256：`737c21c66f55a419dd6956cb3089476cdefc5a36877452631617696df1e5d925`
- 许可证：Apache-2.0

v4 使用这两张单字表建立 `script_variants`，并据此把汉字和词条标记为简体、繁体、通用、混合或歧义。它只用于候选过滤和转换关系，不改变 WireType 编码规则。

## WireType 本地人工数据

- `data/manual-phrase-pronunciations.tsv`：102 个高风险词写法，103 条读音记录；优先级高于外部词级拼音。
- 唯一且会改变音首的人工短语可以保守传播到更长复合词；多读音片段不传播，完整词来源优先。当前修正 499 个复合词，审计见 `reports/manual-segment-audit-v1.md`。
- `data/human-evaluation-v1.tsv`：固定 30 个结构字和 30 个二至四字词的真人评测基线；它是 WireType 本地测试材料，不包含参与者结果。
- `reports/character-audit-v1/high-frequency-3500.tsv`：运行 `make character-audit` 后生成的 3,500 字工程审查清单；P0～P3 只是风险优先级，`participant_status` 仍须真人填写。
- `data/character-code-variants.tsv`：6 个经过解释的常见拆分别名。
- 许可证：由 WireType 项目所有者决定；当前仓库根许可证尚未选择，每条记录均保留说明。

单字多音别名不再依赖只有 8 个别名的原始字典字段。v4 会从固定的词级拼音和 jieba 词频中反推读音证据：证据频率至少 300 且占该字词级证据至少 0.5% 时默认启用；低频读音仍保留，但默认关闭并设置更高匹配成本。

## 当前限制

- 高频顺序来自 jieba 词典，不等于真实击键语料。
- IDS 是机器可用的字形描述，不一定等于普通用户最自然的拆法。
- Make Me a Hanzi 的首个拼音暂作主要读音，不代表多音字在所有语境中的最高频读音。
- 词级拼音当前只覆盖一部分 jieba 词条；没有词级记录的条目仍使用可追踪的逐字后备。
- 简繁分类来自 OpenCC 转换关系，不等同于语言学或字源学上的唯一分类；歧义字必须保留双向模式。
- 第一轮只用于比较编码策略，不能直接作为正式输入法词库。

## 当前分发结论

- jieba 与 OpenCC 当前标记为 `product-candidate`，正式包必须附相应 MIT/Apache-2.0 正文和 notices；
- Make Me a Hanzi 标记为 `legal-review-required`，LGPL 派生数据的对应源、修改/重建能力和 notice 义务尚未完成最终审查；
- phrase-pinyin-data 仓库声明 MIT，但其文档引用的上游数据来源仍需确认传递性署名和再分发边界；
- WireType 根项目许可证尚未由项目所有者选择；
- 因此 SQLite、WTD、Excel 和双平台 ZIP 当前只能作为内部开发产物，不能据此宣称 1.0 数据发布审计已完成。

代码依赖的声明许可证自动清单见 `reports/licenses/dependencies.md`；当前 68 个 Cargo/构建依赖通过自动 permissive-license 策略，但正式包仍需附完整许可证正文。
