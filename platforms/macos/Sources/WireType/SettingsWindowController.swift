import AppKit
import UniformTypeIdentifiers

final class WireTypeSettingsWindowController: NSWindowController,
    NSTableViewDataSource, NSTableViewDelegate
{
    private unowned let runtime: AppRuntime

    private let tabView = NSTabView()
    private let pageSizePopup = NSPopUpButton()
    private let maximumCandidatesPopup = NSPopUpButton()
    private let scriptModePopup = NSPopUpButton()
    private let punctuationPopup = NSPopUpButton()
    private let pageKeysPopup = NSPopUpButton()
    private let toggleShortcutPopup = NSPopUpButton()
    private let candidateThemePopup = NSPopUpButton()
    private let learningCheckbox = NSButton(checkboxWithTitle: "启用个人候选学习", target: nil, action: nil)
    private let extendedCheckbox = NSButton(checkboxWithTitle: "启用扩展低频词库", target: nil, action: nil)
    private let properNamesCheckbox = NSButton(checkboxWithTitle: "启用专名词库", target: nil, action: nil)
    private let codeHintsCheckbox = NSButton(checkboxWithTitle: "候选中显示编码", target: nil, action: nil)
    private let boundaryKeyCheckbox = NSButton(checkboxWithTitle: "启用可选边界键 '（实验性）", target: nil, action: nil)
    private let generalStatus = NSTextField(labelWithString: "")

    private let phraseTable = NSTableView()
    private let phraseStatus = NSTextField(labelWithString: "")
    private var phrases: [WireTypeUserPhrase] = []

    private let pageSizes = [5, 7, 9, 10]
    private let maximumCandidateValues = [30, 60, 90, 180]
    private let scriptModes = WireTypeScriptMode.allCases
    private let punctuationModes = WireTypePunctuationMode.allCases
    private let pageKeyBindings = WireTypePageKeyBinding.allCases
    private let toggleShortcuts = WireTypeToggleShortcut.allCases
    private let candidateThemes = WireTypeCandidateTheme.allCases

    init(runtime: AppRuntime) {
        self.runtime = runtime
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 780, height: 590),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.title = "WireType 设置"
        window.minSize = NSSize(width: 700, height: 520)
        super.init(window: window)
        buildInterface()
    }

    required init?(coder: NSCoder) {
        nil
    }

    func present(tutorial: Bool = false) {
        loadGeneralSettings()
        refreshUserData()
        if tutorial {
            tabView.selectTabViewItem(at: 2)
        }
        showWindow(nil)
        window?.center()
        NSApplication.shared.activate(ignoringOtherApps: true)
        window?.makeKeyAndOrderFront(nil)
    }

    private func buildInterface() {
        guard let contentView = window?.contentView else { return }
        tabView.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(tabView)
        NSLayoutConstraint.activate([
            tabView.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 16),
            tabView.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -16),
            tabView.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 16),
            tabView.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -16),
        ])

        let general = NSTabViewItem(identifier: "general")
        general.label = "常规"
        general.view = makeGeneralView()
        tabView.addTabViewItem(general)

        let userDictionary = NSTabViewItem(identifier: "user-dictionary")
        userDictionary.label = "用户词典"
        userDictionary.view = makeUserDictionaryView()
        tabView.addTabViewItem(userDictionary)

        let tutorial = NSTabViewItem(identifier: "tutorial")
        tutorial.label = "使用教程"
        tutorial.view = makeTutorialView()
        tabView.addTabViewItem(tutorial)
    }

    private func makeGeneralView() -> NSView {
        pageSizePopup.addItems(withTitles: pageSizes.map(String.init))
        maximumCandidatesPopup.addItems(withTitles: maximumCandidateValues.map(String.init))
        scriptModePopup.addItems(withTitles: ["简体优先", "繁体优先", "简繁全部"])
        punctuationPopup.addItems(withTitles: ["中文标点", "英文标点"])
        pageKeysPopup.addItems(withTitles: ["Page Up / Page Down", "- / =", "[ / ]"])
        toggleShortcutPopup.addItems(withTitles: ["轻按 Control", "轻按 Shift", "关闭内部切换快捷键"])
        candidateThemePopup.addItems(withTitles: ["跟随系统", "浅色", "深色"])

        let grid = NSGridView(views: [
            formRow("每页候选数量", pageSizePopup),
            formRow("最大查询候选数", maximumCandidatesPopup),
            formRow("汉字模式", scriptModePopup),
            formRow("标点模式", punctuationPopup),
            formRow("翻页键", pageKeysPopup),
            formRow("中英文模式快捷键", toggleShortcutPopup),
            formRow("候选主题", candidateThemePopup),
        ])
        grid.rowSpacing = 10
        grid.columnSpacing = 18
        grid.column(at: 0).xPlacement = .trailing
        grid.column(at: 1).xPlacement = .fill

        let checkboxes = NSStackView(views: [
            learningCheckbox,
            extendedCheckbox,
            properNamesCheckbox,
            codeHintsCheckbox,
            boundaryKeyCheckbox,
        ])
        checkboxes.orientation = .vertical
        checkboxes.alignment = .leading
        checkboxes.spacing = 8

        let saveButton = NSButton(title: "保存设置", target: self, action: #selector(saveGeneralSettings))
        saveButton.keyEquivalent = "\r"
        let resetButton = NSButton(title: "恢复默认", target: self, action: #selector(resetGeneralSettings))
        let tutorialButton = NSButton(title: "查看教程", target: self, action: #selector(selectTutorialTab))
        let diagnosticsButton = NSButton(
            title: "导出诊断包…",
            target: self,
            action: #selector(exportDiagnostics)
        )
        let installDictionaryButton = NSButton(
            title: "安装词典更新…",
            target: self,
            action: #selector(installDictionaryUpdate)
        )
        let rollbackDictionaryButton = NSButton(
            title: "回滚词典",
            target: self,
            action: #selector(rollbackDictionary)
        )
        let primaryButtons = NSStackView(views: [saveButton, resetButton, tutorialButton])
        primaryButtons.orientation = .horizontal
        primaryButtons.spacing = 8
        let maintenanceButtons = NSStackView(views: [installDictionaryButton, rollbackDictionaryButton, diagnosticsButton])
        maintenanceButtons.orientation = .horizontal
        maintenanceButtons.spacing = 8

        generalStatus.textColor = .secondaryLabelColor
        generalStatus.maximumNumberOfLines = 2

        let note = wrappingLabel(
            "设置由 Rust 共享层按 schema v1 保存；macOS 与 Windows 使用相同字段。保存后在下一次切换窗口或重新激活 WireType 时生效。"
        )
        note.textColor = .secondaryLabelColor

        let stack = NSStackView(views: [
            sectionTitle("候选与输入"),
            grid,
            checkboxes,
            note,
            primaryButtons,
            maintenanceButtons,
            generalStatus,
        ])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 14
        return paddedView(containing: stack)
    }

    private func makeUserDictionaryView() -> NSView {
        phraseTable.usesAlternatingRowBackgroundColors = true
        phraseTable.allowsMultipleSelection = false
        phraseTable.dataSource = self
        phraseTable.delegate = self
        phraseTable.target = self
        phraseTable.doubleAction = #selector(editPhrase)

        addColumn("text", title: "词语", width: 170)
        addColumn("code", title: "编码", width: 150)
        addColumn("initials", title: "音首长度", width: 80)
        addColumn("frequency", title: "词频", width: 70)
        addColumn("script", title: "字形", width: 80)
        addColumn("version", title: "规则版本", width: 80)

        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = true
        scroll.borderType = .bezelBorder
        scroll.documentView = phraseTable
        scroll.translatesAutoresizingMaskIntoConstraints = false

        let addButton = NSButton(title: "新增", target: self, action: #selector(addPhrase))
        let editButton = NSButton(title: "编辑", target: self, action: #selector(editPhrase))
        let deleteButton = NSButton(title: "删除", target: self, action: #selector(deletePhrase))
        let importButton = NSButton(title: "导入 JSON…", target: self, action: #selector(importUserData))
        let exportButton = NSButton(title: "导出 JSON…", target: self, action: #selector(exportUserData))
        let clearLearningButton = NSButton(title: "清空学习记录", target: self, action: #selector(clearLearning))
        let migrateButton = NSButton(title: "迁移规则版本…", target: self, action: #selector(migratePhrase))
        let clearAllButton = NSButton(title: "清空全部个人数据", target: self, action: #selector(clearAllUserData))
        clearAllButton.contentTintColor = .systemRed

        let firstButtons = NSStackView(views: [addButton, editButton, deleteButton, importButton, exportButton])
        firstButtons.orientation = .horizontal
        firstButtons.spacing = 8
        let secondButtons = NSStackView(views: [migrateButton, clearLearningButton, clearAllButton])
        secondButtons.orientation = .horizontal
        secondButtons.spacing = 8

        phraseStatus.textColor = .secondaryLabelColor
        phraseStatus.maximumNumberOfLines = 2

        let stack = NSStackView(views: [
            wrappingLabel("用户词与系统词典分开保存。编码只能包含小写英文字母；规则版本不是 1 的词会保留，但需要人工复核。"),
            scroll,
            firstButtons,
            secondButtons,
            phraseStatus,
        ])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 10
        stack.translatesAutoresizingMaskIntoConstraints = false
        let view = paddedView(containing: stack)
        scroll.widthAnchor.constraint(equalTo: stack.widthAnchor).isActive = true
        scroll.heightAnchor.constraint(greaterThanOrEqualToConstant: 350).isActive = true
        return view
    }

    private func makeTutorialView() -> NSView {
        let title = sectionTitle("三分钟理解 WireType")
        let text = wrappingLabel(
            """
            1. 先输入每个字的拼音首字母：银行 → yh，重庆 → cq，音乐 → yy。

            2. 候选已经出现就直接选，不需要把完整编码输入完。常见 2～4 字词通常只需音首，再补 0～2 个形码。

            3. 音首输完后，形码可以只输入记得的部件音；只要顺序不变，中间字母可以跳过。候选旁只显示完整编码，不要求背字根表。

            4. 不知道某一位读音或形码时，可以在那一位输入 u。u 只匹配一个字符位置。

            5. 默认数字键选择候选，方向键移动，Space 上屏，Escape 取消。翻页键可以在“常规”页修改。

            隐私：词典、学习记录和设置默认全部保存在本机，不上传完整输入内容。
            """
        )
        text.font = NSFont.systemFont(ofSize: 15)
        let dismissButton = NSButton(
            title: "不再自动显示本教程",
            target: self,
            action: #selector(dismissTutorial)
        )
        let stack = NSStackView(views: [title, text, dismissButton])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 18
        return paddedView(containing: stack)
    }

    private func formRow(_ label: String, _ control: NSView) -> [NSView] {
        [NSTextField(labelWithString: label), control]
    }

    private func paddedView(containing stack: NSStackView) -> NSView {
        let view = NSView()
        stack.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 22),
            stack.trailingAnchor.constraint(lessThanOrEqualTo: view.trailingAnchor, constant: -22),
            stack.topAnchor.constraint(equalTo: view.topAnchor, constant: 22),
            stack.bottomAnchor.constraint(lessThanOrEqualTo: view.bottomAnchor, constant: -22),
        ])
        return view
    }

    private func sectionTitle(_ value: String) -> NSTextField {
        let label = NSTextField(labelWithString: value)
        label.font = NSFont.systemFont(ofSize: 18, weight: .semibold)
        return label
    }

    private func wrappingLabel(_ value: String) -> NSTextField {
        let label = NSTextField(wrappingLabelWithString: value)
        label.maximumNumberOfLines = 0
        label.lineBreakMode = .byWordWrapping
        return label
    }

    private func addColumn(_ identifier: String, title: String, width: CGFloat) {
        let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier(identifier))
        column.title = title
        column.width = width
        column.minWidth = 55
        phraseTable.addTableColumn(column)
    }

    private func loadGeneralSettings() {
        do {
            try runtime.reloadSettings()
            let value = runtime.settings
            pageSizePopup.selectItem(at: pageSizes.firstIndex(of: value.engine.pageSize) ?? 2)
            maximumCandidatesPopup.selectItem(
                at: maximumCandidateValues.firstIndex(of: value.engine.maximumCandidates) ?? 2
            )
            scriptModePopup.selectItem(at: scriptModes.firstIndex(of: value.engine.scriptMode) ?? 0)
            punctuationPopup.selectItem(
                at: punctuationModes.firstIndex(of: value.engine.punctuationMode) ?? 0
            )
            pageKeysPopup.selectItem(at: pageKeyBindings.firstIndex(of: value.pageKeys) ?? 0)
            toggleShortcutPopup.selectItem(
                at: toggleShortcuts.firstIndex(of: value.toggleShortcut) ?? 0
            )
            candidateThemePopup.selectItem(
                at: candidateThemes.firstIndex(of: value.candidateTheme) ?? 0
            )
            learningCheckbox.state = value.engine.learningEnabled ? .on : .off
            extendedCheckbox.state = value.engine.includeExtended ? .on : .off
            properNamesCheckbox.state = value.engine.includeProperNames ? .on : .off
            codeHintsCheckbox.state = value.showCodeHints ? .on : .off
            boundaryKeyCheckbox.state = value.boundaryKeyEnabled ? .on : .off
            generalStatus.stringValue = "设置文件：\(runtime.settingsURL?.path ?? "不可用")"
        } catch {
            generalStatus.stringValue = "读取设置失败：\(error)"
        }
    }

    @objc private func saveGeneralSettings() {
        var value = runtime.settings
        value.engine.pageSize = pageSizes[pageSizePopup.indexOfSelectedItem]
        value.engine.maximumCandidates = maximumCandidateValues[maximumCandidatesPopup.indexOfSelectedItem]
        value.engine.scriptMode = scriptModes[scriptModePopup.indexOfSelectedItem]
        value.engine.punctuationMode = punctuationModes[punctuationPopup.indexOfSelectedItem]
        value.engine.learningEnabled = learningCheckbox.state == .on
        value.engine.includeExtended = extendedCheckbox.state == .on
        value.engine.includeProperNames = properNamesCheckbox.state == .on
        value.pageKeys = pageKeyBindings[pageKeysPopup.indexOfSelectedItem]
        value.toggleShortcut = toggleShortcuts[toggleShortcutPopup.indexOfSelectedItem]
        value.candidateTheme = candidateThemes[candidateThemePopup.indexOfSelectedItem]
        value.showCodeHints = codeHintsCheckbox.state == .on
        value.boundaryKeyEnabled = boundaryKeyCheckbox.state == .on
        do {
            let saved = try runtime.saveSettings(value)
            generalStatus.stringValue = "已保存（schema v\(saved.schemaVersion)）。下一次激活输入法时生效。"
        } catch {
            showError("保存设置失败", error)
        }
    }

    @objc private func resetGeneralSettings() {
        let alert = NSAlert()
        alert.messageText = "恢复默认设置？"
        alert.informativeText = "当前 settings.json 会先保留为 settings.json.backup。"
        alert.addButton(withTitle: "恢复默认")
        alert.addButton(withTitle: "取消")
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        do {
            _ = try runtime.resetSettings()
            loadGeneralSettings()
            generalStatus.stringValue = "已恢复默认设置。"
        } catch {
            showError("恢复默认失败", error)
        }
    }

    @objc private func selectTutorialTab() {
        tabView.selectTabViewItem(at: 2)
    }

    @objc private func exportDiagnostics() {
        let panel = NSSavePanel()
        panel.title = "导出 WireType 隐私安全诊断包"
        panel.nameFieldStringValue = "wiretype-diagnostics.json"
        panel.allowedContentTypes = [.json]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            guard let engine = runtime.engine else {
                throw WireTypeBridgeError.message("诊断引擎不可用")
            }
            let version = Bundle.main.object(
                forInfoDictionaryKey: "CFBundleShortVersionString"
            ) as? String ?? "0.1.0"
            try engine.writeDiagnostics(
                to: url,
                settingsURL: runtime.settingsURL,
                platform: "macos",
                appVersion: version
            )
            generalStatus.stringValue = "诊断包已导出；只包含版本、校验、设置和计数，不包含输入正文、候选或用户词文本。"
        } catch {
            showError("导出诊断包失败", error)
        }
    }

    @objc private func installDictionaryUpdate() {
        let panel = NSOpenPanel()
        panel.title = "选择 WireType WTD 词典更新"
        panel.allowedContentTypes = [UTType(filenameExtension: "wtd") ?? .data]
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let sourceURL = panel.url else { return }

        generalStatus.stringValue = "正在后台校验并安装词典，不会阻塞按键查询…"
        runtime.installDictionary(from: sourceURL) { [weak self] result in
            switch result {
            case let .success(activeURL):
                self?.generalStatus.stringValue = "词典已安装并热切换：\(activeURL.lastPathComponent)。已有输入会话继续使用旧词典，新会话使用新版。"
            case let .failure(error):
                self?.showError("安装词典更新失败", error)
            }
        }
    }

    @objc private func rollbackDictionary() {
        let alert = NSAlert()
        alert.messageText = "回滚到上一份有效词典？"
        alert.informativeText = "回滚会在后台完成；已有输入会话不被中断，新会话改用上一版。"
        alert.addButton(withTitle: "回滚")
        alert.addButton(withTitle: "取消")
        guard alert.runModal() == .alertFirstButtonReturn else { return }

        generalStatus.stringValue = "正在后台验证并回滚词典…"
        runtime.rollbackDictionary { [weak self] result in
            switch result {
            case let .success(activeURL):
                self?.generalStatus.stringValue = "已回滚并热切换到：\(activeURL.lastPathComponent)。"
            case let .failure(error):
                self?.showError("回滚词典失败", error)
            }
        }
    }

    @objc private func dismissTutorial() {
        var value = runtime.settings
        value.tutorialDismissed = true
        do {
            _ = try runtime.saveSettings(value)
            generalStatus.stringValue = "教程已设为不再自动显示；仍可随时从输入法菜单打开。"
            tabView.selectTabViewItem(at: 0)
        } catch {
            showError("保存教程状态失败", error)
        }
    }

    func numberOfRows(in tableView: NSTableView) -> Int {
        phrases.count
    }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        guard row >= 0, row < phrases.count, let identifier = tableColumn?.identifier.rawValue else {
            return nil
        }
        let phrase = phrases[row]
        let value: String
        switch identifier {
        case "text": value = phrase.text
        case "code": value = phrase.code
        case "initials": value = String(phrase.initialsLength)
        case "frequency": value = String(phrase.frequency)
        case "script": value = scriptTitle(phrase.scriptClass)
        case "version": value = phrase.schemeVersion == 1 ? "v1" : "v\(phrase.schemeVersion) ⚠︎"
        default: value = ""
        }
        let field = NSTextField(labelWithString: value)
        field.lineBreakMode = .byTruncatingTail
        return field
    }

    private func refreshUserData() {
        guard let engine = runtime.engine else {
            phraseStatus.stringValue = "用户数据引擎不可用。"
            return
        }
        do {
            phrases = try engine.exportUserData().phrases
            phraseTable.reloadData()
            let outdated = phrases.filter { $0.schemeVersion != 1 }.count
            phraseStatus.stringValue = outdated == 0
                ? "共 \(phrases.count) 个用户词。"
                : "共 \(phrases.count) 个用户词，其中 \(outdated) 个需要复核规则版本。"
        } catch {
            phraseStatus.stringValue = "读取用户词失败：\(error)"
        }
    }

    @objc private func addPhrase() {
        editPhraseValue(nil, original: nil)
    }

    @objc private func editPhrase() {
        let row = phraseTable.selectedRow
        guard row >= 0, row < phrases.count else {
            showNotice("请先选择一个用户词。")
            return
        }
        let phrase = phrases[row]
        editPhraseValue(phrase, original: phrase)
    }

    private func editPhraseValue(_ phrase: WireTypeUserPhrase?, original: WireTypeUserPhrase?) {
        let textField = NSTextField(string: phrase?.text ?? "")
        let codeField = NSTextField(string: phrase?.code ?? "")
        let initialsField = NSTextField(string: String(phrase?.initialsLength ?? 1))
        let frequencyField = NSTextField(string: String(phrase?.frequency ?? 1))
        let scriptPopup = NSPopUpButton()
        let scriptValues = ["common", "simplified", "traditional", "ambiguous"]
        scriptPopup.addItems(withTitles: ["通用", "简体", "繁体", "歧义/兼容"])
        scriptPopup.selectItem(at: scriptValues.firstIndex(of: phrase?.scriptClass ?? "common") ?? 0)

        let grid = NSGridView(views: [
            formRow("词语", textField),
            formRow("编码", codeField),
            formRow("音首长度", initialsField),
            formRow("基础词频", frequencyField),
            formRow("字形", scriptPopup),
        ])
        grid.rowSpacing = 8
        grid.columnSpacing = 12
        grid.frame = NSRect(x: 0, y: 0, width: 390, height: 160)

        let alert = NSAlert()
        alert.messageText = phrase == nil ? "新增用户词" : "编辑用户词"
        alert.informativeText = "编码必须是小写英文字母；音首长度应等于词语字数或你明确采用的音首段长度。"
        alert.accessoryView = grid
        alert.addButton(withTitle: "保存")
        alert.addButton(withTitle: "取消")
        guard alert.runModal() == .alertFirstButtonReturn else { return }

        let text = textField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        let code = codeField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        let initials = initialsField.integerValue
        let frequency = max(Int64(frequencyField.integerValue), 1)
        guard !text.isEmpty,
              !code.isEmpty,
              code.unicodeScalars.allSatisfy({ $0.value >= 97 && $0.value <= 122 }),
              initials > 0,
              initials <= code.count
        else {
            showNotice("词语不能为空；编码只能包含 a–z，音首长度必须位于 1…编码长度。")
            return
        }

        let conflict = phrases.first {
            $0.text == text && $0.code == code
                && !($0.text == original?.text && $0.code == original?.code)
        }
        if conflict != nil {
            let conflictAlert = NSAlert()
            conflictAlert.messageText = "该词语和编码已经存在"
            conflictAlert.informativeText = "继续会用当前内容覆盖已有用户词。"
            conflictAlert.addButton(withTitle: "覆盖")
            conflictAlert.addButton(withTitle: "取消")
            guard conflictAlert.runModal() == .alertFirstButtonReturn else { return }
        }

        var value = phrase ?? .new(text: text, code: code, initialsLength: initials)
        value.text = text
        value.code = code
        value.initialsLength = initials
        value.frequency = frequency
        value.scriptClass = scriptValues[scriptPopup.indexOfSelectedItem]
        value.schemeVersion = 1
        do {
            guard let engine = runtime.engine else {
                throw WireTypeBridgeError.message("用户数据引擎不可用")
            }
            try engine.upsertUserPhrase(value)
            if let original,
               original.text != value.text || original.code != value.code
            {
                try engine.deleteUserPhrase(text: original.text, code: original.code)
            }
            try engine.flushUserData()
            refreshUserData()
        } catch {
            showError("保存用户词失败", error)
        }
    }

    @objc private func deletePhrase() {
        let row = phraseTable.selectedRow
        guard row >= 0, row < phrases.count else {
            showNotice("请先选择一个用户词。")
            return
        }
        let phrase = phrases[row]
        let alert = NSAlert()
        alert.messageText = "删除“\(phrase.text)”？"
        alert.informativeText = "编码 \(phrase.code) 将从用户词典移除。"
        alert.addButton(withTitle: "删除")
        alert.addButton(withTitle: "取消")
        alert.alertStyle = .warning
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        do {
            guard let engine = runtime.engine else {
                throw WireTypeBridgeError.message("用户数据引擎不可用")
            }
            try engine.deleteUserPhrase(text: phrase.text, code: phrase.code)
            try engine.flushUserData()
            refreshUserData()
        } catch {
            showError("删除用户词失败", error)
        }
    }

    @objc private func migratePhrase() {
        let row = phraseTable.selectedRow
        guard row >= 0, row < phrases.count else {
            showNotice("请先选择一个用户词。")
            return
        }
        let original = phrases[row]
        guard original.schemeVersion != 1 else {
            showNotice("该用户词已经使用当前规则 v1。")
            return
        }
        do {
            guard let engine = runtime.engine else {
                throw WireTypeBridgeError.message("用户数据引擎不可用")
            }
            let candidates = try engine.systemCandidates(for: original.text)
            guard !candidates.isEmpty else {
                let alert = NSAlert()
                alert.messageText = "系统词典没有可用的新编码"
                alert.informativeText = "该词可能是纯自定义词。请在编辑窗口中按当前规则手工确认编码，保存后会标记为 v1。"
                alert.addButton(withTitle: "打开编辑")
                alert.addButton(withTitle: "取消")
                if alert.runModal() == .alertFirstButtonReturn {
                    editPhraseValue(original, original: original)
                }
                return
            }

            let visible = Array(candidates.prefix(30))
            let popup = NSPopUpButton(frame: NSRect(x: 0, y: 0, width: 430, height: 28))
            popup.addItems(withTitles: visible.map { candidate in
                let kind = candidate.isPrimary ? "主码" : "别名"
                return "\(candidate.code)  ·  \(kind)  ·  \(candidate.explanation)"
            })
            let alert = NSAlert()
            alert.messageText = "把“\(original.text)”迁移到规则 v1？"
            alert.informativeText = "旧编码：\(original.code)。请选择系统词典给出的新编码；迁移只修改这一条用户词。"
            alert.accessoryView = popup
            alert.addButton(withTitle: "迁移")
            alert.addButton(withTitle: "取消")
            guard alert.runModal() == .alertFirstButtonReturn else { return }

            let selected = visible[max(popup.indexOfSelectedItem, 0)]
            var updated = original
            updated.code = selected.code
            updated.initialsLength = selected.initialsLength
            updated.schemeVersion = 1
            try engine.upsertUserPhrase(updated)
            if original.code != updated.code {
                try engine.deleteUserPhrase(text: original.text, code: original.code)
            }
            try engine.flushUserData()
            refreshUserData()
            phraseStatus.stringValue = "已把“\(updated.text)”从 v\(original.schemeVersion) 迁移到 v1：\(updated.code)。"
        } catch {
            showError("迁移用户词失败", error)
        }
    }

    @objc private func importUserData() {
        let panel = NSOpenPanel()
        panel.title = "导入 WireType 用户数据"
        panel.allowedContentTypes = [.json]
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            let data = try Data(contentsOf: url)
            let imported = try JSONDecoder().decode(WireTypeUserDataExport.self, from: data)
            let alert = NSAlert()
            alert.messageText = "替换当前个人数据？"
            alert.informativeText = "将导入 \(imported.phrases.count) 个用户词和 \(imported.selections.count) 条学习记录。现有个人数据会先由数据库迁移/备份机制保护，但本次导入会整体替换当前内容。"
            alert.addButton(withTitle: "导入并替换")
            alert.addButton(withTitle: "取消")
            guard alert.runModal() == .alertFirstButtonReturn else { return }
            guard let engine = runtime.engine else {
                throw WireTypeBridgeError.message("用户数据引擎不可用")
            }
            try engine.importUserData(imported)
            try engine.flushUserData()
            refreshUserData()
            phraseStatus.stringValue = "已从 \(url.lastPathComponent) 导入个人数据。"
        } catch {
            showError("导入失败", error)
        }
    }

    @objc private func exportUserData() {
        let panel = NSSavePanel()
        panel.title = "导出 WireType 用户数据"
        panel.nameFieldStringValue = "wiretype-user-data.json"
        panel.allowedContentTypes = [.json]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            guard let engine = runtime.engine else {
                throw WireTypeBridgeError.message("用户数据引擎不可用")
            }
            try engine.flushUserData()
            let export = try engine.exportUserData()
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
            try encoder.encode(export).write(to: url, options: .atomic)
            phraseStatus.stringValue = "已导出到 \(url.path)。"
        } catch {
            showError("导出失败", error)
        }
    }

    @objc private func clearLearning() {
        let alert = NSAlert()
        alert.messageText = "清空候选学习记录？"
        alert.informativeText = "用户词和已压制候选会保留，只删除历史选择次数与最近选择时间。"
        alert.addButton(withTitle: "清空学习记录")
        alert.addButton(withTitle: "取消")
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        do {
            guard let engine = runtime.engine else {
                throw WireTypeBridgeError.message("用户数据引擎不可用")
            }
            try engine.clearLearning()
            try engine.flushUserData()
            phraseStatus.stringValue = "学习记录已清空，用户词保持不变。"
        } catch {
            showError("清空学习记录失败", error)
        }
    }

    @objc private func clearAllUserData() {
        let alert = NSAlert()
        alert.messageText = "清空全部个人数据？"
        alert.informativeText = "会删除学习记录、用户词和候选压制记录。此操作不可从应用内撤销，请先导出备份。"
        alert.addButton(withTitle: "永久清空")
        alert.addButton(withTitle: "取消")
        alert.alertStyle = .critical
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        do {
            guard let engine = runtime.engine else {
                throw WireTypeBridgeError.message("用户数据引擎不可用")
            }
            try engine.clearUserData()
            try engine.flushUserData()
            refreshUserData()
            phraseStatus.stringValue = "全部个人数据已清空。"
        } catch {
            showError("清空个人数据失败", error)
        }
    }

    private func scriptTitle(_ value: String) -> String {
        switch value {
        case "simplified": "简体"
        case "traditional": "繁体"
        case "ambiguous": "歧义"
        default: "通用"
        }
    }

    private func showNotice(_ message: String) {
        let alert = NSAlert()
        alert.messageText = message
        alert.runModal()
    }

    private func showError(_ title: String, _ error: Error) {
        let alert = NSAlert(error: error)
        alert.messageText = title
        alert.runModal()
    }
}
