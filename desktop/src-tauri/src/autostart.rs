//! Windows startup registry management for WhispeRRust (`HKCU\...\Run`, value `WhispeRRust`).

use std::path::Path;

/// Registry subkey under `HKEY_CURRENT_USER` storing per-user startup commands.
pub const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Value name owned exclusively by WhispeRRust (distinct from the Python app's `WhisperKey` / `.vbs`).
pub const AUTOSTART_VALUE_NAME: &str = "WhispeRRust";

/// Abstraction over Windows registry string values so autostart logic can be tested without touching the real registry.
pub trait RegistryStore {
    fn get_string(&self, subkey: &str, value_name: &str) -> Result<Option<String>, String>;
    fn set_string(&self, subkey: &str, value_name: &str, data: &str) -> Result<(), String>;
    fn delete_value(&self, subkey: &str, value_name: &str) -> Result<(), String>;
}

/// Formats the executable path as a quoted registry command string.
pub fn format_exe_command(exe_path: &Path) -> String {
    let trimmed = exe_path.to_string_lossy();
    format!("\"{}\"", trimmed.trim_matches('"'))
}

/// Returns whether WhispeRRust autostart is enabled in `store`.
pub fn is_autostart_enabled_with(store: &dyn RegistryStore) -> Result<bool, String> {
    Ok(store
        .get_string(RUN_SUBKEY, AUTOSTART_VALUE_NAME)?
        .is_some_and(|value| !value.trim().is_empty()))
}

/// Enables or disables WhispeRRust autostart in `store` for `exe_path`.
pub fn set_autostart_with(
    store: &dyn RegistryStore,
    exe_path: &Path,
    enabled: bool,
) -> Result<(), String> {
    if enabled {
        let cmd = format_exe_command(exe_path);
        store.set_string(RUN_SUBKEY, AUTOSTART_VALUE_NAME, &cmd)
    } else {
        store.delete_value(RUN_SUBKEY, AUTOSTART_VALUE_NAME)
    }
}

#[cfg(windows)]
mod win_reg {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, WIN32_ERROR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SAM_FLAGS, REG_SZ, REG_VALUE_TYPE,
    };

    use super::RegistryStore;

    pub struct WindowsRegistryStore;

    struct RegKeyGuard(HKEY);

    impl Drop for RegKeyGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: `self.0` was opened via `RegOpenKeyExW` and is owned exclusively by this guard.
                unsafe {
                    let _ = RegCloseKey(self.0);
                }
            }
        }
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn is_not_found(err: WIN32_ERROR) -> bool {
        err == ERROR_FILE_NOT_FOUND || err == ERROR_PATH_NOT_FOUND
    }

    fn format_win32_error(op: &str, err: WIN32_ERROR) -> String {
        let io_err = std::io::Error::from_raw_os_error(err.0 as i32);
        format!("{op}: {io_err}")
    }

    fn open_hkcu_subkey(subkey: &str, access: REG_SAM_FLAGS) -> Result<Option<RegKeyGuard>, String> {
        let subkey_w = to_wide_null(subkey);
        let mut handle = HKEY::default();
        // SAFETY: `subkey_w` is NUL-terminated UTF-16 and `handle` receives the opened key handle on success.
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey_w.as_ptr()),
                Some(0),
                access,
                &mut handle,
            )
        };
        if status.is_ok() {
            Ok(Some(RegKeyGuard(handle)))
        } else if is_not_found(status) {
            Ok(None)
        } else {
            Err(format_win32_error("failed to open registry key", status))
        }
    }

    impl RegistryStore for WindowsRegistryStore {
        fn get_string(&self, subkey: &str, value_name: &str) -> Result<Option<String>, String> {
            let Some(guard) = open_hkcu_subkey(subkey, KEY_QUERY_VALUE)? else {
                return Ok(None);
            };
            let name_w = to_wide_null(value_name);
            let mut value_type = REG_VALUE_TYPE::default();
            let mut cb_data: u32 = 0;

            // SAFETY: Querying byte length with `lpdata = None`; `name_w` is NUL-terminated UTF-16.
            let probe = unsafe {
                RegQueryValueExW(
                    guard.0,
                    PCWSTR(name_w.as_ptr()),
                    None,
                    Some(&mut value_type),
                    None,
                    Some(&mut cb_data),
                )
            };
            if is_not_found(probe) {
                return Ok(None);
            }
            if probe.is_err() {
                return Err(format_win32_error("failed to query registry value", probe));
            }
            if cb_data == 0 {
                return Ok(Some(String::new()));
            }

            let mut buf = vec![0u8; cb_data as usize];
            // SAFETY: `buf` has capacity `cb_data` bytes as reported by `RegQueryValueExW`.
            let read_status = unsafe {
                RegQueryValueExW(
                    guard.0,
                    PCWSTR(name_w.as_ptr()),
                    None,
                    Some(&mut value_type),
                    Some(buf.as_mut_ptr()),
                    Some(&mut cb_data),
                )
            };
            if is_not_found(read_status) {
                return Ok(None);
            }
            if read_status.is_err() {
                return Err(format_win32_error(
                    "failed to read registry value",
                    read_status,
                ));
            }

            let units: Vec<u16> = buf[..(cb_data as usize).min(buf.len())]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&pair| u16::from_le_bytes(pair))
                .collect();
            let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
            Ok(Some(String::from_utf16_lossy(&units[..end])))
        }

        fn set_string(&self, subkey: &str, value_name: &str, data: &str) -> Result<(), String> {
            let guard = open_hkcu_subkey(subkey, KEY_SET_VALUE)?.ok_or_else(|| {
                format!("registry key HKCU\\{subkey} does not exist")
            })?;
            let name_w = to_wide_null(value_name);
            let data_w = to_wide_null(data);
            let bytes: Vec<u8> = data_w.iter().flat_map(|unit| unit.to_le_bytes()).collect();

            // SAFETY: `name_w` is NUL-terminated UTF-16 and `bytes` holds NUL-terminated UTF-16LE `REG_SZ` data.
            let status = unsafe {
                RegSetValueExW(
                    guard.0,
                    PCWSTR(name_w.as_ptr()),
                    Some(0),
                    REG_SZ,
                    Some(&bytes),
                )
            };
            if status.is_err() {
                return Err(format_win32_error("failed to write registry value", status));
            }
            Ok(())
        }

        fn delete_value(&self, subkey: &str, value_name: &str) -> Result<(), String> {
            let Some(guard) = open_hkcu_subkey(subkey, KEY_SET_VALUE)? else {
                return Ok(());
            };
            let name_w = to_wide_null(value_name);
            // SAFETY: `guard.0` is open with `KEY_SET_VALUE` and `name_w` is NUL-terminated UTF-16.
            let status = unsafe { RegDeleteValueW(guard.0, PCWSTR(name_w.as_ptr())) };
            if status.is_ok() || is_not_found(status) {
                Ok(())
            } else {
                Err(format_win32_error("failed to delete registry value", status))
            }
        }
    }
}

