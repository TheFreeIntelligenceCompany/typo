#![cfg(windows)]
#![deny(unsafe_op_in_unsafe_fn)]

use std::{
    io::{self, PipeReader},
    os::windows::io::AsRawHandle,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{ERROR_BROKEN_PIPE, ERROR_PIPE_NOT_CONNECTED},
    System::Pipes::PeekNamedPipe,
};

/// Count the readable bytes without consuming them. Return `None` at EOF.
pub fn available(pipe: &PipeReader) -> io::Result<Option<usize>> {
    let mut bytes = 0;
    // SAFETY: The borrow keeps the read handle alive. The only non-null output
    // pointer references a writable u32, and no buffer has been supplied.
    let ok = unsafe {
        PeekNamedPipe(
            pipe.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            &mut bytes,
            null_mut(),
        )
    };
    if ok != 0 {
        return Ok(Some(bytes as usize));
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error().map(|code| code as u32) {
        Some(ERROR_BROKEN_PIPE | ERROR_PIPE_NOT_CONNECTED) => Ok(None),
        _ => Err(error),
    }
}
