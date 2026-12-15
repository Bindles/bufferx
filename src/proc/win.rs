//! Windows process calls: Win32 only, no spawned helpers.

use std::mem::size_of;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, BOOL};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, WaitForSingleObject};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW,
    SetForegroundWindow, ShowWindow, SwitchToThisWindow, SW_RESTORE, WM_CLOSE,
};

const PROCESS_TERMINATE: u32 = 0x0001;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const SYNCHRONIZE: u32 = 0x0010_0000;
const WAIT_TIMEOUT: u32 = 0x102;

/// True when the pid exists and has not exited.
pub fn alive(pid: u32) -> bool {
    unsafe {
        let h = OpenProcess(SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let r = WaitForSingleObject(h, 0);
        CloseHandle(h);
        r == WAIT_TIMEOUT
    }
}

/// Working set of one process in bytes.
pub fn memory(pid: u32) -> u64 {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return 0;
        }
        let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        c.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let ok = K32GetProcessMemoryInfo(h, &mut c, c.cb);
        CloseHandle(h);
        if ok != 0 {
            c.WorkingSetSize as u64
        } else {
            0
        }
    }
}

/// pid and parent pid for every process.
pub fn table() -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    unsafe {
        let snap: HANDLE = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut pe: PROCESSENTRY32W = std::mem::zeroed();
        pe.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut pe) != 0 {
            loop {
                out.push((pe.th32ProcessID, pe.th32ParentProcessID));
                if Process32NextW(snap, &mut pe) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    out
}

/// Ask the top-level windows of a process to close (soft stop).
pub fn soft_stop(pid: u32) {
    unsafe {
        EnumWindows(Some(close_cb), pid as LPARAM);
    }
}

unsafe extern "system" fn close_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let mut wpid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut wpid);
    if wpid == lparam as u32 {
        PostMessageW(hwnd, WM_CLOSE, 0, 0);
    }
    1
}

struct FocusFind<'a> {
    pids: &'a [u32],
    hwnd: HWND,
}

unsafe extern "system" fn focus_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let f = &mut *(lparam as *mut FocusFind);
    let mut wpid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut wpid);
    if f.pids.contains(&wpid) && IsWindowVisible(hwnd) != 0 {
        f.hwnd = hwnd;
        return 0;
    }
    1
}

/// Bring the first visible top-level window of these processes to the front.
/// Restores a minimized window first. Never sends input.
pub fn focus(pids: &[u32]) -> bool {
    if pids.is_empty() {
        return false;
    }
    let mut f = FocusFind { pids, hwnd: std::ptr::null_mut() };
    unsafe {
        EnumWindows(Some(focus_cb), &mut f as *mut FocusFind as LPARAM);
        if f.hwnd.is_null() {
            return false;
        }
        if IsIconic(f.hwnd) != 0 {
            ShowWindow(f.hwnd, SW_RESTORE);
        }
        if SetForegroundWindow(f.hwnd) != 0 {
            return true;
        }
        // Foreground lock can refuse a background process; this is the fallback.
        SwitchToThisWindow(f.hwnd, 1);
        GetForegroundWindow() == f.hwnd
    }
}

/// Hard kill of one process.
pub fn terminate(pid: u32) -> bool {
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if h.is_null() {
            return false;
        }
        let ok = TerminateProcess(h, 1);
        CloseHandle(h);
        ok != 0
    }
}
