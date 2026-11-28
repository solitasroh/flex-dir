//! One resident process. Spec 06 §3.
//!
//! A named mutex decides, a named pipe of the same name carries: the pipe server closes and
//! reopens between requests, and a run starting in that gap would take itself for the
//! resident one. The mutex is never waited on or released; its handle lives as long as the
//! gate. Name, wire format and timeouts are the C# `SingleInstanceGate`'s, so an old C#
//! resident and a new Rust one hand arguments to each other.
use std::ffi::OsString;
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING,
    ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, ERROR_SEM_TIMEOUT, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_FIRST_PIPE_INSTANCE,
    FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_INBOUND,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, WaitNamedPipeW, PIPE_TYPE_BYTE,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, ResetEvent, WaitForSingleObject,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

use crate::{code_of, Cancel, Failure, Halt, Handle};

/// The resident process's name, for both the mutex and the pipe.
pub const NAME: &str = "flex-dir-single-instance";
/// How long a second run waits for the resident one to listen.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

/// How long one wait lasts before the token is looked at again.
const SLICE_MS: u32 = 25;
/// Pause between connection attempts while the pipe does not exist yet.
const RETRY: Duration = Duration::from_millis(10);

pub enum Gate {
    Primary(Primary),
    Secondary(Secondary),
}

/// This process is the resident one; it receives activations.
pub struct Primary {
    name: String,
    _mutex: Handle,
}

/// Another process is resident; this one hands over its arguments and ends.
pub struct Secondary {
    name: String,
    _mutex: Handle,
}

// SAFETY: the only handle inside is a kernel mutex, valid from any thread; it is never waited
// on or released, so the owning thread does not matter.
unsafe impl Send for Primary {}
// SAFETY: as for `Primary`.
unsafe impl Send for Secondary {}

/// Creates the mutex owned; it already existing makes this run a second one.
pub fn acquire(name: &str) -> Result<Gate, Failure> {
    assert!(!name.trim().is_empty(), "an instance needs a name");
    let wide = nul(name);
    // SAFETY: `wide` is NUL-terminated and outlives the call; the last error is read right
    // after, before any other call can change it.
    let (handle, existed) = unsafe {
        let h = CreateMutexW(None, true, PCWSTR(wide.as_ptr()))
            .map_err(|e| Failure::Other(format!("단일 인스턴스 뮤텍스를 만들지 못했다: {e}")))?;
        (Handle(h), GetLastError() == ERROR_ALREADY_EXISTS)
    };
    let name = name.to_string();
    Ok(if existed {
        Gate::Secondary(Secondary {
            name,
            _mutex: handle,
        })
    } else {
        Gate::Primary(Primary {
            name,
            _mutex: handle,
        })
    })
}

/// A second run's exit code: 0 delivered, 1 nobody listened.
pub fn exit_code(delivered: bool) -> i32 {
    if delivered {
        0
    } else {
        1
    }
}

/// One line per argument, each ended by CRLF, UTF-8 without BOM. Arguments go as given; a
/// path cannot hold a line break, so the break is the separator. A lone surrogate goes as
/// U+FFFD, as .NET's encoder writes it.
pub fn encode(args: &[OsString]) -> Vec<u8> {
    let mut out = Vec::new();
    for arg in args {
        out.extend_from_slice(arg.to_string_lossy().as_bytes());
        out.extend_from_slice(b"\r\n");
    }
    out
}

/// Split on LF, drop empty pieces, trim every trailing CR, drop what is then empty. An
/// empty argument therefore vanishes; spaces stay.
pub fn decode(payload: &[u8]) -> Vec<String> {
    let payload = payload.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(payload);
    String::from_utf8_lossy(payload)
        .split('\n')
        .map(|line| line.trim_end_matches('\r'))
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

impl Secondary {
    /// `Ok(false)` when nobody listens within `timeout`, retrying while the pipe does not
    /// exist yet. Other failures (access denied, the write broken) are `Err`: in C# they
    /// escape and end the run abnormally.
    pub fn send(&self, args: &[OsString], timeout: Duration) -> Result<bool, Failure> {
        let Some(pipe) = connect(&pipe_path(&self.name), timeout)? else {
            return Ok(false);
        };
        let bytes = encode(args);
        let mut written = 0usize;
        while written < bytes.len() {
            let mut n = 0u32;
            // SAFETY: a synchronous write from a live buffer to our own open handle.
            unsafe { WriteFile(pipe.0, Some(&bytes[written..]), Some(&mut n), None) }
                .map_err(|e| Failure::Other(format!("활성화 요청을 쓰지 못했다: {e}")))?;
            written += n as usize;
        }
        // Closing the handle is the end-of-message mark.
        drop(pipe);
        Ok(true)
    }
}

impl Primary {
    /// Takes activations one at a time until `cancel`, reopening the server after each;
    /// taking only one would lose every later second run. A client that connects and drops
    /// before writing is an empty activation, not a failure. Ends `Cancelled`, or `Failed`
    /// when the server cannot be created.
    pub fn serve(&self, cancel: &Cancel, mut on: impl FnMut(Vec<String>)) -> Halt {
        let path = pipe_path(&self.name);
        loop {
            if cancel.is_cancelled() {
                return Halt::Cancelled;
            }
            let payload = match receive(&path, cancel) {
                Ok(Some(bytes)) => bytes,
                Ok(None) => Vec::new(),
                Err(halt) => return halt,
            };
            on(decode(&payload));
        }
    }
}

fn nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn pipe_path(name: &str) -> Vec<u16> {
    nul(&format!(r"\\.\pipe\{name}"))
}

/// .NET `NamedPipeClientStream(".", name, Out).Connect(timeout)`: open for writing; a pipe
/// that does not exist yet is tried again, a busy one waited for, until the deadline.
fn connect(path: &[u16], timeout: Duration) -> Result<Option<Handle>, Failure> {
    let deadline = Instant::now() + timeout;
    loop {
        // SAFETY: `path` is NUL-terminated and outlives the call.
        let opened = unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        };
        let left = deadline.saturating_duration_since(Instant::now());
        match opened {
            Ok(h) => return Ok(Some(Handle(h))),
            Err(e) if code_of(&e) == ERROR_FILE_NOT_FOUND.0 => {
                if left.is_zero() {
                    return Ok(None);
                }
                std::thread::sleep(RETRY.min(left));
            }
            Err(e) if code_of(&e) == ERROR_PIPE_BUSY.0 => {
                if left.is_zero() {
                    return Ok(None);
                }
                // SAFETY: `path` is NUL-terminated and outlives the call.
                let waited =
                    unsafe { WaitNamedPipeW(PCWSTR(path.as_ptr()), left.as_millis() as u32) };
                if !waited.as_bool() {
                    // SAFETY: reads this thread's last error, set by the call above.
                    let code = unsafe { GetLastError() };
                    if code != ERROR_FILE_NOT_FOUND && code != ERROR_SEM_TIMEOUT {
                        return Err(Failure::Other(format!(
                            "상주 프로세스의 파이프를 기다리지 못했다 (Win32 {})",
                            code.0
                        )));
                    }
                }
            }
            Err(e) => {
                return Err(Failure::Other(format!(
                    "상주 프로세스의 파이프를 열지 못했다: {e}"
                )))
            }
        }
    }
}

