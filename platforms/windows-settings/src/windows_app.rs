use std::env;
use std::ffi::{OsString, c_void};
use std::fs;
use std::mem::size_of;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, ensure};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    COLOR_WINDOW, DEFAULT_GUI_FONT, GetStockObject, HBRUSH, UpdateWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_OVERWRITEPROMPT,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Controls::{BST_CHECKED, BST_UNCHECKED};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CB_ADDSTRING,
    CB_GETCURSEL, CB_SETCURSEL, CBS_DROPDOWNLIST, CREATESTRUCTW, CW_USEDEFAULT, CreateWindowExW,
    DefWindowProcW, DispatchMessageW, ES_AUTOHSCROLL, ES_NUMBER, GWLP_USERDATA, GetMessageW,
    GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, HMENU, IDC_ARROW, IDYES, LB_ADDSTRING,
    LB_GETCURSEL, LB_RESETCONTENT, LBN_SELCHANGE, LBS_NOINTEGRALHEIGHT, LBS_NOTIFY, LoadCursorW,
    MB_ICONERROR, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_YESNO, MSG, MessageBoxW,
    PostQuitMessage, RegisterClassW, SW_SHOW, SendMessageW, SetWindowLongPtrW, SetWindowTextW,
    ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COMMAND, WM_CREATE, WM_DESTROY,
    WM_NCCREATE, WM_NCDESTROY, WM_SETFONT, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD,
    WS_CLIPCHILDREN, WS_EX_CLIENTEDGE, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP,
    WS_VISIBLE, WS_VSCROLL,
};
use windows::core::{PCWSTR, PWSTR, w};
use wiretype_diagnostics::{DiagnosticRequest, write_diagnostic_report};
use wiretype_dictionary::RuntimeDictionary;
use wiretype_settings::{
    CandidateTheme, PageKeyBinding, ProductSettings, SettingsStore, ToggleShortcut,
};
use wiretype_user_data::{UserData, UserDataExport, UserPhrase};

const WINDOW_CLASS: PCWSTR = w!("WireTypeSettingsWindow");

const ID_SAVE_SETTINGS: u16 = 100;
const ID_RESET_SETTINGS: u16 = 101;
const ID_TUTORIAL: u16 = 102;
const ID_DIAGNOSTICS: u16 = 103;
const ID_PAGE_SIZE: u16 = 110;
const ID_MAXIMUM_CANDIDATES: u16 = 111;
const ID_SCRIPT_MODE: u16 = 112;
const ID_PUNCTUATION_MODE: u16 = 113;
const ID_PAGE_KEYS: u16 = 114;
const ID_TOGGLE_SHORTCUT: u16 = 115;
const ID_CANDIDATE_THEME: u16 = 116;
const ID_LEARNING: u16 = 120;
const ID_EXTENDED: u16 = 121;
const ID_PROPER_NAMES: u16 = 122;
const ID_CODE_HINTS: u16 = 123;
const ID_BOUNDARY_KEY: u16 = 124;

const ID_PHRASE_LIST: u16 = 200;
const ID_PHRASE_TEXT: u16 = 201;
const ID_PHRASE_CODE: u16 = 202;
const ID_PHRASE_INITIALS: u16 = 203;
const ID_PHRASE_FREQUENCY: u16 = 204;
const ID_PHRASE_SCRIPT: u16 = 205;
const ID_PHRASE_NEW: u16 = 206;
const ID_PHRASE_SAVE: u16 = 207;
const ID_PHRASE_DELETE: u16 = 208;
const ID_PHRASE_EXPLAIN: u16 = 209;
const ID_IMPORT: u16 = 210;
const ID_EXPORT: u16 = 211;
const ID_CLEAR_LEARNING: u16 = 212;
const ID_CLEAR_ALL: u16 = 213;
const ID_MIGRATE_PHRASE: u16 = 214;

const PAGE_SIZES: [usize; 4] = [5, 7, 9, 10];
const MAXIMUM_CANDIDATES: [usize; 4] = [30, 60, 90, 180];
const SCRIPT_CLASSES: [&str; 4] = ["common", "simplified", "traditional", "ambiguous"];

