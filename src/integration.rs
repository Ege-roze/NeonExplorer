use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::process::Command;
use windows::core::PCWSTR;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegOpenKeyExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
};

pub fn wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Normalizes user-typed paths (`~`, `%USERPROFILE%`, `%TEMP%`, `%APPDATA%`, `C:`, quotes).
pub fn normalize_user_path(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() {
        return String::new();
    }

    if trimmed == "~" {
        if let Ok(home) = std::env::var("USERPROFILE") {
            return home;
        }
    }
    if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
    {
        if let Ok(home) = std::env::var("USERPROFILE") {
            return format!("{}\\{}", home.trim_end_matches('\\'), rest.replace('/', "\\"));
        }
    }

    let mut expanded = trimmed.to_string();
    for var in [
        "USERPROFILE",
        "TEMP",
        "TMP",
        "APPDATA",
        "LOCALAPPDATA",
        "WINDIR",
        "SystemRoot",
    ] {
        let token = format!("%{}%", var);
        let upper_tok = token.to_ascii_uppercase();
        if let Some(pos) = expanded.to_ascii_uppercase().find(&upper_tok) {
            if let Ok(val) = std::env::var(var) {
                expanded.replace_range(pos..pos + token.len(), &val);
            }
        }
    }

    if expanded.len() == 2 && expanded.as_bytes()[1] == b':' {
        expanded.push('\\');
    }

    expanded
}

/// Launches Windows Terminal (`wt.exe`) or falls back to PowerShell in `dir`.
pub fn open_in_terminal(dir: &str) {
    let target = if dir.trim().is_empty() || !std::path::Path::new(dir).is_dir() {
        std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".to_string())
    } else {
        dir.to_string()
    };

    if Command::new("wt.exe")
        .arg("-d")
        .arg(&target)
        .spawn()
        .is_ok()
    {
        return;
    }

    let _ = Command::new("powershell.exe")
        .arg("-NoExit")
        .arg("-Command")
        .arg(format!("Set-Location -LiteralPath '{}'", target))
        .spawn();
}

const REG_DIR_SHELL: &str = "Software\\Classes\\Directory\\shell\\OpenInNeonExplorer";
const REG_BG_SHELL: &str = "Software\\Classes\\Directory\\Background\\shell\\OpenInNeonExplorer";

/// Checks whether the per-user (HKCU) "Open in Neon Explorer" folder menu is registered.
/// Never touches HKLM or any system files.
pub fn is_shell_menu_registered() -> bool {
    let subkey = wide_null(REG_DIR_SHELL);
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_ok()
        {
            let _ = RegCloseKey(hkey);
            true
        } else {
            false
        }
    }
}

/// Registers or removes the per-user `HKCU` "Open in Neon Explorer" context menu entry
/// without modifying any Windows system files or requiring administrator elevation.
pub fn set_shell_menu_registered(enable: bool) -> Result<(), String> {
    if !enable {
        unsafe {
            let k1 = wide_null(REG_DIR_SHELL);
            let k2 = wide_null(REG_BG_SHELL);
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(k1.as_ptr()));
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(k2.as_ptr()));
        }
        return Ok(());
    }

    let exe = std::env::current_exe()
        .map_err(|e| format!("Cannot resolve executable path: {}", e))?;
    let exe_str = exe.to_string_lossy().to_string();

    write_shell_verb(REG_DIR_SHELL, "Open in Neon Explorer", &exe_str, "\"%1\"")?;
    write_shell_verb(REG_BG_SHELL, "Open in Neon Explorer", &exe_str, "\"%V\"")?;
    Ok(())
}

fn write_shell_verb(
    base_subkey: &str,
    label: &str,
    exe_path: &str,
    arg_spec: &str,
) -> Result<(), String> {
    let cmd_subkey = format!("{}\\command", base_subkey);
    let command_line = format!("\"{}\" {}", exe_path, arg_spec);

    set_hkcu_string(base_subkey, "", label)?;
    set_hkcu_string(base_subkey, "Icon", exe_path)?;
    set_hkcu_string(&cmd_subkey, "", &command_line)?;
    Ok(())
}

fn set_hkcu_string(subkey: &str, name: &str, value: &str) -> Result<(), String> {
    let subkey_w = wide_null(subkey);
    let name_w = wide_null(name);
    let val_w = wide_null(value);
    let val_bytes = unsafe {
        std::slice::from_raw_parts(
            val_w.as_ptr() as *const u8,
            val_w.len() * std::mem::size_of::<u16>(),
        )
    };

    unsafe {
        let mut hkey = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey_w.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .ok()
        .map_err(|e| format!("RegCreateKeyExW failed: {}", e))?;

        let name_ptr = if name.is_empty() {
            PCWSTR::null()
        } else {
            PCWSTR(name_w.as_ptr())
        };
        let res = RegSetValueExW(hkey, name_ptr, 0, REG_SZ, Some(val_bytes));
        let _ = RegCloseKey(hkey);
        res.ok()
            .map_err(|e| format!("RegSetValueExW failed: {}", e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_bare_drive_letter() {
        assert_eq!(normalize_user_path("C:"), "C:\\");
        assert_eq!(normalize_user_path("  \"D:\\Games\" "), "D:\\Games");
    }
}
