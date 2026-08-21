use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::ptr;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, HINSTANCE, HMODULE,
    LPARAM, S_FALSE, WPARAM,
};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::System::LibraryLoader::DisableThreadLibraryCalls;
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VIRTUAL_KEY, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END,
    VK_ESCAPE, VK_HOME, VK_LCONTROL, VK_LEFT, VK_LSHIFT, VK_LWIN, VK_MENU, VK_NEXT, VK_OEM_1,
    VK_OEM_2, VK_OEM_4, VK_OEM_5, VK_OEM_6, VK_OEM_7, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD,
    VK_OEM_PLUS, VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RSHIFT, VK_RWIN, VK_SHIFT,
    VK_SPACE, VK_UP,
};
use windows::Win32::UI::TextServices::{
    ITfComposition, ITfCompositionSink, ITfContext, ITfContextComposition, ITfDocumentMgr,
    ITfEditSession, ITfEditSession_Impl, ITfKeyEventSink, ITfKeyEventSink_Impl, ITfKeystrokeMgr,
    ITfSource, ITfTextInputProcessor_Impl, ITfTextInputProcessorEx, ITfTextInputProcessorEx_Impl,
    ITfThreadMgr, ITfThreadMgrEventSink, ITfThreadMgrEventSink_Impl, TF_AE_NONE, TF_ANCHOR_END,
    TF_ANCHOR_START, TF_DEFAULT_SELECTION, TF_ES_READWRITE, TF_ES_SYNC, TF_SELECTION,
    TF_SELECTIONSTYLE,
};
use windows::core::{
    BOOL, ComObject, Error, GUID, HRESULT, IUnknown, IUnknownImpl, Interface, Ref, Result,
    implement,
};
use wiretype_core::{
    EngineEvent, EngineSession, EngineSettings, EngineUpdate, Key, KeyEvent, KeyModifiers,
};
use wiretype_settings::{PageKeyBinding, ProductSettings, ToggleShortcut};

use crate::candidate_window::CandidateWindow;
use crate::runtime::CandidateBackend;

pub const CLSID_WIRETYPE_TEXT_SERVICE: GUID =
    GUID::from_u128(0x3708a0ac_c1ff_4ea9_88d9_c44866503259);
pub const GUID_WIRETYPE_LANGUAGE_PROFILE: GUID =
    GUID::from_u128(0xeb167c71_aa00_4e35_8c07_6b676f4b6816);

static MODULE_HANDLE: AtomicUsize = AtomicUsize::new(0);
static LIVE_OBJECTS: AtomicU32 = AtomicU32::new(0);
static SERVER_LOCKS: AtomicU32 = AtomicU32::new(0);

#[implement(IClassFactory)]
struct ClassFactory;