pub fn run() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let instance: HINSTANCE = unsafe { GetModuleHandleW(None)? }.into();
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW)? };
    let class = WNDCLASSW {
        hCursor: cursor,
        hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as usize as *mut c_void),
        hInstance: instance,
        lpszClassName: WINDOW_CLASS,
        lpfnWndProc: Some(window_proc),
        ..WNDCLASSW::default()
    };
    ensure!(
        unsafe { RegisterClassW(&class) } != 0,
        "cannot register settings window"
    );

    let app = Box::new(AppState::new()?);
    let raw_app = Box::into_raw(app);
    let title = wide_null("WireType 设置与用户词典");
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            WINDOW_CLASS,
            PCWSTR(title.as_ptr()),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            scale(940),
            scale(720),
            None,
            None,
            Some(instance),
            Some(raw_app.cast()),
        )?
    };
    unsafe {
        let _ = ShowWindow(window, SW_SHOW);
        let _ = UpdateWindow(window);
    }

    let mut message = MSG::default();
    loop {
        let status = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if status.0 == -1 {
            return Err(anyhow!("Windows message loop failed"));
        }
        if !status.as_bool() {
            break;
        }
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

pub fn show_fatal_error(message: &str) {
    message_box(None, "WireType 无法启动", message, MB_OK | MB_ICONERROR);
}

struct AppState {
    product_root: PathBuf,
    dictionary_path: PathBuf,
    settings_store: SettingsStore,
    settings: ProductSettings,
    user_data: UserData,
    startup_warning: Option<String>,
    phrases: Vec<UserPhrase>,
    selected_phrase: Option<usize>,
    page_size: HWND,
    maximum_candidates: HWND,
    script_mode: HWND,
    punctuation_mode: HWND,
    page_keys: HWND,
    toggle_shortcut: HWND,
    candidate_theme: HWND,
    learning: HWND,
    extended: HWND,
    proper_names: HWND,
    code_hints: HWND,
    boundary_key: HWND,
    phrase_list: HWND,
    phrase_text: HWND,
    phrase_code: HWND,
    phrase_initials: HWND,
    phrase_frequency: HWND,
    phrase_script: HWND,
    status: HWND,
}

impl AppState {
    fn new() -> Result<Self> {
        let local_app_data = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .context("LOCALAPPDATA is unavailable")?;
        let root = local_app_data.join("WireType");
        fs::create_dir_all(&root)?;
        let dictionary_path = env::current_exe()?
            .parent()
            .context("settings executable has no installation directory")?
            .join("wiretype-v1.wtd");
        let settings_store = SettingsStore::new(root.join("settings.json"));
        let load = settings_store.load();
        let (user_data, user_warning) = match UserData::open(&root.join("user-v1.sqlite3")) {
            Ok(data) => (data, None),
            Err(error) => (
                UserData::disabled(),
                Some(format!("用户数据库已禁用但原文件被保留：{error}")),
            ),
        };
        let startup_warning = [load.warning, user_warning]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("；");
        Ok(Self {
            product_root: root,
            dictionary_path,
            settings_store,
            settings: load.settings,
            user_data,
            startup_warning: (!startup_warning.is_empty()).then_some(startup_warning),
            phrases: Vec::new(),
            selected_phrase: None,
            page_size: HWND::default(),
            maximum_candidates: HWND::default(),
            script_mode: HWND::default(),
            punctuation_mode: HWND::default(),
            page_keys: HWND::default(),
            toggle_shortcut: HWND::default(),
            candidate_theme: HWND::default(),
            learning: HWND::default(),
            extended: HWND::default(),
            proper_names: HWND::default(),
            code_hints: HWND::default(),
            boundary_key: HWND::default(),
            phrase_list: HWND::default(),
            phrase_text: HWND::default(),
            phrase_code: HWND::default(),
            phrase_initials: HWND::default(),
            phrase_frequency: HWND::default(),
            phrase_script: HWND::default(),
            status: HWND::default(),
        })
    }

    fn create_controls(&mut self, parent: HWND) -> Result<()> {
        heading(parent, "常规设置", 20, 18, 320, 28)?;
        self.page_size = labeled_combo(
            parent,
            "每页候选数量",
            ID_PAGE_SIZE,
            20,
            58,
            &PAGE_SIZES.map(|value| value.to_string()),
        )?;
        self.maximum_candidates = labeled_combo(
            parent,
            "最大查询候选数",
            ID_MAXIMUM_CANDIDATES,
            20,
            96,
            &MAXIMUM_CANDIDATES.map(|value| value.to_string()),
        )?;
        self.script_mode = labeled_combo(
            parent,
            "汉字模式",
            ID_SCRIPT_MODE,
            20,
            134,
            &["简体优先".into(), "繁体优先".into(), "简繁全部".into()],
        )?;
        self.punctuation_mode = labeled_combo(
            parent,
            "标点模式",
            ID_PUNCTUATION_MODE,
            20,
            172,
            &["中文标点".into(), "英文标点".into()],
        )?;
        self.page_keys = labeled_combo(
            parent,
            "翻页键",
            ID_PAGE_KEYS,
            20,
            210,
            &["Page Up / Page Down".into(), "- / =".into(), "[ / ]".into()],
        )?;
        self.toggle_shortcut = labeled_combo(
            parent,
            "内部中英文快捷键",
            ID_TOGGLE_SHORTCUT,
            20,
            248,
            &["轻按 Control".into(), "轻按 Shift".into(), "关闭".into()],
        )?;
        self.candidate_theme = labeled_combo(
            parent,
            "候选主题",
            ID_CANDIDATE_THEME,
            20,
            286,
            &["跟随系统".into(), "浅色".into(), "深色".into()],
        )?;

        self.learning = checkbox(parent, ID_LEARNING, "启用个人候选学习", 20, 332)?;
        self.extended = checkbox(parent, ID_EXTENDED, "启用扩展低频词库", 20, 362)?;
        self.proper_names = checkbox(parent, ID_PROPER_NAMES, "启用专名词库", 20, 392)?;
        self.code_hints = checkbox(parent, ID_CODE_HINTS, "候选中显示编码", 20, 422)?;
        self.boundary_key = checkbox(
            parent,
            ID_BOUNDARY_KEY,
            "启用可选边界键 '（实验性）",
            20,
            452,
        )?;

        button(
            parent,
            ID_SAVE_SETTINGS,
            "保存设置",
            20,
            500,
            110,
            BS_DEFPUSHBUTTON,
        )?;
        button(
            parent,
            ID_RESET_SETTINGS,
            "恢复默认",
            142,
            500,
            100,
            BS_PUSHBUTTON,
        )?;
        button(
            parent,
            ID_TUTORIAL,
            "使用教程",
            254,
            500,
            100,
            BS_PUSHBUTTON,
        )?;
        button(
            parent,
            ID_DIAGNOSTICS,
            "导出诊断包…",
            20,
            548,
            130,
            BS_PUSHBUTTON,
        )?;

        heading(parent, "用户词典", 380, 18, 500, 28)?;
        self.phrase_list = child(
            parent,
            w!("LISTBOX"),
            "",
            ID_PHRASE_LIST,
            WINDOW_STYLE(
                WS_CHILD.0
                    | WS_VISIBLE.0
                    | WS_TABSTOP.0
                    | WS_VSCROLL.0
                    | WS_BORDER.0
                    | LBS_NOTIFY as u32
                    | LBS_NOINTEGRALHEIGHT as u32,
            ),
            WS_EX_CLIENTEDGE,
            (380, 52, 520, 250),
        )?;
        self.phrase_text = labeled_edit(parent, "词语", ID_PHRASE_TEXT, 380, 318, false)?;
        self.phrase_code = labeled_edit(parent, "编码", ID_PHRASE_CODE, 380, 354, false)?;
        self.phrase_initials =
            labeled_edit(parent, "音首长度", ID_PHRASE_INITIALS, 380, 390, true)?;
        self.phrase_frequency =
            labeled_edit(parent, "基础词频", ID_PHRASE_FREQUENCY, 380, 426, true)?;
        self.phrase_script = labeled_combo(
            parent,
            "字形",
            ID_PHRASE_SCRIPT,
            380,
            462,
            &[
                "通用".into(),
                "简体".into(),
                "繁体".into(),
                "歧义/兼容".into(),
            ],
        )?;

        button(parent, ID_PHRASE_NEW, "新建", 380, 506, 72, BS_PUSHBUTTON)?;
        button(
            parent,
            ID_PHRASE_SAVE,
            "保存词",
            460,
            506,
            82,
            BS_PUSHBUTTON,
        )?;
        button(
            parent,
            ID_PHRASE_DELETE,
            "删除",
            550,
            506,
            72,
            BS_PUSHBUTTON,
        )?;
        button(
            parent,
            ID_PHRASE_EXPLAIN,
            "编码解释",
            630,
            506,
            92,
            BS_PUSHBUTTON,
        )?;
        button(parent, ID_IMPORT, "导入 JSON…", 730, 506, 82, BS_PUSHBUTTON)?;
        button(parent, ID_EXPORT, "导出 JSON…", 820, 506, 82, BS_PUSHBUTTON)?;
        button(
            parent,
            ID_CLEAR_LEARNING,
            "清空学习记录",
            380,
            548,
            122,
            BS_PUSHBUTTON,
        )?;
        button(
            parent,
            ID_CLEAR_ALL,
            "清空全部个人数据",
            514,
            548,
            142,
            BS_PUSHBUTTON,
        )?;
        button(
            parent,
            ID_MIGRATE_PHRASE,
            "迁移到 v1…",
            668,
            548,
            112,
            BS_PUSHBUTTON,
        )?;

        self.status = child(
            parent,
            w!("STATIC"),
            "",
            0,
            WS_CHILD | WS_VISIBLE,
            WINDOW_EX_STYLE::default(),
            (20, 610, 880, 50),
        )?;

        self.load_settings_into_controls();
        self.clear_phrase_form();
        self.refresh_phrases()?;
        self.set_status(
            self.startup_warning
                .clone()
                .unwrap_or_else(|| "设置和个人数据默认只保存在本机。".to_owned()),
        );
        Ok(())
    }

    fn handle_command(&mut self, parent: HWND, id: u16, notification: u16) {
        let result = match id {
            ID_SAVE_SETTINGS => self.save_settings(),
            ID_RESET_SETTINGS => self.reset_settings(parent),
            ID_TUTORIAL => {
                show_tutorial(parent);
                Ok(())
            }
            ID_DIAGNOSTICS => self.export_diagnostics(parent),
            ID_PHRASE_LIST if notification == LBN_SELCHANGE as u16 => {
                self.select_phrase_from_list()
            }
            ID_PHRASE_NEW => {
                self.clear_phrase_form();
                Ok(())
            }
            ID_PHRASE_SAVE => self.save_phrase(parent),
            ID_PHRASE_DELETE => self.delete_phrase(parent),
            ID_PHRASE_EXPLAIN => self.explain_phrase(parent),
            ID_IMPORT => self.import_user_data(parent),
            ID_EXPORT => self.export_user_data(parent),
            ID_CLEAR_LEARNING => self.clear_learning(parent),
            ID_CLEAR_ALL => self.clear_all(parent),
            ID_MIGRATE_PHRASE => self.migrate_phrase(parent),
            _ => Ok(()),
        };
        if let Err(error) = result {
            self.set_status(format!("操作失败：{error:#}"));
            message_box(
                Some(parent),
                "WireType 操作失败",
                &format!("{error:#}"),
                MB_OK | MB_ICONERROR,
            );
        }
    }

    fn load_settings_into_controls(&self) {
        combo_select(
            self.page_size,
            PAGE_SIZES
                .iter()
                .position(|value| *value == self.settings.engine.page_size)
                .unwrap_or(2),
        );
        combo_select(
            self.maximum_candidates,
            MAXIMUM_CANDIDATES
                .iter()
                .position(|value| *value == self.settings.engine.maximum_candidates)
                .unwrap_or(2),
        );
        combo_select(
            self.script_mode,
            match self.settings.engine.script_mode {
                wiretype_core::ScriptMode::Simplified => 0,
                wiretype_core::ScriptMode::Traditional => 1,
                wiretype_core::ScriptMode::All => 2,
            },
        );
        combo_select(
            self.punctuation_mode,
            match self.settings.engine.punctuation_mode {
                wiretype_core::PunctuationMode::Chinese => 0,
                wiretype_core::PunctuationMode::Ascii => 1,
            },
        );
        combo_select(
            self.page_keys,
            match self.settings.page_keys {
                PageKeyBinding::PageUpPageDown => 0,
                PageKeyBinding::MinusEquals => 1,
                PageKeyBinding::Brackets => 2,
            },
        );
        combo_select(
            self.toggle_shortcut,
            match self.settings.toggle_shortcut {
                ToggleShortcut::Control => 0,
                ToggleShortcut::Shift => 1,
                ToggleShortcut::Disabled => 2,
            },
        );
        combo_select(
            self.candidate_theme,
            match self.settings.candidate_theme {
                CandidateTheme::System => 0,
                CandidateTheme::Light => 1,
                CandidateTheme::Dark => 2,
            },
        );
        set_checked(self.learning, self.settings.engine.learning_enabled);
        set_checked(self.extended, self.settings.engine.include_extended);
        set_checked(self.proper_names, self.settings.engine.include_proper_names);
        set_checked(self.code_hints, self.settings.show_code_hints);
        set_checked(self.boundary_key, self.settings.boundary_key_enabled);
    }

    fn save_settings(&mut self) -> Result<()> {
        self.settings.engine.page_size = PAGE_SIZES[combo_index(self.page_size)?];
        self.settings.engine.maximum_candidates =
            MAXIMUM_CANDIDATES[combo_index(self.maximum_candidates)?];
        self.settings.engine.script_mode = match combo_index(self.script_mode)? {
            0 => wiretype_core::ScriptMode::Simplified,
            1 => wiretype_core::ScriptMode::Traditional,
            _ => wiretype_core::ScriptMode::All,
        };
        self.settings.engine.punctuation_mode = match combo_index(self.punctuation_mode)? {
            0 => wiretype_core::PunctuationMode::Chinese,
            _ => wiretype_core::PunctuationMode::Ascii,
        };
        self.settings.page_keys = match combo_index(self.page_keys)? {
            0 => PageKeyBinding::PageUpPageDown,
            1 => PageKeyBinding::MinusEquals,
            _ => PageKeyBinding::Brackets,
        };
        self.settings.toggle_shortcut = match combo_index(self.toggle_shortcut)? {
            0 => ToggleShortcut::Control,
            1 => ToggleShortcut::Shift,
            _ => ToggleShortcut::Disabled,
        };
        self.settings.candidate_theme = match combo_index(self.candidate_theme)? {
            0 => CandidateTheme::System,
            1 => CandidateTheme::Light,
            _ => CandidateTheme::Dark,
        };
        self.settings.engine.learning_enabled = checked(self.learning);
        self.settings.engine.include_extended = checked(self.extended);
        self.settings.engine.include_proper_names = checked(self.proper_names);
        self.settings.show_code_hints = checked(self.code_hints);
        self.settings.boundary_key_enabled = checked(self.boundary_key);
        self.settings = self.settings.clone().normalized();
        self.settings_store.save(&self.settings)?;
        self.set_status(format!(
            "设置已保存到 {}；切换应用或重新激活 WireType 后生效。",
            self.settings_store.path().display()
        ));
        Ok(())
    }

    fn reset_settings(&mut self, parent: HWND) -> Result<()> {
        if !confirm(
            parent,
            "恢复默认设置？",
            "当前文件会先保留为 settings.json.backup。",
        ) {
            return Ok(());
        }
        self.settings = self.settings_store.reset()?;
        self.load_settings_into_controls();
        self.set_status("已恢复默认设置。".to_owned());
        Ok(())
    }

    fn refresh_phrases(&mut self) -> Result<()> {
        let export: UserDataExport = serde_json::from_str(&self.user_data.export_json()?)?;
        self.phrases = export.phrases;
        unsafe {
            SendMessageW(self.phrase_list, LB_RESETCONTENT, None, None);
        }
        for phrase in &self.phrases {
            let suffix = if phrase.scheme_version == 1 {
                ""
            } else {
                "  [需复核]"
            };
            let label = format!(
                "{}    {}    音首:{}    词频:{}    v{}{}",
                phrase.text,
                phrase.code,
                phrase.initials_length,
                phrase.frequency,
                phrase.scheme_version,
                suffix
            );
            let wide = wide_null(&label);
            unsafe {
                SendMessageW(
                    self.phrase_list,
                    LB_ADDSTRING,
                    None,
                    Some(LPARAM(wide.as_ptr() as isize)),
                );
            }
        }
        self.selected_phrase = None;
        let outdated = self
            .phrases
            .iter()
            .filter(|phrase| phrase.scheme_version != 1)
            .count();
        self.set_status(if outdated == 0 {
            format!("共 {} 个用户词。", self.phrases.len())
        } else {
            format!(
                "共 {} 个用户词，其中 {outdated} 个需要复核规则版本。",
                self.phrases.len()
            )
        });
        Ok(())
    }

    fn select_phrase_from_list(&mut self) -> Result<()> {
        let index = list_index(self.phrase_list)?;
        let phrase = self
            .phrases
            .get(index)
            .cloned()
            .context("selected user phrase no longer exists")?;
        self.selected_phrase = Some(index);
        set_text(self.phrase_text, &phrase.text);
        set_text(self.phrase_code, &phrase.code);
        set_text(self.phrase_initials, &phrase.initials_length.to_string());
        set_text(self.phrase_frequency, &phrase.frequency.to_string());
        combo_select(
            self.phrase_script,
            SCRIPT_CLASSES
                .iter()
                .position(|value| *value == phrase.script_class)
                .unwrap_or(0),
        );
        Ok(())
    }

    fn clear_phrase_form(&mut self) {
        self.selected_phrase = None;
        set_text(self.phrase_text, "");
        set_text(self.phrase_code, "");
        set_text(self.phrase_initials, "1");
        set_text(self.phrase_frequency, "1");
        combo_select(self.phrase_script, 0);
    }

    fn save_phrase(&mut self, parent: HWND) -> Result<()> {
        let text = window_text(self.phrase_text)?.trim().to_owned();
        let code = window_text(self.phrase_code)?.trim().to_owned();
        ensure!(!text.is_empty(), "词语不能为空");
        ensure!(
            !code.is_empty() && code.bytes().all(|value| value.is_ascii_lowercase()),
            "编码只能包含小写英文字母 a-z"
        );
        let initials_length: usize = window_text(self.phrase_initials)?
            .trim()
            .parse()
            .context("音首长度必须是正整数")?;
        ensure!(
            initials_length > 0 && initials_length <= code.len(),
            "音首长度必须位于 1 到编码长度之间"
        );
        let frequency: i64 = window_text(self.phrase_frequency)?
            .trim()
            .parse()
            .context("基础词频必须是正整数")?;
        ensure!(frequency > 0, "基础词频必须大于 0");
        let script_class = SCRIPT_CLASSES[combo_index(self.phrase_script)?].to_owned();

        let original = self
            .selected_phrase
            .and_then(|index| self.phrases.get(index))
            .cloned();
        let conflict = self.phrases.iter().enumerate().any(|(index, phrase)| {
            phrase.text == text && phrase.code == code && Some(index) != self.selected_phrase
        });
        if conflict
            && !confirm(
                parent,
                "用户词冲突",
                "相同词语和编码已经存在。继续会覆盖现有记录。",
            )
        {
            return Ok(());
        }

        let mut phrase = original
            .clone()
            .unwrap_or_else(|| UserPhrase::new(&text, &code, initials_length));
        phrase.text = text;
        phrase.code = code;
        phrase.initials_length = initials_length;
        phrase.frequency = frequency;
        phrase.script_class = script_class;
        phrase.scheme_version = 1;
        self.user_data.upsert_phrase(phrase.clone())?;
        if let Some(original) = original {
            if original.text != phrase.text || original.code != phrase.code {
                self.user_data.delete_phrase(&original.text, &original.code);
            }
        }
        self.user_data.flush(Duration::from_secs(5))?;
        self.refresh_phrases()?;
        self.set_status(format!(
            "已保存用户词“{}”（{}）。",
            phrase.text, phrase.code
        ));
        Ok(())
    }

    fn delete_phrase(&mut self, parent: HWND) -> Result<()> {
        let index = self.selected_phrase.context("请先选择一个用户词")?;
        let phrase = self
            .phrases
            .get(index)
            .cloned()
            .context("selected user phrase no longer exists")?;
        if !confirm(
            parent,
            &format!("删除“{}”？", phrase.text),
            &format!("编码 {} 将从用户词典移除。", phrase.code),
        ) {
            return Ok(());
        }
        self.user_data.delete_phrase(&phrase.text, &phrase.code);
        self.user_data.flush(Duration::from_secs(5))?;
        self.clear_phrase_form();
        self.refresh_phrases()
    }

    fn explain_phrase(&self, parent: HWND) -> Result<()> {
        let index = self.selected_phrase.context("请先选择一个用户词")?;
        let phrase = self
            .phrases
            .get(index)
            .context("selected user phrase no longer exists")?;
        let split = phrase.initials_length.min(phrase.code.len());
        let (initials, suffix) = phrase.code.split_at(split);
        let explanation = format!(
            "词语：{}\n完整编码：{}\n音首段：{}（{} 位）\n形码/后备段：{}\n字形分类：{}\n规则版本：v{}\n\n用户词编码由你显式保存；系统词候选窗口只显示文字和完整编码。",
            phrase.text,
            phrase.code,
            initials,
            phrase.initials_length,
            if suffix.is_empty() { "无" } else { suffix },
            phrase.script_class,
            phrase.scheme_version
        );
        message_box(
            Some(parent),
            "WireType 编码解释",
            &explanation,
            MB_OK | MB_ICONINFORMATION,
        );
        Ok(())
    }

    fn migrate_phrase(&mut self, parent: HWND) -> Result<()> {
        let index = self.selected_phrase.context("请先选择一个用户词")?;
        let original = self
            .phrases
            .get(index)
            .cloned()
            .context("selected user phrase no longer exists")?;
        if original.scheme_version == 1 {
            message_box(
                Some(parent),
                "无需迁移",
                "该用户词已经使用当前规则 v1。",
                MB_OK | MB_ICONINFORMATION,
            );
            return Ok(());
        }
        let dictionary = RuntimeDictionary::open(&self.dictionary_path)
            .context("无法打开当前系统词典以计算迁移编码")?;
        let mut candidates = dictionary.candidates_for_text(&original.text);
        candidates.sort_by_key(|candidate| {
            (
                candidate.match_cost,
                !candidate.is_primary,
                candidate.stable_id,
            )
        });
        let Some(candidate) = candidates.first() else {
            message_box(
                Some(parent),
                "需要人工确认编码",
                "系统词典中没有该词。请在右侧编辑编码并保存；保存后会标记为规则 v1。",
                MB_OK | MB_ICONINFORMATION,
            );
            return Ok(());
        };
        if !confirm(
            parent,
            "迁移用户词规则版本？",
            &format!(
                "词语：{}\n旧编码：{}（v{}）\n建议新编码：{}（v1）\n解释：{}\n\n确认后只修改这一条用户词。",
                original.text,
                original.code,
                original.scheme_version,
                candidate.code,
                candidate.explanation
            ),
        ) {
            return Ok(());
        }
        let mut updated = original.clone();
        updated.code = candidate.code.clone();
        updated.initials_length = candidate.initials_length;
        updated.scheme_version = 1;
        self.user_data.upsert_phrase(updated.clone())?;
        if original.code != updated.code {
            self.user_data.delete_phrase(&original.text, &original.code);
        }
        self.user_data.flush(Duration::from_secs(5))?;
        self.refresh_phrases()?;
        self.set_status(format!(
            "已把“{}”从 v{} 迁移到 v1：{}。",
            updated.text, original.scheme_version, updated.code
        ));
        Ok(())
    }

    fn import_user_data(&mut self, parent: HWND) -> Result<()> {
        let Some(path) = choose_json_file(parent, false) else {
            return Ok(());
        };
        let json =
            fs::read_to_string(&path).with_context(|| format!("无法读取 {}", path.display()))?;
        let preview: UserDataExport = serde_json::from_str(&json)?;
        if !confirm(
            parent,
            "替换当前个人数据？",
            &format!(
                "将导入 {} 个用户词和 {} 条学习记录。当前个人数据会被整体替换。",
                preview.phrases.len(),
                preview.selections.len()
            ),
        ) {
            return Ok(());
        }
        self.user_data.import_json(&json)?;
        self.user_data.flush(Duration::from_secs(5))?;
        self.clear_phrase_form();
        self.refresh_phrases()?;
        self.set_status(format!("已从 {} 导入个人数据。", path.display()));
        Ok(())
    }

    fn export_user_data(&self, parent: HWND) -> Result<()> {
        let Some(path) = choose_json_file(parent, true) else {
            return Ok(());
        };
        self.user_data.flush(Duration::from_secs(5))?;
        let value: serde_json::Value = serde_json::from_str(&self.user_data.export_json()?)?;
        let json = serde_json::to_string_pretty(&value)?;
        fs::write(&path, json).with_context(|| format!("无法写入 {}", path.display()))?;
        self.set_status(format!("已导出个人数据到 {}。", path.display()));
        Ok(())
    }

    fn export_diagnostics(&self, parent: HWND) -> Result<()> {
        let Some(path) = choose_diagnostic_file(parent) else {
            return Ok(());
        };
        let report = write_diagnostic_report(&DiagnosticRequest {
            output_path: path.clone(),
            platform: "windows".to_owned(),
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            dictionary_path: self.dictionary_path.clone(),
            settings_path: Some(self.settings_store.path().to_owned()),
            user_data_path: Some(self.product_root.join("user-v1.sqlite3")),
            log_paths: vec![self.product_root.join("logs").join("wiretype.log")],
        })?;
        ensure!(
            !report.privacy.contains_input_text
                && !report.privacy.contains_candidate_text
                && !report.privacy.contains_user_phrase_text,
            "diagnostic privacy invariant failed"
        );
        self.set_status(format!(
            "诊断包已导出到 {}；不包含输入正文、候选或用户词文本。",
            path.display()
        ));
        Ok(())
    }

    fn clear_learning(&self, parent: HWND) -> Result<()> {
        if !confirm(parent, "清空候选学习记录？", "用户词和候选压制记录会保留。")
        {
            return Ok(());
        }
        self.user_data.clear_learning();
        self.user_data.flush(Duration::from_secs(5))?;
        self.set_status("学习记录已清空，用户词保持不变。".to_owned());
        Ok(())
    }

    fn clear_all(&mut self, parent: HWND) -> Result<()> {
        if !confirm(
            parent,
            "清空全部个人数据？",
            "会删除学习记录、用户词和候选压制记录。请先导出备份。",
        ) {
            return Ok(());
        }
        self.user_data.clear();
        self.user_data.flush(Duration::from_secs(5))?;
        self.clear_phrase_form();
        self.refresh_phrases()?;
        self.set_status("全部个人数据已清空。".to_owned());
        Ok(())
    }

    fn set_status(&self, value: impl Into<String>) {
        set_text(self.status, &value.into());
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        let create = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        unsafe {
            SetWindowLongPtrW(window, GWLP_USERDATA, create.lpCreateParams as isize);
        }
        return LRESULT(1);
    }

    let pointer = unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) } as *mut AppState;
    if !pointer.is_null() {
        let app = unsafe { &mut *pointer };
        match message {
            WM_CREATE => {
                if let Err(error) = app.create_controls(window) {
                    message_box(
                        Some(window),
                        "WireType 设置初始化失败",
                        &format!("{error:#}"),
                        MB_OK | MB_ICONERROR,
                    );
                    return LRESULT(-1);
                }
                return LRESULT(0);
            }
            WM_COMMAND => {
                let id = (wparam.0 & 0xffff) as u16;
                let notification = ((wparam.0 >> 16) & 0xffff) as u16;
                app.handle_command(window, id, notification);
                return LRESULT(0);
            }
            WM_DESTROY => {
                unsafe { PostQuitMessage(0) };
                return LRESULT(0);
            }
            WM_NCDESTROY => unsafe {
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
                drop(Box::from_raw(pointer));
            },
            _ => {}
        }
    }
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