/// One request: `Ok(Some(bytes))` read to the client's close, `Ok(None)` when the client was
/// already gone or the read broke (C# catches that `IOException` as an empty activation).
fn receive(path: &[u16], cancel: &Cancel) -> Result<Option<Vec<u8>>, Halt> {
    // SAFETY: `path` is NUL-terminated and outlives the call; the handle is closed by
    // `Handle`. One instance, inbound bytes, overlapped: the C# server's options.
    let server = unsafe {
        CreateNamedPipeW(
            PCWSTR(path.as_ptr()),
            PIPE_ACCESS_INBOUND | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE,
            1,
            0,
            0,
            0,
            None,
        )
    };
    if server.is_invalid() {
        // SAFETY: reads this thread's last error, set by the call above.
        let code = unsafe { GetLastError() };
        return Err(Halt::Failed(Failure::Other(format!(
            "단일 인스턴스 파이프 서버를 만들지 못했다 (Win32 {})",
            code.0
        ))));
    }
    let server = Handle(server);
    // SAFETY: plain manual-reset event, closed by `Handle`.
    let event = Handle(
        unsafe { CreateEventW(None, true, false, None) }
            .map_err(|e| Halt::Failed(Failure::Other(e.to_string())))?,
    );

    let mut ov = OVERLAPPED {
        hEvent: event.0,
        ..Default::default()
    };
    // SAFETY: `ov` stays alive and unmoved until the connect completes or is cancelled and
    // drained in `wait`.
    match unsafe { ConnectNamedPipe(server.0, Some(&mut ov)) } {
        Ok(()) => {}
        Err(e) if code_of(&e) == ERROR_PIPE_CONNECTED.0 => {}
        Err(e) if code_of(&e) == ERROR_IO_PENDING.0 => match wait(server.0, event.0, &ov, cancel) {
            Wait::Cancelled => return Err(Halt::Cancelled),
            Wait::Failed(_) => return Ok(None),
            Wait::Done(_) => {}
        },
        Err(_) => return Ok(None),
    }

    let mut payload = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let mut ov = OVERLAPPED {
            hEvent: event.0,
            ..Default::default()
        };
        let mut n = 0u32;
        // SAFETY: `buf` and `ov` stay alive and unmoved until the read completes or is
        // cancelled and drained in `wait`.
        let read = unsafe {
            let _ = ResetEvent(event.0);
            ReadFile(server.0, Some(&mut buf), Some(&mut n), Some(&mut ov))
        };
        let got = match read {
            Ok(()) => Wait::Done(n),
            Err(e) if code_of(&e) == ERROR_IO_PENDING.0 => wait(server.0, event.0, &ov, cancel),
            Err(e) => Wait::Failed(code_of(&e)),
        };
        match got {
            Wait::Cancelled => return Err(Halt::Cancelled),
            Wait::Done(0) => return Ok(Some(payload)),
            Wait::Done(n) => payload.extend_from_slice(&buf[..n as usize]),
            Wait::Failed(code) if code == ERROR_BROKEN_PIPE.0 => return Ok(Some(payload)),
            Wait::Failed(_) => return Ok(None),
        }
    }
}

enum Wait {
    Done(u32),
    Failed(u32),
    Cancelled,
}

fn wait(h: HANDLE, event: HANDLE, ov: &OVERLAPPED, cancel: &Cancel) -> Wait {
    loop {
        // SAFETY: `event` is a live event handle.
        if unsafe { WaitForSingleObject(event, SLICE_MS) } == WAIT_OBJECT_0 {
            break;
        }
        if cancel.is_cancelled() {
            let mut n = 0;
            // SAFETY: cancel the operation issued with `ov`, then block until the OS is done
            // with `ov` and its buffer, so the caller may free them.
            unsafe {
                let _ = CancelIoEx(h, Some(ov));
                let _ = GetOverlappedResult(h, ov, &mut n, true);
            }
            return Wait::Cancelled;
        }
    }
    let mut n = 0;
    // SAFETY: the event fired, so the operation with `ov` has completed.
    match unsafe { GetOverlappedResult(h, ov, &mut n, false) } {
        Ok(()) => Wait::Done(n),
        Err(e) => Wait::Failed(code_of(&e)),
    }
}
