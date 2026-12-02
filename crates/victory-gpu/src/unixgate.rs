//! Wine unix library loader, call codes, and process-exit gate (`vkback-unix`: umem + vkback live).
//!
//! One PE loader ([`load`] / [`loaded`]) loads `libvkback_unix.so` once via Wine's
//! `NtQueryVirtualMemory(MemoryWineLoadUnixLibByName)` and exposes the shared call table in
//! [`codes`] (`greenfield/wine/codes.rs`).
//!
//! A thread that is inside a unix call when the process ends is ended by Wine with a forced unwind
//! (`pthread_exit`). That unwind runs into the library's `extern "C"` entry, which cannot unwind, and
//! Rust aborts the process: "panic in a function that cannot unwind" (port2 vk35 at the window's
//! close, vk38 and perf5 b-85a6021f after a title crash; correct/c1 with `RUST_BACKTRACE=1`:
//! `panic_cannot_unwind` <- `vkback_unix::live_done` <- `__wine_unix_call_dispatcher`). Making the
//! entries `extern "C-unwind"` is no fix: a forced unwind through frames with destructors or
//! `catch_unwind` (both are in the entries) is undefined behaviour.
//!
//! So every call goes through [`UnixLib::call`], and every way the process ends
//! calls [`close`] first: from then on calls are refused at once, and `close` waits for the calls
//! under way to come back (the longest wait inside is the fence watcher's, 50 ms). No thread is in
//! the library when the threads end. Exits that call [`close`]: the title's `TerminateProcess` of
//! itself and its unhandled-exception filter (victory-hle kernel.rs), the end after a suspend
//! (lifecycle.rs), a removed device (d3d12x.rs), and the CRT's `exit` before the other threads end
//! (the loader's `detach_all`, through `victory_loader::before_threads_end`). The loader's
//! `end_process` after its 5 s detach deadline calls the same gate through `close_no_alloc` (no
//! heap or lock); only a crash of our own code is not covered.

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};

/// The unix library's call codes and argument block: one definition for both sides.
#[allow(dead_code)]
pub mod codes {
    include!("../../../greenfield/wine/codes.rs");
}

/// The status a refused call returns (`STATUS_PROCESS_IS_TERMINATING`).
pub const ENDING: i32 = 0xC000_010A_u32 as i32;

/// How long [`close`] waits for the calls under way.
const DRAIN: std::time::Duration = std::time::Duration::from_secs(2);

/// Calls under way, and whether the gate is closed.
static INSIDE: AtomicU32 = AtomicU32::new(0);
static CLOSED: AtomicBool = AtomicBool::new(false);

/// The library's dispatcher, in ntdll's `__wine_unix_call_dispatcher` form.
type Dispatcher = unsafe extern "system" fn(u64, u32, *mut c_void) -> i32;

/// Environment switch selecting the Wine unix library path.
const SO_ENV: &str = "VICTORY_UMEM_SO";
/// Default path used when [`SO_ENV`] is unset.
const DEFAULT_SO: &str = "/tmp/libvkback_unix.so";

/// Handle to the loaded Wine unix library (`libvkback_unix.so`).
pub struct UnixLib {
    dispatch: Dispatcher,
    funcs: u64,
    path: String,
}

impl UnixLib {
    /// Unix path from which this library was loaded.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Calls entry `op` of this unix library through the exit gate.
    ///
    /// # Safety
    /// `call` must satisfy the argument and pointer-lifetime contract of entry `op` in [`codes`].
    pub unsafe fn call(&self, op: u32, call: &mut codes::Call) -> i32 {
        assert!(
            (op as usize) < codes::OP_COUNT,
            "unixgate: call code {op} out of range (OP_COUNT = {})",
            codes::OP_COUNT
        );
        // SAFETY: `self.dispatch` and `self.funcs` came from Wine's unixlib loader; `op` is
        // bounds-checked against `codes::OP_COUNT`; `call`'s contract is forwarded from the
        // caller.
        unsafe { dispatch(self.dispatch, self.funcs, op, (&raw mut *call).cast()) }
    }
}