fn child(
    parent: HWND,
    class: PCWSTR,
    text: &str,
    id: u16,
    style: WINDOW_STYLE,
    extended_style: WINDOW_EX_STYLE,
    bounds: (i32, i32, i32, i32),
) -> Result<HWND> {
    let (x, y, width, height) = bounds;
    let text = wide_null(text);
    let menu = (id != 0).then_some(HMENU(id as usize as *mut c_void));
    let control = unsafe {
        CreateWindowExW(
            extended_style,
            class,
            PCWSTR(text.as_ptr()),
            style,
            scale(x),
            scale(y),
            scale(width),
            scale(height),
            Some(parent),
            menu,
            None,
            None,
        )?
    };
    let font = unsafe { GetStockObject(DEFAULT_GUI_FONT) };
    unsafe {
        SendMessageW(
            control,
            WM_SETFONT,
            Some(WPARAM(font.0 as usize)),
            Some(LPARAM(1)),
        );
    }
    Ok(control)
}

fn heading(parent: HWND, text: &str, x: i32, y: i32, width: i32, height: i32) -> Result<()> {
    child(
        parent,
        w!("STATIC"),
        text,
        0,
        WS_CHILD | WS_VISIBLE,
        WINDOW_EX_STYLE::default(),
        (x, y, width, height),
    )?;
    Ok(())
}

