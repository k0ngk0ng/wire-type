# WireType 需求与结果覆盖核对

状态：**2026-07-30 已按最新工作区、数据、Excel、开发包和自动验证重新核对。**

## 1. 结论

此前讨论的输入规则、未知键、常规汉字、jieba 词库、SQLite、Excel、Rime 结论、Rust 从零开发、macOS/Windows、设置、用户词、安装升级回滚、测试边界和最终步骤都已在 `specs/` 中有明确落点。

“已记录”“已实现代码”“开发事务测试通过”都不等于“1.0 已完成”。当前最大缺口是双平台真实输入与应用矩阵、正式签名发布、数据法律审查和真人复测。

## 2. 历次需求追踪

| 讨论内容 | 当前结论 | 记录位置 |
| --- | --- | --- |
| 单字：本字拼音首字母 + 拆分部件首字母 | 保留“音在前、形在后”，候选出现即可停止 | [编码规则 v1](./encoding-v1.md) |
| 不知道读音或某一位用 `u` | `u` 是查询中的单字符通配；字面 `u` 成本 0，展开成本 1 | [编码规则 v1](./encoding-v1.md)、[实验 006](./experiment-006.md) |
| 非成字部件是否也用 `u` | 不在正式码中写未知占位；先归一，再跳过，完全无形码时回退完整拼音 | [编码规则 v1](./encoding-v1.md) |
| n 字词先输 n 个音首 | 保留；后续形码按每字从左到右轮流贡献 | [编码规则 v1](./encoding-v1.md) |
| 输入少但不背无逻辑代码 | 不分配任意简码，依靠渐进前缀、词频、层级和学习 | [编码规则 v1](./encoding-v1.md) |
| 周边上下文减少选词 | macOS/Windows 均读取短前文；只用词典组合词证据，用户学习与精确匹配优先，失焦清除 | [输入核心](./engine-runtime-v1.md) |
| 可选边界键 | 默认关闭；`yh'r` 查询 `yhr` 并锁定二字候选，不改变原编码 | [输入核心](./engine-runtime-v1.md) |
| 常规中文汉字放进 SQLite 比较 | 当前数据源覆盖 9,565 个常用简繁汉字；不等于全部 Unicode CJK | [SQLite v4](./database-v4.md) |
| 生成的字母编码在哪里看 | SQLite 的 `character_codebook` / `character_code_variants` 可查询，Excel 可直接筛选全部主码、别名和拆分解释 | [数据查看说明](../data/README.md) |
| jieba 工作表和词频不累加 | 348,974 个中文词，337,394 个多字词；单字独立词频保持独立 | [实验 002](./experiment-002.md) |
| 导出并更新 Excel | `reports/wiretype-codebook.xlsx` 已由最新 v4 重建，含 10 个工作表 | [SQLite v4](./database-v4.md) |
| Rime 能否作为基础 | 明确否决；不链接、不使用其 schema/词典，只参考通用工程思想 | [Rime 评估](./rime-integration.md) |
| Rust 从零，只支持 macOS/Windows | 已按共享 Rust 核心 + Swift/InputMethodKit + Rust/TSF 实施 | [Rust 架构](./rust-native-architecture.md) |
| 根据全词库给编码改进建议 | 已落实词级拼音、多音、简繁、四层词库、可解释后备、自然简码和 Top 5 门槛 | [编码规则 v1](./encoding-v1.md)、[实验 003–006](./experiment-003.md) |
| 列出达到最终形态的每一步 | A～J 路线图、12 个顺序任务和双平台实机清单均已列出 | [1.0 路线图](./wiretype-1.0-roadmap.md) |
| 输入源已添加后怎样测试 | 不能用合成按键作证据，必须实体键盘 + 真实当前输入源 + 应用矩阵 | [macOS 状态](./macos-implementation.md) |
| 没有输入源时不能切换 | 已纠正早期误判；注册/API 返回成功不能代替系统设置中的真实输入源 | [故障排查](./troubleshooting.md) |
| 双平台设置、用户词、迁移、诊断、安装升级回滚 | 代码与开发事务已实现；Windows 仍待原生执行，macOS 仍待真实 UI/输入验证 | [当前状态](./implementation-status.md) |
| 高频字逐项审查 | `make character-audit` 生成 3,500 字完整工程清单与 P0～P3 风险分层；真人自然拆分状态未代填 | `reports/character-audit-v1/` |
| 用户锁屏后继续完成 | 本轮只执行命令行构建、测试、产物和文档更新；没有桌面操作或模拟按键，也没有宣称实体输入通过 | [macOS 状态](./macos-implementation.md) |

## 3. 最新数据产物