/// Converts an absolute Unix path (e.g. `/tmp/libvkback_unix.so`) into the Wine NT UTF-16 path
/// (`\??\Z:\tmp\libvkback_unix.so`) expected by `MemoryWineLoadUnixLibByName`.
/// Returns `None` if `so` is not an absolute Unix path, contains NUL, or exceeds `u16::MAX`
/// UTF-16 bytes.
pub(crate) fn nt_unix_path(so: &str) -> Option<Vec<u16>> {
    if !so.starts_with('/') || so.contains('\0') {
        return None;
    }
    let name: Vec<u16> = format!("\\??\\Z:{}", so.replace('/', "\\"))
        .encode_utf16()
        .collect();
    u16::try_from(name.len().checked_mul(2)?).ok()?;
    Some(name)
}

/// Parses and validates `VICTORY_UMEM_SO` (rules 2, 9 and 25): unset uses [`DEFAULT_SO`]; an
/// explicit value must be valid UTF-8, non-empty, an absolute Unix path without embedded NUL, and
/// fit Wine's `UNICODE_STRING`.
fn parse_so_path(raw: Result<String, std::env::VarError>) -> Result<String, String> {
    let so = match raw {
        Err(std::env::VarError::NotPresent) => return Ok(DEFAULT_SO.to_owned()),
        Err(std::env::VarError::NotUnicode(_)) => {
            return Err(format!("{SO_ENV} is not valid UTF-8"));
        }
        Ok(v) => v,
    };
    if so.trim().is_empty() {
        return Err(format!("{SO_ENV} must not be empty"));
    }
    if !so.starts_with('/') {
        return Err(format!(
            "{SO_ENV}={so:?} must be an absolute Unix path starting with '/'"
        ));
    }
    if so.contains('\0') {
        return Err(format!("{SO_ENV} must not contain NUL bytes"));
    }
    if nt_unix_path(&so).is_none() {
        return Err(format!(
            "{SO_ENV} is too long for Wine's UNICODE_STRING (max {} UTF-16 bytes)",
            u16::MAX
        ));
    }
    Ok(so)
}

/// Cached, validated value of `VICTORY_UMEM_SO` (populated eagerly by [`validate_switches`]).
static SO_PATH: OnceLock<String> = OnceLock::new();

/// Reads, validates, and caches `VICTORY_UMEM_SO` (the sole reader of the switch, rule 2).
fn so_path() -> Result<&'static str, String> {
    if let Some(path) = SO_PATH.get() {
        return Ok(path.as_str());
    }
    // `VICTORY_UMEM_SO`: Unix path to `libvkback_unix.so` loaded through Wine's unixlib
    // interface. Owner: unixgate / vkback-unix. Reason: selects the build folder's
    // `libvkback_unix.so` (`tools/play.sh`, tests) with default `/tmp/libvkback_unix.so`.
    // Removal: not planned (a runtime path, not an A/B switch).
    let parsed = parse_so_path(std::env::var(SO_ENV))?;
    Ok(SO_PATH.get_or_init(|| parsed).as_str())
}

/// Validates and caches every environment switch owned by `unixgate` (called eagerly at startup).
pub fn validate_switches() -> Result<(), String> {
    so_path().map(|_| ())
}

#[cfg(windows)]
mod loader {
    use super::{Dispatcher, UnixLib, nt_unix_path, so_path};
    use std::ffi::c_void;
    use std::sync::OnceLock;

    const MEMORY_WINE_LOAD_UNIX_LIB_BY_NAME: u32 = 1002;

    #[link(name = "ntdll", kind = "raw-dylib")]
    unsafe extern "system" {
        fn NtQueryVirtualMemory(
            process: *mut c_void,
            at: *const c_void,
            class: u32,
            out: *mut c_void,
            len: usize,
            returned: *mut usize,
        ) -> i32;
    }

    #[repr(C)]
    struct UnicodeString {
        length: u16,
        max: u16,
        buffer: *const u16,
    }

    static LIB: OnceLock<Option<UnixLib>> = OnceLock::new();