fn labeled_combo(
    parent: HWND,
    label: &str,
    id: u16,
    x: i32,
    y: i32,
    choices: &[String],
) -> Result<HWND> {
    child(
        parent,
        w!("STATIC"),
        label,
        0,
        WS_CHILD | WS_VISIBLE,
        WINDOW_EX_STYLE::default(),
        (x, y + 5, 145, 24),
    )?;
    let combo = child(
        parent,
        w!("COMBOBOX"),
        "",
        id,
        WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | CBS_DROPDOWNLIST as u32),
        WINDOW_EX_STYLE::default(),
        (x + 150, y, 185, 300),
    )?;
    for choice in choices {
        let wide = wide_null(choice);
        unsafe {
            SendMessageW(
                combo,
                CB_ADDSTRING,
                None,
                Some(LPARAM(wide.as_ptr() as isize)),
            );
        }
    }
    Ok(combo)
}

fn labeled_edit(parent: HWND, label: &str, id: u16, x: i32, y: i32, numeric: bool) -> Result<HWND> {
    child(
        parent,
        w!("STATIC"),
        label,
        0,
        WS_CHILD | WS_VISIBLE,
        WINDOW_EX_STYLE::default(),
        (x, y + 4, 88, 24),
    )?;
    let mut bits = WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32;
    if numeric {
        bits |= ES_NUMBER as u32;
    }
    child(
        parent,
        w!("EDIT"),
        "",
        id,
        WINDOW_STYLE(bits),
        WS_EX_CLIENTEDGE,
        (x + 92, y, 210, 28),
    )
}