/// Returns whether WhispeRRust autostart is currently enabled for the current user.
pub fn get_autostart() -> Result<bool, String> {
    #[cfg(windows)]
    {
        is_autostart_enabled_with(&win_reg::WindowsRegistryStore)
    }
    #[cfg(not(windows))]
    {
        Ok(false)
    }
}

/// Enables or disables WhispeRRust autostart for the running executable.
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        let exe_path = std::env::current_exe()
            .map_err(|e| format!("failed to resolve current executable path: {e}"))?;
        set_autostart_with(&win_reg::WindowsRegistryStore, &exe_path, enabled)
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        Err("Autostart is only supported on Windows".to_string())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct FakeRegistryStore {
        entries: Mutex<HashMap<(String, String), String>>,
    }

    impl FakeRegistryStore {
        fn insert(&self, subkey: &str, value_name: &str, data: &str) {
            self.entries.lock().unwrap().insert(
                (subkey.to_string(), value_name.to_string()),
                data.to_string(),
            );
        }

        fn raw_get(&self, subkey: &str, value_name: &str) -> Option<String> {
            self.entries
                .lock()
                .unwrap()
                .get(&(subkey.to_string(), value_name.to_string()))
                .cloned()
        }

        fn len(&self) -> usize {
            self.entries.lock().unwrap().len()
        }
    }

    impl RegistryStore for FakeRegistryStore {
        fn get_string(&self, subkey: &str, value_name: &str) -> Result<Option<String>, String> {
            Ok(self
                .entries
                .lock()
                .unwrap()
                .get(&(subkey.to_string(), value_name.to_string()))
                .cloned())
        }

        fn set_string(&self, subkey: &str, value_name: &str, data: &str) -> Result<(), String> {
            self.entries.lock().unwrap().insert(
                (subkey.to_string(), value_name.to_string()),
                data.to_string(),
            );
            Ok(())
        }

        fn delete_value(&self, subkey: &str, value_name: &str) -> Result<(), String> {
            self.entries
                .lock()
                .unwrap()
                .remove(&(subkey.to_string(), value_name.to_string()));
            Ok(())
        }
    }

    #[test]
    fn format_exe_command_quotes_path_with_spaces_and_avoids_double_quoting() {
        let with_spaces = Path::new(r"C:\Program Files\WhispeRRust\WhispeRRust.exe");
        assert_eq!(
            format_exe_command(with_spaces),
            r#""C:\Program Files\WhispeRRust\WhispeRRust.exe""#
        );

        let already_quoted = Path::new(r#""C:\Program Files\WhispeRRust\WhispeRRust.exe""#);
        assert_eq!(
            format_exe_command(already_quoted),
            r#""C:\Program Files\WhispeRRust\WhispeRRust.exe""#
        );
    }

    #[test]
    fn autostart_get_returns_false_when_absent_and_true_when_present() {
        let store = FakeRegistryStore::default();
        assert!(!is_autostart_enabled_with(&store).unwrap());

        store.insert(RUN_SUBKEY, AUTOSTART_VALUE_NAME, r#""C:\App\WhispeRRust.exe""#);
        assert!(is_autostart_enabled_with(&store).unwrap());

        store.insert(RUN_SUBKEY, AUTOSTART_VALUE_NAME, "   ");
        assert!(!is_autostart_enabled_with(&store).unwrap());
    }

    #[test]
    fn autostart_enable_writes_quoted_exe_under_run_key_with_whisperrust_value() {
        let store = FakeRegistryStore::default();
        let exe = Path::new(r"C:\Users\Alex Doe\AppData\Local\WhispeRRust\WhispeRRust.exe");

        set_autostart_with(&store, exe, true).unwrap();

        assert!(is_autostart_enabled_with(&store).unwrap());
        assert_eq!(
            store.raw_get(RUN_SUBKEY, AUTOSTART_VALUE_NAME).as_deref(),
            Some(r#""C:\Users\Alex Doe\AppData\Local\WhispeRRust\WhispeRRust.exe""#)
        );
    }

    #[test]
    fn autostart_disable_removes_value_and_leaves_python_entry_untouched() {
        let store = FakeRegistryStore::default();
        store.insert(RUN_SUBKEY, "WhisperKey", r#""C:\Python\WhisperKey.exe""#);
        let exe = Path::new(r"C:\Program Files\WhispeRRust\WhispeRRust.exe");

        set_autostart_with(&store, exe, true).unwrap();
        assert!(is_autostart_enabled_with(&store).unwrap());
        assert_eq!(store.len(), 2);

        set_autostart_with(&store, exe, false).unwrap();
        assert!(!is_autostart_enabled_with(&store).unwrap());
        assert_eq!(store.raw_get(RUN_SUBKEY, AUTOSTART_VALUE_NAME), None);
        assert_eq!(
            store.raw_get(RUN_SUBKEY, "WhisperKey").as_deref(),
            Some(r#""C:\Python\WhisperKey.exe""#)
        );
    }

    #[test]
    fn autostart_enable_and_disable_are_idempotent() {
        let store = FakeRegistryStore::default();
        let exe = Path::new(r"C:\WhispeRRust\WhispeRRust.exe");

        // Disabling when already absent should succeed without error.
        set_autostart_with(&store, exe, false).unwrap();
        assert!(!is_autostart_enabled_with(&store).unwrap());

        // Enabling twice should leave a single clean entry.
        set_autostart_with(&store, exe, true).unwrap();
        set_autostart_with(&store, exe, true).unwrap();
        assert!(is_autostart_enabled_with(&store).unwrap());
        assert_eq!(store.len(), 1);

        // Disabling twice should leave zero entries without error.
        set_autostart_with(&store, exe, false).unwrap();
        set_autostart_with(&store, exe, false).unwrap();
        assert!(!is_autostart_enabled_with(&store).unwrap());
        assert_eq!(store.len(), 0);
    }
}