    /// Loads `libvkback_unix.so` once (cached for the whole process) and returns its handle.
    pub fn load() -> Option<&'static UnixLib> {
        LIB.get_or_init(load_once).as_ref()
    }

    /// Returns the unix library handle if [`load`] already succeeded, without loading it.
    pub fn loaded() -> Option<&'static UnixLib> {
        LIB.get().and_then(Option::as_ref)
    }

    fn load_once() -> Option<UnixLib> {
        use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;

        let so = so_path().unwrap_or_else(|e| panic!("unixgate: {e}"));
        let name = nt_unix_path(so)
            .unwrap_or_else(|| panic!("unixgate: invalid path {so:?} for UNICODE_STRING"));
        let byte_len = (name.len() * 2) as u16;
        let us = UnicodeString {
            length: byte_len,
            max: byte_len,
            buffer: name.as_ptr(),
        };
        // SAFETY: `ntdll.dll` is present in every Windows/Wine process; `GetProcAddress` looks up
        // Wine's exported dispatcher pointer; `us` points to `name` for the duration of
        // `NtQueryVirtualMemory`, which writes 16 bytes into `res`.
        unsafe {
            let ntdll = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
            if ntdll.is_null() {
                tracing::warn!("unixgate: ntdll.dll not found");
                return None;
            }
            let Some(var) = GetProcAddress(ntdll, c"__wine_unix_call_dispatcher".as_ptr().cast())
            else {
                tracing::warn!("unixgate: ntdll has no __wine_unix_call_dispatcher");
                return None;
            };
            let dispatch: u64 = *(var as *const u64);
            if dispatch == 0 {
                tracing::warn!("unixgate: __wine_unix_call_dispatcher is null");
                return None;
            }
            let mut res = [0u64; 2];
            let st = NtQueryVirtualMemory(
                GetCurrentProcess(),
                (&raw const us).cast(),
                MEMORY_WINE_LOAD_UNIX_LIB_BY_NAME,
                res.as_mut_ptr().cast(),
                std::mem::size_of_val(&res),
                std::ptr::null_mut(),
            );
            if st != 0 || res[1] == 0 {
                tracing::warn!(
                    status = format_args!("{st:#x}"),
                    %so,
                    "unixgate: the unix library did not load"
                );
                return None;
            }
            Some(UnixLib {
                dispatch: std::mem::transmute::<u64, Dispatcher>(dispatch),
                funcs: res[1],
                path: so.to_owned(),
            })
        }
    }
}

#[cfg(windows)]
pub use loader::{load, loaded};

/// Calls entry `op` of the unix library `funcs` through ntdll's dispatcher `f`, unless the process
/// is ending ([`ENDING`]).
///
/// # Safety
/// As the dispatcher: `funcs` is the library's handle and `args` what entry `op` takes.
unsafe fn dispatch(f: Dispatcher, funcs: u64, op: u32, args: *mut c_void) -> i32 {
    // Counted before the look at the gate: a `close` that sees no call under way after closing
    // is never followed by a call that got in.
    INSIDE.fetch_add(1, SeqCst);
    if CLOSED.load(SeqCst) {
        INSIDE.fetch_sub(1, SeqCst);
        return ENDING;
    }
    // SAFETY: forwarded from the caller.
    let r = unsafe { f(funcs, op, args) };
    INSIDE.fetch_sub(1, SeqCst);
    r
}

/// The process is ending: refuses further calls and waits (2 s at most) for those under way.
/// Later calls do nothing.
pub fn close() {
    if CLOSED.swap(true, SeqCst) {
        return;
    }
    let started = std::time::Instant::now();
    drain(started);
    match INSIDE.load(SeqCst) {
        0 => tracing::info!(ms = started.elapsed().as_millis() as u64, "process ending: no thread is in the unix library"),
        n => tracing::warn!(threads = n, "process ending: threads still in the unix library after 2 s; the process may abort on the way out"),
    }
}

/// The loader's last-resort `end_process` (detach deadline): the same close, without logging. It
/// must not take the heap or a lock — a thread that ended can hold them — so this version only
/// touches the static atomics and the clock/sleep syscalls.
pub fn close_no_alloc() {
    CLOSED.store(true, SeqCst);
    drain(std::time::Instant::now());
}