fn checkbox(parent: HWND, id: u16, text: &str, x: i32, y: i32) -> Result<HWND> {
    child(
        parent,
        w!("BUTTON"),
        text,
        id,
        WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32),
        WINDOW_EX_STYLE::default(),
        (x, y, 330, 26),
    )
}

fn button(
    parent: HWND,
    id: u16,
    text: &str,
    x: i32,
    y: i32,
    width: i32,
    kind: i32,
) -> Result<HWND> {
    child(
        parent,
        w!("BUTTON"),
        text,
        id,
        WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | kind as u32),
        WINDOW_EX_STYLE::default(),
        (x, y, width, 32),
    )
}

fn combo_select(control: HWND, index: usize) {
    unsafe {
        SendMessageW(control, CB_SETCURSEL, Some(WPARAM(index)), None);
    }
}

fn combo_index(control: HWND) -> Result<usize> {
    let value = unsafe { SendMessageW(control, CB_GETCURSEL, None, None) }.0;
    ensure!(value >= 0, "a required setting has no selected value");
    Ok(value as usize)
}

fn list_index(control: HWND) -> Result<usize> {
    let value = unsafe { SendMessageW(control, LB_GETCURSEL, None, None) }.0;
    ensure!(value >= 0, "请先选择一个用户词");
    Ok(value as usize)
}

