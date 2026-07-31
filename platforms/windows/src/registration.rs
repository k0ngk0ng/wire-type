use std::env;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::slice;

use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, HMODULE, RPC_E_CHANGED_MODE,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
};
use windows::Win32::UI::TextServices::{
    CLSID_TF_CategoryMgr, CLSID_TF_InputProcessorProfiles, GUID_TFCAT_TIP_KEYBOARD, ITfCategoryMgr,
    ITfInputProcessorProfiles,
};
use windows::core::{Error, HRESULT, PCWSTR, Result};
use wiretype_dictionary::DictionaryStore;

use crate::tsf::{CLSID_WIRETYPE_TEXT_SERVICE, GUID_WIRETYPE_LANGUAGE_PROFILE};

const SIMPLIFIED_CHINESE_LANGID: u16 = 0x0804;
const SERVICE_DESCRIPTION: &str = "WireType 中文输入法";
const CLSID_TEXT: &str = "{3708A0AC-C1FF-4EA9-88D9-C44866503259}";

pub(crate) fn register(module: HMODULE) -> Result<()> {
    let module_path = module_path(module)?;
    install_runtime_dictionary(module)?;
    register_com_class(&module_path)?;
    let result = register_tsf(&module_path);
    if result.is_err() {
        let _ = unregister_tsf();
        let _ = unregister_com_class();
    }
    result
}

fn install_runtime_dictionary(module: HMODULE) -> Result<()> {
    let module_file = module_file_path(module)?;
    let bundled = module_file
        .parent()
        .ok_or_else(|| {
            Error::new(
                HRESULT::from_win32(3),
                "WireType DLL has no parent directory",
            )
        })?
        .join("wiretype-v1.wtd");
    let local_app_data = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .ok_or_else(|| Error::new(HRESULT::from_win32(3), "LOCALAPPDATA is unavailable"))?;
    let store = DictionaryStore::new(local_app_data.join("WireType").join("dictionaries"));
    store
        .install(&bundled)
        .map_err(|error| Error::new(HRESULT::from_win32(13), error.to_string()))?;
    crate::diagnostics::log("dictionary installed");
    Ok(())
}

pub(crate) fn unregister() -> Result<()> {
    let _ = unregister_tsf();
    unregister_com_class()
}

fn register_tsf(module_path: &[u16]) -> Result<()> {
    let _com = ComInitialization::new()?;
    let profiles: ITfInputProcessorProfiles =
        unsafe { CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)? };
    unsafe {
        profiles.Register(&CLSID_WIRETYPE_TEXT_SERVICE)?;
    }
    let description: Vec<u16> = SERVICE_DESCRIPTION.encode_utf16().collect();
    if let Err(error) = unsafe {
        profiles.AddLanguageProfile(
            &CLSID_WIRETYPE_TEXT_SERVICE,
            SIMPLIFIED_CHINESE_LANGID,
            &GUID_WIRETYPE_LANGUAGE_PROFILE,
            &description,
            module_path,
            0,
        )
    } {
        unsafe {
            let _ = profiles.Unregister(&CLSID_WIRETYPE_TEXT_SERVICE);
        }
        return Err(error);
    }

    let categories: ITfCategoryMgr =
        unsafe { CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)? };
    if let Err(error) = unsafe {
        categories.RegisterCategory(
            &CLSID_WIRETYPE_TEXT_SERVICE,
            &GUID_TFCAT_TIP_KEYBOARD,
            &CLSID_WIRETYPE_TEXT_SERVICE,
        )
    } {
        unsafe {
            let _ = profiles.RemoveLanguageProfile(
                &CLSID_WIRETYPE_TEXT_SERVICE,
                SIMPLIFIED_CHINESE_LANGID,
                &GUID_WIRETYPE_LANGUAGE_PROFILE,
            );
            let _ = profiles.Unregister(&CLSID_WIRETYPE_TEXT_SERVICE);
        }
        return Err(error);
    }
    Ok(())
}

fn unregister_tsf() -> Result<()> {
    let _com = ComInitialization::new()?;
    let profiles: ITfInputProcessorProfiles =
        unsafe { CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)? };
    let categories: ITfCategoryMgr =
        unsafe { CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)? };

    let category_result = unsafe {
        categories.UnregisterCategory(
            &CLSID_WIRETYPE_TEXT_SERVICE,
            &GUID_TFCAT_TIP_KEYBOARD,
            &CLSID_WIRETYPE_TEXT_SERVICE,
        )
    };
    let profile_result = unsafe {
        profiles.RemoveLanguageProfile(
            &CLSID_WIRETYPE_TEXT_SERVICE,
            SIMPLIFIED_CHINESE_LANGID,
            &GUID_WIRETYPE_LANGUAGE_PROFILE,
        )
    };
    let service_result = unsafe { profiles.Unregister(&CLSID_WIRETYPE_TEXT_SERVICE) };

    category_result.and(profile_result).and(service_result)
}