impl ClassFactory {
    fn new() -> Self {
        LIVE_OBJECTS.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for ClassFactory {
    fn drop(&mut self) {
        LIVE_OBJECTS.fetch_sub(1, Ordering::Release);
    }
}

impl IClassFactory_Impl for ClassFactory_Impl {
    fn CreateInstance(
        &self,
        punkouter: Ref<IUnknown>,
        riid: *const GUID,
        ppvobject: *mut *mut c_void,
    ) -> Result<()> {
        if !punkouter.is_null() {
            return Err(Error::from_hresult(CLASS_E_NOAGGREGATION));
        }
        if riid.is_null() || ppvobject.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        unsafe {
            ppvobject.write(ptr::null_mut());
        }
        let service: IUnknown = ComObject::new(TextService::new()).into_interface();
        unsafe { service.query(riid, ppvobject).ok() }
    }

    fn LockServer(&self, flock: BOOL) -> Result<()> {
        if flock.as_bool() {
            SERVER_LOCKS.fetch_add(1, Ordering::Relaxed);
        } else {
            let _ = SERVER_LOCKS.fetch_update(Ordering::Release, Ordering::Relaxed, |value| {
                Some(value.saturating_sub(1))
            });
        }
        Ok(())
    }
}

struct ServiceState {
    thread_manager: Option<ITfThreadMgr>,
    thread_manager_sink_cookie: Option<u32>,
    client_id: u32,
    backend: Option<std::sync::Arc<CandidateBackend>>,
    product_settings: ProductSettings,
    session: EngineSession,
    composition: Option<ITfComposition>,
    candidate_window: Option<CandidateWindow>,
    active_context: Option<ITfContext>,
    modifier_tap: Option<ToggleShortcut>,
}

impl Default for ServiceState {
    fn default() -> Self {
        Self {
            thread_manager: None,
            thread_manager_sink_cookie: None,
            client_id: 0,
            backend: None,
            product_settings: ProductSettings::default(),
            session: EngineSession::new(EngineSettings::default()),
            composition: None,
            candidate_window: None,
            active_context: None,
            modifier_tap: None,
        }
    }
}

#[implement(ITfTextInputProcessorEx, ITfKeyEventSink, ITfThreadMgrEventSink)]
struct TextService {
    state: Rc<RefCell<ServiceState>>,
}

impl TextService {
    fn new() -> Self {
        LIVE_OBJECTS.fetch_add(1, Ordering::Relaxed);
        Self {
            state: Rc::new(RefCell::new(ServiceState::default())),
        }
    }
}

impl Drop for TextService {
    fn drop(&mut self) {
        LIVE_OBJECTS.fetch_sub(1, Ordering::Release);
    }
}

impl TextService_Impl {
    fn activate(&self, thread_manager: Ref<ITfThreadMgr>, client_id: u32) -> Result<()> {
        let thread_manager = thread_manager.ok()?.clone();
        let module = HMODULE(MODULE_HANDLE.load(Ordering::Acquire) as *mut c_void);
        let backend = crate::runtime::backend(module)?;
        let product_settings = crate::runtime::settings();
        let keystroke_manager: ITfKeystrokeMgr = thread_manager.cast()?;
        let sink: ITfKeyEventSink = self.to_interface();
        unsafe {
            keystroke_manager.AdviseKeyEventSink(client_id, &sink, true)?;
        }
        let source: ITfSource = thread_manager.cast()?;
        let thread_sink: ITfThreadMgrEventSink = self.to_interface();
        let thread_manager_sink_cookie =
            match unsafe { source.AdviseSink(&ITfThreadMgrEventSink::IID, &thread_sink) } {
                Ok(cookie) => cookie,
                Err(error) => {
                    unsafe {
                        let _ = keystroke_manager.UnadviseKeyEventSink(client_id);
                    }
                    return Err(error);
                }
            };
        let mut state = self.state.borrow_mut();
        state.thread_manager = Some(thread_manager);
        state.thread_manager_sink_cookie = Some(thread_manager_sink_cookie);
        state.client_id = client_id;
        state.backend = Some(backend.clone());
        state.product_settings = product_settings.clone();
        state.session = EngineSession::new(product_settings.engine);
        state.modifier_tap = None;
        state
            .session
            .handle_event(EngineEvent::FocusIn, backend.as_ref());
        crate::diagnostics::log("text_service activated");
        Ok(())
    }

    fn deactivate(&self) -> Result<()> {
        let active_context = self.state.borrow().active_context.clone();
        if let Some(context) = active_context {
            let _ = self.request_event(&context, EngineEvent::FocusOut);
        }

        let (thread_manager, thread_manager_sink_cookie, client_id) = {
            let mut state = self.state.borrow_mut();
            (
                state.thread_manager.take(),
                state.thread_manager_sink_cookie.take(),
                std::mem::take(&mut state.client_id),
            )
        };
        if let Some(thread_manager) = thread_manager {
            if let Some(cookie) = thread_manager_sink_cookie {
                if let Ok(source) = thread_manager.cast::<ITfSource>() {
                    unsafe {
                        let _ = source.UnadviseSink(cookie);
                    }
                }
            }
            if let Ok(keystroke_manager) = thread_manager.cast::<ITfKeystrokeMgr>() {
                unsafe {
                    keystroke_manager.UnadviseKeyEventSink(client_id)?;
                }
            }
        }
        let mut state = self.state.borrow_mut();
        state.backend = None;
        state.composition = None;
        state.candidate_window = None;
        state.active_context = None;
        state.modifier_tap = None;
        crate::diagnostics::log("text_service deactivated");
        Ok(())
    }

    fn request_event(&self, context: &ITfContext, event: EngineEvent) -> Result<()> {
        let client_id = self.state.borrow().client_id;
        if client_id == 0 {
            return Err(Error::new(E_FAIL, "WireType is not activated"));
        }
        let edit_session: ITfEditSession = ComObject::new(EngineEditSession::new(
            Rc::clone(&self.state),
            context.clone(),
            event,
        ))
        .into_interface();
        let session_status = unsafe {
            context.RequestEditSession(client_id, &edit_session, TF_ES_SYNC | TF_ES_READWRITE)?
        };
        session_status.ok()
    }
}

impl ITfTextInputProcessor_Impl for TextService_Impl {
    fn Activate(&self, ptim: Ref<ITfThreadMgr>, tid: u32) -> Result<()> {
        self.activate(ptim, tid)
    }

    fn Deactivate(&self) -> Result<()> {
        self.deactivate()
    }
}

impl ITfTextInputProcessorEx_Impl for TextService_Impl {
    fn ActivateEx(&self, ptim: Ref<ITfThreadMgr>, tid: u32, _dwflags: u32) -> Result<()> {
        self.activate(ptim, tid)
    }
}

impl ITfKeyEventSink_Impl for TextService_Impl {
    fn OnSetFocus(&self, _fforeground: BOOL) -> Result<()> {
        Ok(())
    }

    fn OnTestKeyDown(
        &self,
        _pic: Ref<ITfContext>,
        wparam: WPARAM,
        _lparam: LPARAM,
    ) -> Result<BOOL> {
        let (settings, boundary_active, modifier_key) = {
            let mut state = self.state.borrow_mut();
            let shortcut = state.product_settings.toggle_shortcut;
            let modifier_key =
                note_modifier_tap_key_down(&mut state.modifier_tap, wparam, shortcut);
            (
                state.product_settings.clone(),
                state.product_settings.boundary_key_enabled
                    && !state.session.raw_input().is_empty(),
                modifier_key,
            )
        };
        if modifier_key {
            return Ok(false.into());
        }
        let Some(event) = key_event(wparam, settings.page_keys, boundary_active) else {
            return Ok(false.into());
        };
        Ok(self.state.borrow().session.would_handle_key(event).into())
    }

    fn OnTestKeyUp(&self, _pic: Ref<ITfContext>, wparam: WPARAM, _lparam: LPARAM) -> Result<BOOL> {
        let mut state = self.state.borrow_mut();
        let shortcut = state.product_settings.toggle_shortcut;
        let should_toggle = modifier_tap_should_toggle(state.modifier_tap, wparam, shortcut);
        if is_modifier_tap_key(wparam, shortcut) && !should_toggle {
            state.modifier_tap = None;
        }
        Ok(should_toggle.into())
    }

    fn OnKeyDown(&self, pic: Ref<ITfContext>, wparam: WPARAM, _lparam: LPARAM) -> Result<BOOL> {
        let (settings, boundary_active, modifier_key) = {
            let mut state = self.state.borrow_mut();
            let shortcut = state.product_settings.toggle_shortcut;
            let modifier_key =
                note_modifier_tap_key_down(&mut state.modifier_tap, wparam, shortcut);
            (
                state.product_settings.clone(),
                state.product_settings.boundary_key_enabled
                    && !state.session.raw_input().is_empty(),
                modifier_key,
            )
        };
        if modifier_key {
            return Ok(false.into());
        }
        let Some(event) = key_event(wparam, settings.page_keys, boundary_active) else {
            return Ok(false.into());
        };
        if !self.state.borrow().session.would_handle_key(event) {
            return Ok(false.into());
        }
        let context = pic.ok()?.clone();
        self.request_event(&context, EngineEvent::Key { event })?;
        self.state.borrow_mut().active_context = Some(context);
        Ok(true.into())
    }

    fn OnKeyUp(&self, pic: Ref<ITfContext>, wparam: WPARAM, _lparam: LPARAM) -> Result<BOOL> {
        let should_toggle = {
            let mut state = self.state.borrow_mut();
            let shortcut = state.product_settings.toggle_shortcut;
            let should_toggle = modifier_tap_should_toggle(state.modifier_tap, wparam, shortcut);
            state.modifier_tap = None;
            should_toggle
        };
        if !should_toggle {
            return Ok(false.into());
        }
        let context = pic.ok()?.clone();
        self.request_event(&context, EngineEvent::ToggleInputMode)?;
        self.state.borrow_mut().active_context = Some(context);
        Ok(true.into())
    }

    fn OnPreservedKey(&self, _pic: Ref<ITfContext>, _rguid: *const GUID) -> Result<BOOL> {
        Ok(false.into())
    }
}

impl ITfThreadMgrEventSink_Impl for TextService_Impl {
    fn OnInitDocumentMgr(&self, _pdim: Ref<ITfDocumentMgr>) -> Result<()> {
        Ok(())
    }

    fn OnUninitDocumentMgr(&self, _pdim: Ref<ITfDocumentMgr>) -> Result<()> {
        self.cancel_active_context();
        Ok(())
    }

    fn OnSetFocus(
        &self,
        pdimfocus: Ref<ITfDocumentMgr>,
        _pdimprevfocus: Ref<ITfDocumentMgr>,
    ) -> Result<()> {
        self.cancel_active_context();
        if !pdimfocus.is_null() {
            let context = unsafe { pdimfocus.ok()?.GetTop()? };
            self.focus_context(context);
        }
        Ok(())
    }

    fn OnPushContext(&self, pic: Ref<ITfContext>) -> Result<()> {
        self.cancel_active_context();
        if !pic.is_null() {
            self.focus_context(pic.ok()?.clone());
        }
        Ok(())
    }

    fn OnPopContext(&self, pic: Ref<ITfContext>) -> Result<()> {
        if !pic.is_null() {
            let popped = pic.ok()?;
            let is_active = self
                .state
                .borrow()
                .active_context
                .as_ref()
                .is_some_and(|active| active.as_raw() == popped.as_raw());
            if is_active {
                self.cancel_active_context();
            }
        }
        Ok(())
    }
}

impl TextService_Impl {
    fn cancel_active_context(&self) {
        let context = self.state.borrow().active_context.clone();
        if let Some(context) = context {
            if self.request_event(&context, EngineEvent::FocusOut).is_err() {
                let mut state = self.state.borrow_mut();
                if let Some(window) = &state.candidate_window {
                    window.hide();
                }
                state.composition = None;
            }
        }
        self.state.borrow_mut().active_context = None;
    }

    fn focus_context(&self, context: ITfContext) {
        let product_settings = crate::runtime::settings();
        let mut state = self.state.borrow_mut();
        if state.product_settings != product_settings {
            state.product_settings = product_settings.clone();
            state.session = EngineSession::new(product_settings.engine);
            state.modifier_tap = None;
            crate::diagnostics::log("settings reloaded");
        }
        if let Some(backend) = state.backend.clone() {
            state
                .session
                .handle_event(EngineEvent::FocusIn, backend.as_ref());
        }
        state.active_context = Some(context);
    }
}

#[implement(ITfEditSession)]
struct EngineEditSession {
    state: Rc<RefCell<ServiceState>>,
    context: ITfContext,
    event: EngineEvent,
}

impl EngineEditSession {
    fn new(state: Rc<RefCell<ServiceState>>, context: ITfContext, event: EngineEvent) -> Self {
        LIVE_OBJECTS.fetch_add(1, Ordering::Relaxed);
        Self {
            state,
            context,
            event,
        }
    }
}

impl Drop for EngineEditSession {
    fn drop(&mut self) {
        LIVE_OBJECTS.fetch_sub(1, Ordering::Release);
    }
}

impl ITfEditSession_Impl for EngineEditSession_Impl {
    fn DoEditSession(&self, ec: u32) -> Result<()> {
        let refresh_surrounding_text = matches!(&self.event, EngineEvent::Key { .. })
            && self.state.borrow().session.raw_input().is_empty();
        let surrounding_text = refresh_surrounding_text
            .then(|| surrounding_text_before_selection(&self.context, ec).ok())
            .flatten();
        let (previous_session, update, previous_composition, candidate_window, product_settings) = {
            let mut state = self.state.borrow_mut();
            let backend = state
                .backend
                .clone()
                .ok_or_else(|| Error::new(E_FAIL, "WireType runtime is unavailable"))?;
            let previous_session = state.session.clone();
            if let Some(text) = surrounding_text {
                state
                    .session
                    .handle_event(EngineEvent::SetSurroundingText { text }, backend.as_ref());
            }
            let update = state
                .session
                .handle_event(self.event.clone(), backend.as_ref());
            let previous_composition = state.composition.take();
            let candidate_window = state.candidate_window.take();
            let product_settings = state.product_settings.clone();
            (
                previous_session,
                update,
                previous_composition,
                candidate_window,
                product_settings,
            )
        };

        match apply_document_update(&self.context, ec, &update, previous_composition.clone()) {
            Ok(composition) => {
                let module = HINSTANCE(MODULE_HANDLE.load(Ordering::Acquire) as *mut c_void);
                let mut candidate_window = candidate_window;
                if update.candidate_window_visible {
                    if candidate_window.is_none() {
                        let owner = unsafe { self.context.GetActiveView()?.GetWnd()? };
                        candidate_window = CandidateWindow::create(
                            owner,
                            module,
                            product_settings.candidate_theme,
                        )
                        .ok();
                    }
                    if let Some(window) = &candidate_window {
                        if let Err(error) = window.update(
                            &self.context,
                            ec,
                            composition.as_ref(),
                            &update,
                            product_settings.candidate_theme,
                            product_settings.show_code_hints,
                        ) {
                            crate::diagnostics::log(format!(
                                "candidate_window update_failed hresult={:#010x}",
                                error.code().0 as u32
                            ));
                        }
                    }
                } else if let Some(window) = &candidate_window {
                    window.hide();
                }
                let mut state = self.state.borrow_mut();
                state.composition = composition;
                state.candidate_window = candidate_window;
                if std::env::var_os("WIRETYPE_DIAGNOSTICS").is_some() {
                    crate::diagnostics::log(format!(
                        "key handled={} preedit_length={} candidates={} commit_length={}",
                        update.handled,
                        update.preedit.text.chars().count(),
                        update.total_candidates,
                        update
                            .commit_text
                            .as_ref()
                            .map_or(0, |text| text.chars().count())
                    ));
                }
                Ok(())
            }
            Err(error) => {
                let mut state = self.state.borrow_mut();
                state.session = previous_session;
                state.composition = previous_composition;
                state.candidate_window = candidate_window;
                Err(error)
            }
        }
    }
}

fn apply_document_update(
    context: &ITfContext,
    edit_cookie: u32,
    update: &EngineUpdate,
    composition: Option<ITfComposition>,
) -> Result<Option<ITfComposition>> {
    if let Some(commit_text) = &update.commit_text {
        let text: Vec<u16> = commit_text.encode_utf16().collect();
        if let Some(composition) = composition {
            let range = unsafe { composition.GetRange()? };
            unsafe {
                range.SetText(edit_cookie, 0, &text)?;
            }
            let caret = unsafe { range.Clone()? };
            unsafe {
                caret.Collapse(edit_cookie, TF_ANCHOR_END)?;
                composition.EndComposition(edit_cookie)?;
            }
            set_selection(context, edit_cookie, caret)?;
        } else {
            let range = get_selection_range(context, edit_cookie)?;
            unsafe {
                range.SetText(edit_cookie, 0, &text)?;
                range.Collapse(edit_cookie, TF_ANCHOR_END)?;
            }
            set_selection(context, edit_cookie, range)?;
        }
        return Ok(None);
    }

    if update.composition_visible {
        let composition = match composition {
            Some(composition) => composition,
            None => {
                let range = get_selection_range(context, edit_cookie)?;
                let context_composition: ITfContextComposition = context.cast()?;
                unsafe {
                    context_composition.StartComposition(
                        edit_cookie,
                        &range,
                        None::<&ITfCompositionSink>,
                    )?
                }
            }
        };
        let range = unsafe { composition.GetRange()? };
        let text: Vec<u16> = update.preedit.text.encode_utf16().collect();
        unsafe {
            range.SetText(edit_cookie, 0, &text)?;
        }
        let caret_offset = update.preedit.text[..update.preedit.caret]
            .encode_utf16()
            .count() as i32;
        let caret = unsafe { range.Clone()? };
        unsafe {
            caret.Collapse(edit_cookie, TF_ANCHOR_START)?;
        }
        if caret_offset > 0 {
            let mut shifted = 0;
            unsafe {
                caret.ShiftEnd(edit_cookie, caret_offset, &mut shifted, ptr::null())?;
                caret.Collapse(edit_cookie, TF_ANCHOR_END)?;
            }
        }
        set_selection(context, edit_cookie, caret)?;
        return Ok(Some(composition));
    }

    if let Some(composition) = composition {
        let range = unsafe { composition.GetRange()? };
        let caret = unsafe { range.Clone()? };
        unsafe {
            range.SetText(edit_cookie, 0, &[])?;
            caret.Collapse(edit_cookie, TF_ANCHOR_START)?;
            composition.EndComposition(edit_cookie)?;
        }
        set_selection(context, edit_cookie, caret)?;
    }
    Ok(None)
}

pub(crate) fn get_selection_range(
    context: &ITfContext,
    edit_cookie: u32,
) -> Result<windows::Win32::UI::TextServices::ITfRange> {
    let mut selection = [TF_SELECTION::default()];
    let mut fetched = 0;
    unsafe {
        context.GetSelection(
            edit_cookie,
            TF_DEFAULT_SELECTION,
            &mut selection,
            &mut fetched,
        )?;
    }
    if fetched != 1 {
        return Err(Error::new(E_FAIL, "TSF context returned no selection"));
    }
    unsafe { ManuallyDrop::take(&mut selection[0].range) }
        .ok_or_else(|| Error::new(E_FAIL, "TSF selection has no range"))
}

fn surrounding_text_before_selection(context: &ITfContext, edit_cookie: u32) -> Result<String> {
    const UTF16_LIMIT: usize = 64;
    let range = get_selection_range(context, edit_cookie)?;
    unsafe {
        range.Collapse(edit_cookie, TF_ANCHOR_START)?;
    }
    let mut shifted = 0;
    unsafe {
        range.ShiftStart(
            edit_cookie,
            -(UTF16_LIMIT as i32),
            &mut shifted,
            ptr::null(),
        )?;
    }
    let mut buffer = [0u16; UTF16_LIMIT];
    let mut length = 0;
    unsafe {
        range.GetText(edit_cookie, 0, &mut buffer, &mut length)?;
    }
    Ok(String::from_utf16_lossy(
        &buffer[..usize::try_from(length)
            .unwrap_or(UTF16_LIMIT)
            .min(UTF16_LIMIT)],
    ))
}

fn set_selection(
    context: &ITfContext,
    edit_cookie: u32,
    range: windows::Win32::UI::TextServices::ITfRange,
) -> Result<()> {
    let mut selection = TF_SELECTION {
        range: ManuallyDrop::new(Some(range)),
        style: TF_SELECTIONSTYLE {
            ase: TF_AE_NONE,
            fInterimChar: false.into(),
        },
    };
    let result = unsafe { context.SetSelection(edit_cookie, std::slice::from_ref(&selection)) };
    unsafe {
        ManuallyDrop::drop(&mut selection.range);
    }
    result
}

fn key_event(wparam: WPARAM, page_keys: PageKeyBinding, boundary_active: bool) -> Option<KeyEvent> {
    let virtual_key = VIRTUAL_KEY(u16::try_from(wparam.0).ok()?);
    let modifiers = current_modifiers();
    let shift = modifiers.shift;
    let plain = !shift && !modifiers.control && !modifiers.alt && !modifiers.command;
    let key = match virtual_key {
        VK_BACK => Key::Backspace,
        VK_DELETE => Key::Delete,
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_HOME => Key::Home,
        VK_END => Key::End,
        VK_UP => Key::Up,
        VK_DOWN => Key::Down,
        VK_PRIOR if page_keys == PageKeyBinding::PageUpPageDown => Key::PageUp,
        VK_NEXT if page_keys == PageKeyBinding::PageUpPageDown => Key::PageDown,
        VK_OEM_MINUS if plain && page_keys == PageKeyBinding::MinusEquals => Key::PageUp,
        VK_OEM_PLUS if plain && page_keys == PageKeyBinding::MinusEquals => Key::PageDown,
        VK_OEM_4 if plain && page_keys == PageKeyBinding::Brackets => Key::PageUp,
        VK_OEM_6 if plain && page_keys == PageKeyBinding::Brackets => Key::PageDown,
        VK_ESCAPE => Key::Escape,
        VK_SPACE => Key::Space,
        VK_RETURN => Key::Enter,
        key if (b'A' as u16..=b'Z' as u16).contains(&key.0) => {
            Key::Character(char::from_u32(u32::from(key.0))?)
        }
        key if (b'0' as u16..=b'9' as u16).contains(&key.0) => {
            let character = match (key.0, shift) {
                (value, false) => char::from_u32(u32::from(value))?,
                (0x31, true) => '!',
                (0x39, true) => '(',
                (0x30, true) => ')',
                _ => return None,
            };
            Key::Character(character)
        }
        VK_OEM_COMMA => Key::Character(if shift { '<' } else { ',' }),
        VK_OEM_PERIOD => Key::Character(if shift { '>' } else { '.' }),
        VK_OEM_1 => Key::Character(if shift { ':' } else { ';' }),
        VK_OEM_2 if shift => Key::Character('?'),
        VK_OEM_4 if !shift => Key::Character('['),
        VK_OEM_5 if !shift => Key::Character('\\'),
        VK_OEM_6 if !shift => Key::Character(']'),
        VK_OEM_7 if plain && boundary_active => Key::Boundary,
        VK_OEM_7 => Key::Character(if shift { '"' } else { '\'' }),
        _ => return None,
    };
    Some(KeyEvent { key, modifiers })
}

fn is_modifier_tap_key(wparam: WPARAM, shortcut: ToggleShortcut) -> bool {
    let Ok(value) = u16::try_from(wparam.0) else {
        return false;
    };
    let key = VIRTUAL_KEY(value);
    match shortcut {
        ToggleShortcut::Control => key == VK_CONTROL || key == VK_LCONTROL || key == VK_RCONTROL,
        ToggleShortcut::Shift => key == VK_SHIFT || key == VK_LSHIFT || key == VK_RSHIFT,
        ToggleShortcut::Disabled => false,
    }
}

fn note_modifier_tap_key_down(
    tracked: &mut Option<ToggleShortcut>,
    wparam: WPARAM,
    shortcut: ToggleShortcut,
) -> bool {
    if !is_modifier_tap_key(wparam, shortcut) {
        *tracked = None;
        return false;
    }
    let modifiers = current_modifiers();
    let no_other_modifiers = match shortcut {
        ToggleShortcut::Control => !modifiers.shift && !modifiers.alt && !modifiers.command,
        ToggleShortcut::Shift => !modifiers.control && !modifiers.alt && !modifiers.command,
        ToggleShortcut::Disabled => false,
    };
    if tracked.is_none() && no_other_modifiers {
        *tracked = Some(shortcut);
    } else {
        *tracked = None;
    }
    true
}

fn modifier_tap_should_toggle(
    tracked: Option<ToggleShortcut>,
    wparam: WPARAM,
    shortcut: ToggleShortcut,
) -> bool {
    tracked == Some(shortcut) && is_modifier_tap_key(wparam, shortcut)
}

fn current_modifiers() -> KeyModifiers {
    KeyModifiers {
        shift: key_down(VK_SHIFT),
        control: key_down(VK_CONTROL),
        alt: key_down(VK_MENU),
        command: key_down(VK_LWIN) || key_down(VK_RWIN),
        caps_lock: key_toggled(VK_CAPITAL),
    }
}

fn key_down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(i32::from(key.0)) < 0 }
}