fn set_checked(control: HWND, value: bool) {
    let state = if value { BST_CHECKED } else { BST_UNCHECKED };
    unsafe {
        SendMessageW(control, BM_SETCHECK, Some(WPARAM(state.0 as usize)), None);
    }
}

fn checked(control: HWND) -> bool {
    unsafe { SendMessageW(control, BM_GETCHECK, None, None).0 == BST_CHECKED.0 as isize }
}

fn window_text(control: HWND) -> Result<String> {
    let length = unsafe { GetWindowTextLengthW(control) };
    ensure!(length >= 0, "cannot read text field length");
    let mut buffer = vec![0u16; length as usize + 1];
    let read = unsafe { GetWindowTextW(control, &mut buffer) };
    ensure!(read >= 0, "cannot read text field");
    Ok(String::from_utf16_lossy(&buffer[..read as usize]))
}

fn set_text(control: HWND, value: &str) {
    let wide = wide_null(value);
    unsafe {
        let _ = SetWindowTextW(control, PCWSTR(wide.as_ptr()));
    }
}

fn choose_json_file(owner: HWND, save: bool) -> Option<PathBuf> {
    choose_json_file_named(
        owner,
        save,
        "wiretype-user-data.json",
        if save {
            "导出 WireType 用户数据"
        } else {
            "导入 WireType 用户数据"
        },
    )
}

