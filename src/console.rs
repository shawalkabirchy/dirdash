//! Talks to the Windows console directly (CONIN$ / CONOUT$).
//!
//! Why not stdin/stdout? PowerShell captures a program's stdout and can
//! garble non-English folder names when it does. Drawing on CONOUT$ and
//! reading keys from CONIN$ works no matter how the shell wired us up.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::io::AsRawHandle;

use windows_sys::Win32::System::Console::*;

pub enum Key {
    Char(char),
    Enter,
    Cancel,
    Up,
    Down,
    PageUp,
    PageDown,
    Backspace,
    DeleteWord,
    ClearLine,
    Resize,
}

pub struct ScreenInfo {
    /// Cursor column, 0-based.
    pub cursor_x: i32,
    /// Cursor row, 0-based, counted from the top of the visible window.
    pub cursor_row: i32,
    pub width: i32,
    pub height: i32,
}

/// Raw-mode console. The original modes come back when it is dropped,
/// even if the program panics.
pub struct Console {
    input: File,
    output: File,
    saved_in: u32,
    saved_out: u32,
    high_surrogate: Option<u16>,
}

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

impl Console {
    pub fn open() -> io::Result<Console> {
        let open = |name| OpenOptions::new().read(true).write(true).open(name);
        let input = open("CONIN$")?;
        let output = open("CONOUT$")?;
        let (mut saved_in, mut saved_out) = (0u32, 0u32);
        unsafe {
            check(GetConsoleMode(input.as_raw_handle(), &mut saved_in))?;
            check(GetConsoleMode(output.as_raw_handle(), &mut saved_out))?;
            // Keys arrive one by one, unechoed; Ctrl+C becomes a normal key.
            let raw_in = (saved_in
                & !(ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT | ENABLE_PROCESSED_INPUT | ENABLE_VIRTUAL_TERMINAL_INPUT))
                | ENABLE_WINDOW_INPUT;
            check(SetConsoleMode(input.as_raw_handle(), raw_in))?;
            // Understand ANSI escape codes (colors, cursor movement).
            let vt_out = saved_out | ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING;
            if let Err(e) = check(SetConsoleMode(output.as_raw_handle(), vt_out)) {
                SetConsoleMode(input.as_raw_handle(), saved_in);
                return Err(e);
            }
        }
        Ok(Console { input, output, saved_in, saved_out, high_surrogate: None })
    }

    pub fn info(&self) -> io::Result<ScreenInfo> {
        let mut csbi: CONSOLE_SCREEN_BUFFER_INFO = unsafe { std::mem::zeroed() };
        check(unsafe { GetConsoleScreenBufferInfo(self.output.as_raw_handle(), &mut csbi) })?;
        let w = csbi.srWindow;
        Ok(ScreenInfo {
            cursor_x: csbi.dwCursorPosition.X as i32,
            cursor_row: (csbi.dwCursorPosition.Y - w.Top) as i32,
            width: (w.Right - w.Left + 1) as i32,
            height: (w.Bottom - w.Top + 1) as i32,
        })
    }

    /// Writes text (with escape codes) as UTF-16, so every language's folder names show correctly.
    pub fn write(&self, text: &str) -> io::Result<()> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut rest = &wide[..];
        while !rest.is_empty() {
            let mut n = rest.len().min(8192);
            if n < rest.len() && (0xDC00..0xE000).contains(&rest[n]) {
                n -= 1; // never split a surrogate pair
            }
            let mut written = 0u32;
            check(unsafe {
                WriteConsoleW(self.output.as_raw_handle(), rest.as_ptr(), n as u32, &mut written, std::ptr::null())
            })?;
            rest = &rest[(written as usize).max(1).min(n)..];
        }
        Ok(())
    }

    /// Waits for input and returns the keys pressed (several when pasting).
    pub fn read_keys(&mut self) -> io::Result<Vec<Key>> {
        let mut records: [INPUT_RECORD; 64] = unsafe { std::mem::zeroed() };
        let mut count = 0u32;
        check(unsafe { ReadConsoleInputW(self.input.as_raw_handle(), records.as_mut_ptr(), 64, &mut count) })?;
        let mut keys = Vec::new();
        for rec in &records[..count as usize] {
            match rec.EventType as u32 {
                KEY_EVENT => {
                    let ev = unsafe { rec.Event.KeyEvent };
                    if ev.bKeyDown == 0 {
                        continue;
                    }
                    for _ in 0..ev.wRepeatCount.max(1) {
                        if let Some(k) = self.translate(&ev) {
                            keys.push(k);
                        }
                    }
                }
                WINDOW_BUFFER_SIZE_EVENT => keys.push(Key::Resize),
                _ => {}
            }
        }
        Ok(keys)
    }

    fn translate(&mut self, ev: &KEY_EVENT_RECORD) -> Option<Key> {
        const VK_BACK: u16 = 0x08;
        const VK_TAB: u16 = 0x09;
        const VK_RETURN: u16 = 0x0D;
        const VK_ESCAPE: u16 = 0x1B;
        const VK_PRIOR: u16 = 0x21;
        const VK_NEXT: u16 = 0x22;
        const VK_UP: u16 = 0x26;
        const VK_DOWN: u16 = 0x28;
        let ctrl = ev.dwControlKeyState & (LEFT_CTRL_PRESSED | RIGHT_CTRL_PRESSED) != 0;
        let shift = ev.dwControlKeyState & SHIFT_PRESSED != 0;
        let unit = unsafe { ev.uChar.UnicodeChar };
        Some(match ev.wVirtualKeyCode {
            VK_UP => Key::Up,
            VK_DOWN => Key::Down,
            VK_PRIOR => Key::PageUp,
            VK_NEXT => Key::PageDown,
            VK_RETURN => Key::Enter,
            VK_ESCAPE => Key::Cancel,
            VK_TAB if shift => Key::Up,
            VK_TAB => Key::Down,
            VK_BACK if ctrl => Key::DeleteWord,
            VK_BACK => Key::Backspace,
            _ => match unit {
                0x03 | 0x07 => Key::Cancel,   // Ctrl+C, Ctrl+G
                0x0E => Key::Down,            // Ctrl+N
                0x10 => Key::Up,              // Ctrl+P
                0x15 => Key::ClearLine,       // Ctrl+U
                0x17 => Key::DeleteWord,      // Ctrl+W
                0xD800..=0xDBFF => {
                    self.high_surrogate = Some(unit);
                    return None;
                }
                0xDC00..=0xDFFF => {
                    let high = self.high_surrogate.take()?;
                    return char::decode_utf16([high, unit]).next()?.ok().map(Key::Char);
                }
                u if u >= 0x20 && u != 0x7F => Key::Char(char::from_u32(u as u32)?),
                _ => return None,
            },
        })
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        unsafe {
            SetConsoleMode(self.input.as_raw_handle(), self.saved_in);
            SetConsoleMode(self.output.as_raw_handle(), self.saved_out);
        }
    }
}