fn register_com_class(module_path: &[u16]) -> Result<()> {
    let class_path = format!(r"Software\Classes\CLSID\{CLSID_TEXT}");
    let class_key = RegistryKey::create(HKEY_CURRENT_USER, &class_path)?;
    class_key.set_string(None, SERVICE_DESCRIPTION)?;

    let server_path = format!(r"{class_path}\InprocServer32");
    let server_key = RegistryKey::create(HKEY_CURRENT_USER, &server_path)?;
    server_key.set_wide_string(None, module_path)?;
    server_key.set_string(Some("ThreadingModel"), "Apartment")?;
    Ok(())
}

fn unregister_com_class() -> Result<()> {
    let class_path = format!(r"Software\Classes\CLSID\{CLSID_TEXT}");
    let wide = wide_null(&class_path);
    let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide.as_ptr())) };
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
        Ok(())
    } else {
        Err(win32_error(status.0))
    }
}

fn module_path(module: HMODULE) -> Result<Vec<u16>> {
    let mut capacity = 260usize;
    loop {
        let mut path = vec![0u16; capacity];
        let length = unsafe { GetModuleFileNameW(Some(module), &mut path) } as usize;
        if length == 0 {
            return Err(Error::from_thread());
        }
        if length < capacity - 1 {
            path.truncate(length);
            return Ok(path);
        }
        capacity = capacity.saturating_mul(2);
        if capacity > 32_768 {
            return Err(Error::from_hresult(HRESULT::from_win32(206)));
        }
    }
}

pub(crate) fn module_file_path(module: HMODULE) -> Result<PathBuf> {
    Ok(PathBuf::from(OsString::from_wide(&module_path(module)?)))
}

struct ComInitialization {
    must_uninitialize: bool,
}

impl ComInitialization {
    fn new() -> Result<Self> {
        let status = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        if status == RPC_E_CHANGED_MODE {
            return Ok(Self {
                must_uninitialize: false,
            });
        }
        status.ok()?;
        Ok(Self {
            must_uninitialize: true,
        })
    }
}

impl Drop for ComInitialization {
    fn drop(&mut self) {
        if self.must_uninitialize {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

struct RegistryKey(HKEY);

impl RegistryKey {
    fn create(root: HKEY, path: &str) -> Result<Self> {
        let path = wide_null(path);
        let mut key = HKEY::default();
        let status = unsafe {
            RegCreateKeyExW(
                root,
                PCWSTR(path.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut key,
                None,
            )
        };
        if status == ERROR_SUCCESS {
            Ok(Self(key))
        } else {
            Err(win32_error(status.0))
        }
    }

    fn set_string(&self, name: Option<&str>, value: &str) -> Result<()> {
        let value = wide_null(value);
        self.set_wide_string(name, &value[..value.len() - 1])
    }

    fn set_wide_string(&self, name: Option<&str>, value: &[u16]) -> Result<()> {
        let mut terminated = Vec::with_capacity(value.len() + 1);
        terminated.extend_from_slice(value);
        terminated.push(0);
        let name = name.map(wide_null);
        let name = name
            .as_ref()
            .map_or_else(PCWSTR::null, |name| PCWSTR(name.as_ptr()));
        let bytes = unsafe {
            slice::from_raw_parts(terminated.as_ptr().cast::<u8>(), terminated.len() * 2)
        };
        let status = unsafe { RegSetValueExW(self.0, name, None, REG_SZ, Some(bytes)) };
        if status == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(win32_error(status.0))
        }
    }
}

impl Drop for RegistryKey {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn win32_error(code: u32) -> Error {
    Error::from_hresult(HRESULT::from_win32(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_registration_identity_matches_tsf_identity() {
        assert_eq!(CLSID_TEXT, "{3708A0AC-C1FF-4EA9-88D9-C44866503259}");
        assert_eq!(SIMPLIFIED_CHINESE_LANGID, 0x0804);
    }

    #[test]
    fn registry_strings_are_null_terminated_utf16() {
        let value = wide_null("WireType 中文输入法");
        assert_eq!(value.last(), Some(&0));
        assert_eq!(
            String::from_utf16(&value[..value.len() - 1]).unwrap(),
            SERVICE_DESCRIPTION
        );
    }
}