fn choose_diagnostic_file(owner: HWND) -> Option<PathBuf> {
    choose_json_file_named(
        owner,
        true,
        "wiretype-diagnostics.json",
        "导出 WireType 隐私安全诊断包",
    )
}

fn choose_json_file_named(
    owner: HWND,
    save: bool,
    default_file_name: &str,
    dialog_title: &str,
) -> Option<PathBuf> {
    let mut buffer = vec![0u16; 32_768];
    if save {
        let default_name: Vec<u16> = default_file_name.encode_utf16().collect();
        buffer[..default_name.len()].copy_from_slice(&default_name);
    }
    let filter: Vec<u16> = "JSON 文件\0*.json\0所有文件\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title = wide_null(dialog_title);
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buffer.as_mut_ptr()),
        nMaxFile: buffer.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_EXPLORER
            | OFN_PATHMUSTEXIST
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        lpstrDefExt: w!("json"),
        ..OPENFILENAMEW::default()
    };
    let accepted = unsafe {
        if save {
            GetSaveFileNameW(&mut dialog)
        } else {
            GetOpenFileNameW(&mut dialog)
        }
    };
    if !accepted.as_bool() {
        return None;
    }
    let length = buffer.iter().position(|value| *value == 0).unwrap_or(0);
    Some(PathBuf::from(OsString::from_wide(&buffer[..length])))
}

