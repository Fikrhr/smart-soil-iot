//! Host side of the C ABI: opens a plugin library and calls its symbols safely.
//!
//! Libraries are never unmapped. A Rust plugin carries its own copy of `std`, which registers
//! thread-local destructors; closing the library would leave those destructors pointing at
//! unmapped code and crash the host when a thread exits. Unloading therefore runs the shutdown
//! hook and drops the plugin's capabilities, while its code stays mapped until the process
//! exits. Each load maps a private copy of the file, so a rebuilt library is picked up on
//! reload even though older copies remain mapped.

use std::ffi::{c_char, CStr, CString};
use std::mem::ManuallyDrop;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use libloading::Library;
use serde::de::DeserializeOwned;
use serde::Serialize;
use soil_contracts::{ContractError, Result};

use crate::abi::{
    AbiVersionFn, CallFn, Descriptor, Envelope, FreeFn, StringFn, ABI_VERSION, SYMBOL_ABI_VERSION,
    SYMBOL_CALL, SYMBOL_DESCRIBE, SYMBOL_FREE, SYMBOL_INIT, SYMBOL_SHUTDOWN,
};

/// An opened plugin library with its symbols resolved.
///
/// The function pointers stay valid because the [`Library`] is never closed.
pub struct NativeLibrary {
    path: PathBuf,
    describe_fn: StringFn,
    init_fn: StringFn,
    shutdown_fn: StringFn,
    call_fn: CallFn,
    free_fn: FreeFn,
    _library: ManuallyDrop<Library>,
}

impl std::fmt::Debug for NativeLibrary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeLibrary")
            .field("path", &self.path)
            .finish()
    }
}

fn plugin_error(path: &Path, what: impl std::fmt::Display) -> ContractError {
    ContractError::Plugin(format!("{}: {what}", path.display()))
}

impl NativeLibrary {
    /// Opens a private copy of the library at `path` and checks its ABI version before
    /// resolving other symbols.
    pub fn open(path: &Path) -> Result<Self> {
        let shadow = shadow_copy(path)?;
        let opened = unsafe { Library::new(&shadow) };
        let _ = std::fs::remove_file(&shadow);
        let library = ManuallyDrop::new(opened.map_err(|error| plugin_error(path, error))?);

        let abi_version_fn: AbiVersionFn = unsafe { symbol(&library, path, SYMBOL_ABI_VERSION) }?;
        let abi_version = unsafe { abi_version_fn() };
        if abi_version != ABI_VERSION {
            return Err(plugin_error(
                path,
                format!("plugin ABI version {abi_version}, host expects {ABI_VERSION}"),
            ));
        }

        Ok(Self {
            path: path.to_path_buf(),
            describe_fn: unsafe { symbol(&library, path, SYMBOL_DESCRIBE) }?,
            init_fn: unsafe { symbol(&library, path, SYMBOL_INIT) }?,
            shutdown_fn: unsafe { symbol(&library, path, SYMBOL_SHUTDOWN) }?,
            call_fn: unsafe { symbol(&library, path, SYMBOL_CALL) }?,
            free_fn: unsafe { symbol(&library, path, SYMBOL_FREE) }?,
            _library: library,
        })
    }

    /// Path the library was opened from.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Asks the library to describe itself.
    pub fn describe(&self) -> Result<Descriptor> {
        let raw = unsafe { (self.describe_fn)() };
        self.decode(raw)
    }

    /// Runs the plugin init hook.
    pub fn init(&self) -> Result<()> {
        let raw = unsafe { (self.init_fn)() };
        self.decode(raw)
    }

    /// Runs the plugin shutdown hook.
    pub fn shutdown(&self) -> Result<()> {
        let raw = unsafe { (self.shutdown_fn)() };
        self.decode(raw)
    }

    /// Calls `method` with a JSON-encoded `input` and decodes the JSON output.
    pub fn call<I: Serialize, O: DeserializeOwned>(&self, method: &str, input: &I) -> Result<O> {
        let method = CString::new(method)
            .map_err(|_| ContractError::Validation("method name contains NUL".into()))?;
        let input = serde_json::to_string(input).map_err(|error| {
            ContractError::Internal(format!("cannot encode plugin input: {error}"))
        })?;
        let input = CString::new(input)
            .map_err(|_| ContractError::Validation("plugin input contains NUL".into()))?;
        let raw = unsafe { (self.call_fn)(method.as_ptr(), input.as_ptr()) };
        self.decode(raw)
    }

    fn decode<T: DeserializeOwned>(&self, raw: *mut c_char) -> Result<T> {
        if raw.is_null() {
            return Err(plugin_error(&self.path, "returned a null string"));
        }
        let text = unsafe { CStr::from_ptr(raw) }.to_str().map(str::to_owned);
        unsafe { (self.free_fn)(raw) };
        let text = text.map_err(|_| plugin_error(&self.path, "returned a non UTF-8 string"))?;
        let envelope: Envelope<T> = serde_json::from_str(&text)
            .map_err(|error| plugin_error(&self.path, format!("returned invalid JSON: {error}")))?;
        envelope.into_result()
    }
}

fn shadow_copy(path: &Path) -> Result<PathBuf> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("m6-plugin-cache-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|error| plugin_error(&dir, error))?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("plugin");
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let shadow = dir.join(format!("{stem}-{n}.{extension}"));
    std::fs::copy(path, &shadow).map_err(|error| plugin_error(path, error))?;
    Ok(shadow)
}

/// # Safety
///
/// `T` must be the exact function pointer type of the exported symbol.
unsafe fn symbol<T: Copy>(library: &Library, path: &Path, name: &str) -> Result<T> {
    unsafe { library.get::<T>(name) }
        .map(|symbol| *symbol)
        .map_err(|error| plugin_error(path, format!("missing symbol {name}: {error}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_a_non_library_fails_cleanly() {
        let dir = crate::test_support::TempDir::new("native");
        dir.write("libfake.so", "not a library");
        let err = NativeLibrary::open(&dir.path().join("libfake.so")).unwrap_err();
        assert!(matches!(err, ContractError::Plugin(_)));
        assert!(NativeLibrary::open(Path::new("/no/such/lib.so")).is_err());
    }
}
