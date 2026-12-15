//! Read and write the OS clipboard on Windows, Linux (Wayland/X11) and macOS.
//! The coordinator reads its clipboard only when the user clicks "Send
//! clipboard" in the panel; a remote agent writes what it receives.

use std::io::Write;
use std::process::{Command, Stdio};

pub const MAX_CLIP_BYTES: usize = 512 * 1024;

#[cfg(windows)]
fn hidden(program: &str) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut c = Command::new(program);
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

#[cfg(not(windows))]
fn hidden(program: &str) -> Command {
    Command::new(program)
}

#[cfg(windows)]
fn powershell(script: &str, input: Option<&str>) -> Result<String, String> {
    let mut child = hidden("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Cannot start PowerShell: {}", e))?;
    if let Some(text) = input {
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(text.as_bytes())
                .map_err(|e| format!("Cannot pass clipboard text: {}", e))?;
        }
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("PowerShell did not finish: {}", e))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "PowerShell clipboard command failed.".to_string()
        } else {
            err
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

#[cfg(windows)]
pub fn get_text() -> Result<String, String> {
    let out = powershell(
        "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; [Console]::Out.Write((Get-Clipboard -Raw))",
        None,
    )?;
    Ok(out.trim_start_matches('\u{feff}').to_string())
}

#[cfg(windows)]
pub fn set_text(text: &str) -> Result<(), String> {
    if text.len() > MAX_CLIP_BYTES {
        return Err(format!(
            "Clipboard text is too large ({} KB). Limit is {} KB.",
            text.len() / 1024,
            MAX_CLIP_BYTES / 1024
        ));
    }
    powershell(
        "[Console]::InputEncoding=[System.Text.Encoding]::UTF8; $t=[Console]::In.ReadToEnd(); Set-Clipboard -Value $t",
        Some(text),
    )?;
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn get_text() -> Result<String, String> {
    let out = hidden("pbpaste")
        .output()
        .map_err(|e| format!("Cannot run pbpaste: {}", e))?;
    if !out.status.success() {
        return Err("pbpaste failed.".into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

#[cfg(target_os = "macos")]
pub fn set_text(text: &str) -> Result<(), String> {
    if text.len() > MAX_CLIP_BYTES {
        return Err(format!(
            "Clipboard text is too large ({} KB). Limit is {} KB.",
            text.len() / 1024,
            MAX_CLIP_BYTES / 1024
        ));
    }
    let mut child = hidden("pbcopy")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Cannot run pbcopy: {}", e))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|e| format!("Cannot pass clipboard text: {}", e))?;
    }
    let st = child.wait().map_err(|e| format!("pbcopy failed: {}", e))?;
    if !st.success() {
        return Err("pbcopy failed.".into());
    }
    Ok(())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn pipe_cmd(program: &str, args: &[&str], input: Option<&str>) -> Result<String, String> {
    let mut child = hidden(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Cannot start {}: {}", program, e))?;
    if let Some(text) = input {
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(text.as_bytes())
                .map_err(|e| format!("Cannot pass clipboard text: {}", e))?;
        }
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("{} did not finish: {}", program, e))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            format!("{} failed.", program)
        } else {
            err
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn get_text() -> Result<String, String> {
    let attempts: &[(&str, &[&str])] = &[
        ("wl-paste", &["--no-newline"]),
        ("xclip", &["-selection", "clipboard", "-o"]),
        ("xsel", &["--clipboard", "--output"]),
    ];
    let mut last = String::from("No clipboard tool found.");
    for (prog, args) in attempts {
        match pipe_cmd(prog, args, None) {
            Ok(s) => return Ok(s),
            Err(e) => {
                if e.contains("Cannot start") {
                    continue;
                }
                last = e;
            }
        }
    }
    Err(format!("{}. Install wl-clipboard (Wayland) or xclip/xsel (X11).", last))
}

#[cfg(all(unix, not(target_os = "macos")))]
pub fn set_text(text: &str) -> Result<(), String> {
    if text.len() > MAX_CLIP_BYTES {
        return Err(format!(
            "Clipboard text is too large ({} KB). Limit is {} KB.",
            text.len() / 1024,
            MAX_CLIP_BYTES / 1024
        ));
    }
    let attempts: &[(&str, &[&str])] = &[
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard", "-i"]),
        ("xsel", &["--clipboard", "--input"]),
    ];
    let mut last = String::from("No clipboard tool found.");
    for (prog, args) in attempts {
        match pipe_cmd(prog, args, Some(text)) {
            Ok(_) => return Ok(()),
            Err(e) => {
                if e.contains("Cannot start") {
                    continue;
                }
                last = e;
            }
        }
    }
    Err(format!("{}. Install wl-clipboard (Wayland) or xclip/xsel (X11).", last))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_limit_is_sane() {
        assert!(MAX_CLIP_BYTES >= 64 * 1024);
    }
}