fn confirm(owner: HWND, title: &str, message: &str) -> bool {
    message_box(Some(owner), title, message, MB_YESNO | MB_ICONWARNING) == IDYES
}

fn show_tutorial(owner: HWND) {
    let tutorial = "1. 先输入每个字的拼音首字母：银行 yh、重庆 cq、音乐 yy。\n\n2. 候选出现即可选择，不必输入完整码；常用 2～4 字词通常再补 0～2 个形码。\n\n3. 音首输完后，形码可以只输入记得的部件音；只要顺序不变，中间字母可以跳过。候选只显示文字和完整编码。\n\n4. 不知道某一位时输入 u；u 只匹配一个字符位置。\n\n5. 数字键选候选，方向键移动，Space 上屏，Escape 取消。\n\n隐私：设置、词典和学习记录默认都保存在本机。";
    message_box(
        Some(owner),
        "WireType 三分钟教程",
        tutorial,
        MB_OK | MB_ICONINFORMATION,
    );
}

fn message_box(
    owner: Option<HWND>,
    title: &str,
    message: &str,
    style: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE,
) -> windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_RESULT {
    let title = wide_null(title);
    let message = wide_null(message);
    unsafe {
        MessageBoxW(
            owner,
            PCWSTR(message.as_ptr()),
            PCWSTR(title.as_ptr()),
            style,
        )
    }
}

fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn scale(value: i32) -> i32 {
    let dpi = unsafe { GetDpiForSystem() }.max(96);
    value.saturating_mul(dpi as i32) / 96
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_strings_are_terminated() {
        assert_eq!(wide_null("WireType").last(), Some(&0));
    }

    #[test]
    fn settings_choices_cover_defaults() {
        let settings = ProductSettings::default();
        assert!(PAGE_SIZES.contains(&settings.engine.page_size));
        assert!(MAXIMUM_CANDIDATES.contains(&settings.engine.maximum_candidates));
    }
}
