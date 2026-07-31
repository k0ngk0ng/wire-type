# wire-type

`wire-type` 是 WireType 输入法项目的源码仓库。

WireType 正在实验一种“音首形辅码”中文输入方案：先输入拼音首字母，再按需追加可读部件的首字母。

当前实现方向是从零开发 Rust 共享核心，只支持 macOS 和 Windows。

设计文档从 [specs/README.md](./specs/README.md) 开始。

数据库、运行时词典、分析报告和平台安装包都可以从源码与固定版本数据源重建，因此不会提交到 Git。首次运行测试或构建时会按需生成；也可以显式执行：

```bash
make database
make runtime-dictionary
```

## 运行第一轮单字实验

只需要 Python 3.10+，没有第三方运行时依赖。首次执行会下载固定版本数据源并生成研究数据库：

```bash
make test
make experiment
```

实验会下载两份固定版本的公开数据到 `.cache/wiretype/`，然后在 `reports/characters-500/` 生成：

- `summary.md`：便于阅读的结论；
- `summary.json`：完整指标；
- `characters.tsv`：500 个高频字及其拆分、编码。

原始数据来源和许可证见 [data/SOURCES.md](./data/SOURCES.md)。

## 生成完整汉字数据库

```bash
make database
```

这会生成 `data/wiretype-v4.sqlite3`，收录数据源中的 9,565 个常用简繁汉字、348,974 个 jieba 中文词条（其中 337,394 个多字词组），并写入人工/词级读音、单字多音、336,695 条词组码、词库层级、简繁关系、部件归一、编码别名、失败原因和重码指标。当前有 102 个人工完整词、103 条人工读音，以及 499 个由唯一音首修正片段处理的复合词；层级为 `core` 97,139、`extended` 141,328、`proper-name` 98,927、`single` 11,580。

## 导出 Excel

```bash
make excel
```

输出文件为 `reports/wiretype-codebook.xlsx`，数据来自 `data/wiretype-v4.sqlite3`，包含汉字编码、单字编码变体、词级拼音、词组码、词库层级、简繁映射、失败原因、方案比较和重码组等工作表。汉字页中的频率只表示该字作为独立词条时的 jieba 原始词频，不包含它在词组中的频率。

## 运行词组编码基线

```bash
make phrase-report
```

输出位于 `reports/phrase-analysis-v4/`，包含全量 jieba 词组的词长、低频词、完整重码、混合词长候选和 Top K 指标。v4 按人工修订、词级拼音、逐字后备的顺序选择读音。

## 通配与 golden corpus

```bash
make wildcard-report
make golden-check
make human-evaluation-check
```

前两项分别生成 `u` 通配候选膨胀报告、确认数据库与固定 golden corpus 一致；最后一项核对 30 字 + 30 词真人评测基线，但不能替代真实参与者。

双平台未签名开发包可重复生成：

```bash
make macos-package-development
make windows-package-development
```

正式编码规则见 [specs/encoding-v1.md](./specs/encoding-v1.md)。当前已经生成 macOS universal 开发包和 Windows x64/ARM64 开发包，但两者都不能替代实体键盘、真实应用、正式签名和干净机器验收；完整边界见 [specs/implementation-status.md](./specs/implementation-status.md)。

## 提供灵感的项目

- [Rime](https://rime.im/)