fn key_toggled(key: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(i32::from(key.0)) & 1 != 0 }
}

#[unsafe(no_mangle)]
/// Windows loader entry point.
///
/// # Safety
/// The operating system must supply a valid module handle and loader-event
/// arguments according to the `DllMain` ABI.
pub unsafe extern "system" fn DllMain(
    instance: HINSTANCE,
    reason: u32,
    _reserved: *mut c_void,
) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        MODULE_HANDLE.store(instance.0 as usize, Ordering::Release);
        unsafe {
            let _ = DisableThreadLibraryCalls(instance.into());
        }
    }
    true.into()
}

#[unsafe(no_mangle)]
/// Returns the WireType COM class factory for the requested interface.
///
/// # Safety
/// All pointer arguments must follow the COM `DllGetClassObject` contract;
/// `ppv` must be writable when non-null.
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if rclsid.is_null() || riid.is_null() || ppv.is_null() {
        return E_POINTER;
    }
    unsafe {
        ppv.write(ptr::null_mut());
    }
    if unsafe { *rclsid } != CLSID_WIRETYPE_TEXT_SERVICE {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory: IClassFactory = ComObject::new(ClassFactory::new()).into_interface();
    unsafe { factory.query(riid, ppv) }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if LIVE_OBJECTS.load(Ordering::Acquire) == 0 && SERVER_LOCKS.load(Ordering::Acquire) == 0 {
        HRESULT(0)
    } else {
        S_FALSE
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllRegisterServer() -> HRESULT {
    match std::panic::catch_unwind(|| {
        let module = HMODULE(MODULE_HANDLE.load(Ordering::Acquire) as *mut c_void);
        crate::registration::register(module)
    }) {
        Ok(Ok(())) => HRESULT(0),
        Ok(Err(error)) => error.code(),
        Err(_) => E_FAIL,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllUnregisterServer() -> HRESULT {
    match std::panic::catch_unwind(crate::registration::unregister) {
        Ok(Ok(())) => HRESULT(0),
        Ok(Err(error)) => error.code(),
        Err(_) => E_FAIL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_stable_and_distinct() {
        assert_ne!(CLSID_WIRETYPE_TEXT_SERVICE, GUID_WIRETYPE_LANGUAGE_PROFILE);
        assert_ne!(CLSID_WIRETYPE_TEXT_SERVICE, GUID::zeroed());
        assert_ne!(GUID_WIRETYPE_LANGUAGE_PROFILE, GUID::zeroed());
    }
}