| 项目 | 当前值 |
| --- | ---: |
| SQLite schema | 4 |
| 汉字记录 | 9,565 |
| jieba 中文词 | 348,974 |
| jieba 多字词 | 337,394 |
| 词组编码 | 336,695 |
| 人工完整词读音 | 102 个词 / 103 条读音 |
| 人工片段修正复合词 | 499 |
| `core` | 97,139 |
| `extended` | 141,328 |
| `proper-name` | 98,927 |
| `single` | 11,580 |
| 单字编码变体 | 9,752 |
| 简繁映射 | 6,824 |
| 部件归一 | 19 |
| 未编码记录 | 702 |
| Excel 工作表 | 10 |
| Excel 字节数 | 34,424,187 |
| SQLite SHA-256 | `22a9b7f56921681dba536fa79efb8f29142fd5c3ecb905a329e6b9049f3d60c2` |
| Excel SHA-256 | `74a6c9bb501ca8b1448f12a4e2b9cfd167abde9f8f55bc628a2423ff46bef568` |

`⺮→竹(z)` 是第 19 项归一。专名层现在覆盖 `nr/nrt/nrfg` 人名，以及不满足核心频率/长度条件的 `ns/nt/nz` 地名、机构名和其他专名；“中国”等满足核心条件的常用词不会仅因词性标签而消失。

## 4. 最新工程结果

| 项目 | 当前值 |
| --- | ---: |
| WTD 候选 | 346,310 |
| WTD 文件 | 33,486,487 字节 |
| WTD 负载 SHA-256 | `a530aa79dfea208d86a72a1e76d560553b0e7a03c734d573c1e490a93d87bfdb` |
| WTD 整文件 SHA-256 | `9e8997b17bc61f504110a30a2097857512c1a632246049d817f45e62642b1d8b` |
| SQLite/WTD parity | 346,310 条记录、4,981 次文本反查、125,676 次查询 |
| Python 测试 | 35 / 35 |
| Rust 测试 | 48 / 48 |
| Rust 独立编码重算 | 9,565 字、9,752 变体、336,695 词码通过 |
| 事件压力 | 100,000 次确定性回放通过 |
| 用户数据压力 | 10,000 用户词 + 2,000 并发学习通过 |
| C ABI | 基本与扩展两个真实 C smoke 程序在 Rust 1.87、stable、nightly 下通过；CI 矩阵未运行 |
| AddressSanitizer | 核心 16 / 16、用户数据 10 / 10 |
| macOS | universal ad-hoc 开发 app、临时 HOME 事务测试和基础真实输入通过；完整应用矩阵未测 |
| Windows | x64/ARM64 已构建并静态验证；原生事务工作流已定义但未实际运行 |
| 依赖许可证 | 68 个声明许可证自动审计通过；数据法律审查未完成 |
| 真人评测准备 | 固定 30 字 + 30 词语料已由 SQLite 校验；真实参与者尚未执行 |
| 高频字工程清单 | 3,500 字；P0 240、P1 1,755、P2 759、P3 746；真人状态 pending |

开发包：

- macOS：`dist/macos/development/WireType-0.1.0-5-development-universal.zip`，SHA-256 `d5bd4c4dd98b5b877bd26fd31955188e3e6f051ba785c9ea04a4d4a997ddaed5`；
- Windows：`dist/windows/development/WireType-0.1.0-development-windows-x64-arm64.zip`，SHA-256 `520cf6cf44f815b94d09761e0e6c78882b7de3732037277d9958ad7c8010b5ae`。

## 5. 仍未覆盖的结果

- WireType 根项目许可证选择；
- Make Me a Hanzi LGPL 数据分发义务、phrase-pinyin-data 上游署名边界和正式包许可证正文；
- 首次使用与一周后可解释性复测、真实 KSPC、选词翻页率和退格率；
- macOS 真实输入源、实体键盘、应用矩阵、Developer ID、公证和 staple；
- Windows PowerShell/TSF/设置/应用矩阵、x64/ARM64 真机和 Authenticode；
- 双平台正式包干净机安装、升级、回滚和卸载；
- GitHub Actions 实际运行结果、持续 fuzz campaign、Miri 和 ThreadSanitizer；
- Beta、阻断问题清零和上一稳定版本保留。

## 6. 统计与证据口径

- “全部汉字”只指当前固定来源覆盖的 9,565 个常用简繁汉字；
- 123,107 是“2～4 字且频率 ≥ 5”的离线评测范围，当前实际 `core` 层是 97,139；两者不能混写；
- v0、v2、v3 和实验 001～004 中的数字是历史快照，当前规范依据是 `encoding-v1.md`、SQLite v4 与实验 005/006；
- WTD header 中的负载 SHA-256 与整文件 SHA-256 用途不同；
- “CI 工作流已定义”不等于 GitHub Actions 已通过；“交叉构建通过”不等于 Windows 实机通过；
- macOS API、签名或安装脚本成功不等于系统里已有真实输入源，更不等于实体按键事件进入 WireType。