/// Waits until no call is under way, `DRAIN` at most from `started`: atomics, the clock and sleeps only (no heap or
/// lock), so `close_no_alloc` may use it too.
fn drain(started: std::time::Instant) {
    while INSIDE.load(SeqCst) != 0 && started.elapsed() < DRAIN {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// Whether [`close`] was called.
pub fn closed() -> bool {
    CLOSED.load(SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "system" fn fake(funcs: u64, op: u32, args: *mut c_void) -> i32 {
        if !args.is_null() {
            // SAFETY: test passes a valid writable `codes::Call`.
            let c = unsafe { &mut *(args as *mut codes::Call) };
            c.ret = (funcs + u64::from(op)) as i64;
        }
        op as i32
    }

    #[test]
    fn calls_pass_until_closed() {
        let lib = UnixLib {
            dispatch: fake,
            funcs: 100,
            path: "/tmp/libvkback_unix.so".into(),
        };
        assert_eq!(lib.path(), "/tmp/libvkback_unix.so");

        // SAFETY: the fake takes nothing when args is null.
        assert_eq!(unsafe { dispatch(fake, 0, 7, std::ptr::null_mut()) }, 7);

        let mut call = codes::Call::default();
        // SAFETY: `fake` only writes `call.ret`.
        assert_eq!(
            unsafe { lib.call(codes::OP_STATS, &mut call) },
            codes::OP_STATS as i32
        );
        assert_eq!(call.ret, (100 + u64::from(codes::OP_STATS)) as i64);

        close();
        assert!(closed());
        // SAFETY: as above.
        assert_eq!(
            unsafe { dispatch(fake, 0, 7, std::ptr::null_mut()) },
            ENDING
        );
        // SAFETY: as above.
        assert_eq!(unsafe { lib.call(codes::OP_STATS, &mut call) }, ENDING);
        assert_eq!(INSIDE.load(SeqCst), 0);
    }

    #[test]
    #[should_panic(expected = "out of range")]
    fn call_rejects_out_of_range_opcode() {
        let lib = UnixLib {
            dispatch: fake,
            funcs: 100,
            path: DEFAULT_SO.into(),
        };
        let mut call = codes::Call::default();
        // SAFETY: panics on bounds check before reaching `dispatch`.
        let _ = unsafe { lib.call(codes::OP_COUNT as u32, &mut call) };
    }

    #[test]
    fn nt_unix_path_converts_and_validates() {
        let w = nt_unix_path("/tmp/libvkback_unix.so").unwrap();
        assert_eq!(
            String::from_utf16(&w).unwrap(),
            r"\??\Z:\tmp\libvkback_unix.so"
        );
        assert!(nt_unix_path("").is_none());
        assert!(nt_unix_path("relative.so").is_none());
        assert!(nt_unix_path("/tmp/a\0b.so").is_none());
        let too_long = "/".repeat(usize::from(u16::MAX) / 2);
        assert!(nt_unix_path(&too_long).is_none());
    }

    #[test]
    fn parse_so_path_validates_strictly() {
        use std::env::VarError;
        use std::ffi::OsString;

        assert_eq!(
            parse_so_path(Err(VarError::NotPresent)),
            Ok(DEFAULT_SO.into())
        );
        assert_eq!(
            parse_so_path(Ok("/opt/vktory/libvkback_unix.so".into())),
            Ok("/opt/vktory/libvkback_unix.so".into())
        );

        for bad in [
            Ok(String::new()),
            Ok("   \t\n ".into()),
            Ok("relative.so".into()),
            Ok(" /tmp/libvkback_unix.so".into()),
            Ok("/tmp/a\0b.so".into()),
            Ok("/".repeat(usize::from(u16::MAX) / 2)),
            Err(VarError::NotUnicode(OsString::from("bad"))),
        ] {
            let err = parse_so_path(bad).unwrap_err();
            assert!(err.contains(SO_ENV), "expected {SO_ENV} in error: {err}");
        }
    }

    #[test]
    fn validate_switches_succeeds_for_current_env() {
        assert_eq!(validate_switches(), Ok(()));
    }
}
