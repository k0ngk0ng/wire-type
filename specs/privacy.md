# WireType 隐私说明

状态：**适用于当前 0.1 开发版与 1.0 候选实现。**

## 核心承诺

- WireType 默认完全离线工作；
- 当前代码没有遥测、账号、云同步、广告 SDK 或网络上传路径；
- 生命周期日志不记录输入正文、预编辑、候选文本或用户词；
- 上下文排序只在内存中保留光标前最多 32 个字符，FocusOut 立即清空，不序列化、不写用户库或诊断包；
- 诊断包只能由用户主动导出，不会自动发送；
- 将来若增加网络同步或遥测，必须另行设计、默认关闭并取得明确同意。

## 本地保存的数据

为了学习候选排序，用户数据库会在本地保存：

- 用户实际选择时的查询码；
- 被选择的候选文本、次数和最近使用时间；
- 用户主动添加的词、编码和解释；
- 用户主动压制的系统候选。

这些内容属于个人输入数据。它们只存放在本机，不进入普通日志或诊断包。用户可以在设置中导出、导入、清除学习记录或彻底清除用户数据。

## 文件位置

macOS：

```text
~/Library/Application Support/WireType/settings.json
~/Library/Application Support/WireType/user.sqlite3
~/Library/Application Support/WireType/dictionaries/
~/Library/Application Support/WireType/app-versions/
```

Windows：

```text
%LOCALAPPDATA%\WireType\settings.json
%LOCALAPPDATA%\WireType\user-v1.sqlite3
%LOCALAPPDATA%\WireType\logs\
%LOCALAPPDATA%\WireType\versions\
```

Windows 文件名仍为 `user-v1.sqlite3`，内部 schema 已升级到 v2；这是兼容旧版本的文件名，不表示 schema 仍为 v1。

## 诊断包内容

用户主动导出的 JSON 诊断包只包含：

- 应用、平台和诊断格式版本；
- WTD 格式、schema、规则版本、大小和 SHA-256；
- 设置字段；
- 用户库 schema、完整性、记录数量和文件大小；
- 指定日志文件的大小与存在状态。

诊断包明确不包含：

- 输入正文或预编辑；
- 候选文本；
- 用户词文本或编码；
- 学习查询码；
- 用户本地完整路径。

自动测试会向用户库写入私密测试词与查询，再确认导出的 JSON 中不存在这些值或临时目录路径。

## 删除

- 设置中的“清除学习”只删除选择历史，保留用户词与压制列表；
- “清除全部个人数据”删除学习、用户词与压制记录；
- Windows 卸载脚本只有显式传入 `-RemoveUserData` 才删除个人数据；
- macOS 卸载默认只把输入法 app 移入废纸篓，不删除 Application Support 中的个人数据；只有显式传入 `--remove-user-data` 才删除个人数据，`--purge-app-history` 只清理 app 回滚历史。

删除前应先导出需要保留的用户词。备份文件、SQLite `-wal/-shm` 文件和用户手工导出的 JSON 也可能包含个人数据，需由用户一并管理。
