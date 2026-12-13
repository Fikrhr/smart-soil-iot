//! Plugin-side SDK: turns an ordinary [`Analyzer`] or [`RuleEvaluator`] into a dynamic plugin.
//!
//! A plugin crate sets `crate-type = ["cdylib"]`, depends on `m6_plugin` with
//! `default-features = false`, and calls [`export_plugin!`](crate::export_plugin) once:
//!
//! ```ignore
//! m6_plugin::export_plugin!(analyzer, my_crate::MyAnalyzer);
//! ```
//!
//! The macro generates the C symbols defined in [`crate::abi`]. Panics never cross the boundary:
//! they are caught and reported as errors.

use std::ffi::{c_char, CStr, CString};
use std::future::Future;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use serde::Serialize;
use serde_json::Value;
use soil_contracts::{
    Analyzer, ContractError, PluginMeta, ReadingWindow, Result, RuleEvaluator, CONTRACTS_VERSION,
};

use crate::abi::{
    Capability, Descriptor, Envelope, EvaluateRequest, METHOD_ANALYZE, METHOD_EVALUATE,
};

/// What a dynamic plugin exposes. Implemented by [`ExportAnalyzer`] and
/// [`ExportRuleEvaluator`]; implement it directly to provide custom lifecycle hooks.
pub trait ExportedPlugin: Send + Sync + 'static {
    /// Plugin metadata.
    fn meta(&self) -> PluginMeta;
    /// The capability this plugin provides.
    fn capability(&self) -> Capability;
    /// Runs `method` on a JSON `input` and returns the JSON output.
    fn invoke(&self, method: &str, input: &str) -> Result<Value>;
    /// Called once after the host loads the library.
    fn init(&self) -> Result<()> {
        Ok(())
    }
    /// Called once before the host unloads the library.
    fn shutdown(&self) -> Result<()> {
        Ok(())
    }
}

/// Exposes an [`Analyzer`] as a dynamic plugin.
#[derive(Debug, Default)]
pub struct ExportAnalyzer<T>(pub T);

impl<T: Analyzer + 'static> ExportedPlugin for ExportAnalyzer<T> {
    fn meta(&self) -> PluginMeta {
        self.0.meta()
    }

    fn capability(&self) -> Capability {
        Capability::Analyzer
    }

    fn invoke(&self, method: &str, input: &str) -> Result<Value> {
        if method != METHOD_ANALYZE {
            return Err(unknown_method(method));
        }
        let window: ReadingWindow = parse(input)?;
        to_value(&block_on(self.0.analyze(&window))?)
    }
}

/// Exposes a [`RuleEvaluator`] as a dynamic plugin.
#[derive(Debug, Default)]
pub struct ExportRuleEvaluator<T>(pub T);

impl<T: RuleEvaluator + 'static> ExportedPlugin for ExportRuleEvaluator<T> {
    fn meta(&self) -> PluginMeta {
        self.0.meta()
    }

    fn capability(&self) -> Capability {
        Capability::RuleEvaluator
    }

    fn invoke(&self, method: &str, input: &str) -> Result<Value> {
        if method != METHOD_EVALUATE {
            return Err(unknown_method(method));
        }
        let request: EvaluateRequest = parse(input)?;
        let recommendation = block_on(self.0.evaluate(
            &request.plant,
            request.stage,
            &request.analysis,
        ))?;
        to_value(&recommendation)
    }
}

fn unknown_method(method: &str) -> ContractError {
    ContractError::Plugin(format!("unknown method {method}"))
}

fn parse<T: serde::de::DeserializeOwned>(input: &str) -> Result<T> {
    serde_json::from_str(input)
        .map_err(|error| ContractError::Validation(format!("invalid plugin input: {error}")))
}

fn to_value<T: Serialize>(value: &T) -> Result<Value> {
    serde_json::to_value(value)
        .map_err(|error| ContractError::Internal(format!("cannot encode plugin output: {error}")))
}

struct ThreadWaker(Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Drives a future to completion on the current thread. Plugins have no async runtime, so
/// async trait methods are executed with this minimal executor.
pub fn block_on<F: Future>(future: F) -> F::Output {
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(output) => return output,
            Poll::Pending => thread::park(),
        }
    }
}

fn guarded<T: Serialize>(body: impl FnOnce() -> Result<T>) -> *mut c_char {
    let envelope: Envelope<T> = match catch_unwind(AssertUnwindSafe(body)) {
        Ok(result) => result.into(),
        Err(panic) => Envelope::Err(format!("plugin panicked: {}", panic_message(&panic))),
    };
    let text = serde_json::to_string(&envelope).unwrap_or_else(|error| {
        format!(
            r#"{{"err":"cannot encode envelope: {}"}}"#,
            error.to_string().replace('"', "'")
        )
    });
    into_raw(text)
} // !.Fix

fn panic_message(panic: &Box<dyn std::any::Any + Send>) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".into())
}

fn into_raw(text: String) -> *mut c_char {
    CString::new(text.replace('\0', ""))
        .unwrap_or_default()
        .into_raw()
}

/// Body of the generated `soil_plugin_describe` symbol.
pub fn ffi_describe(plugin: &dyn ExportedPlugin) -> *mut c_char {
    guarded(|| {
        Ok(Descriptor {
            meta: plugin.meta(),
            capability: plugin.capability(),
            contracts_version: CONTRACTS_VERSION.to_string(),
        })
    })
} // !.Fix

/// Body of the generated `soil_plugin_init` symbol.
pub fn ffi_init(plugin: &dyn ExportedPlugin) -> *mut c_char {
    guarded(|| plugin.init())
} // !.Fix

/// Body of the generated `soil_plugin_shutdown` symbol.
pub fn ffi_shutdown(plugin: &dyn ExportedPlugin) -> *mut c_char {
    guarded(|| plugin.shutdown())
} // !.Fix

/// Body of the generated `soil_plugin_call` symbol.
///
/// # Safety
///
/// `method` and `input` must be null or valid NUL-terminated strings that stay alive for the
/// duration of the call.
pub unsafe fn ffi_call(
    plugin: &dyn ExportedPlugin,
    method: *const c_char,
    input: *const c_char,
) -> *mut c_char {
    guarded(|| {
        let method = unsafe { read_str(method) }?;
        let input = unsafe { read_str(input) }?;
        plugin.invoke(method, input)
    })
} // !.Fix

/// Body of the generated `soil_plugin_free` symbol.
///
/// # Safety
///
/// `ptr` must be null or a pointer returned by one of this plugin's symbols that has not been
/// freed yet.
pub unsafe fn ffi_free(ptr: *mut c_char) {
    if !ptr.is_null() {
        drop(unsafe { CString::from_raw(ptr) });
    }
}

/// # Safety
///
/// `ptr` must be null or a valid NUL-terminated string that outlives `'a`.
unsafe fn read_str<'a>(ptr: *const c_char) -> Result<&'a str> {
    if ptr.is_null() {
        return Err(ContractError::Validation("null string from host".into()));
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .map_err(|error| ContractError::Validation(format!("string is not UTF-8: {error}")))
}

/// Exports a type as a dynamic plugin by generating the C symbols from [`crate::abi`].
///
/// Forms:
/// - `export_plugin!(analyzer, Type)` for a `Type: Analyzer + Default`.
/// - `export_plugin!(rule_evaluator, Type)` for a `Type: RuleEvaluator + Default`.
/// - `export_plugin!(custom, Type)` for a `Type: ExportedPlugin + Default`.
#[macro_export]
macro_rules! export_plugin {
    (analyzer, $ty:ty) => {
        $crate::export_plugin!(@emit $crate::sdk::ExportAnalyzer<$ty>);
    };
    (rule_evaluator, $ty:ty) => {
        $crate::export_plugin!(@emit $crate::sdk::ExportRuleEvaluator<$ty>);
    };
    (custom, $ty:ty) => {
        $crate::export_plugin!(@emit $ty);
    };
    (@emit $ty:ty) => {
        fn __soil_plugin_instance() -> &'static dyn $crate::sdk::ExportedPlugin {
            static INSTANCE: ::std::sync::OnceLock<$ty> = ::std::sync::OnceLock::new();
            INSTANCE.get_or_init(<$ty as ::std::default::Default>::default)
        }

        #[no_mangle]
        pub extern "C" fn soil_plugin_abi_version() -> u32 {
            $crate::abi::ABI_VERSION
        }

        #[no_mangle]
        pub extern "C" fn soil_plugin_describe() -> *mut ::std::ffi::c_char {
            $crate::sdk::ffi_describe(__soil_plugin_instance())
        }

        #[no_mangle]
        pub extern "C" fn soil_plugin_init() -> *mut ::std::ffi::c_char {
            $crate::sdk::ffi_init(__soil_plugin_instance())
        }

        #[no_mangle]
        pub extern "C" fn soil_plugin_shutdown() -> *mut ::std::ffi::c_char {
            $crate::sdk::ffi_shutdown(__soil_plugin_instance())
        }

        /// # Safety
        ///
        /// Both arguments must be valid NUL-terminated strings.
        #[no_mangle]
        pub unsafe extern "C" fn soil_plugin_call(
            method: *const ::std::ffi::c_char,
            input: *const ::std::ffi::c_char,
        ) -> *mut ::std::ffi::c_char {
            unsafe { $crate::sdk::ffi_call(__soil_plugin_instance(), method, input) }
        }

        /// # Safety
        ///
        /// `ptr` must come from this library and must not be freed twice.
        #[no_mangle]
        pub unsafe extern "C" fn soil_plugin_free(ptr: *mut ::std::ffi::c_char) {
            unsafe { $crate::sdk::ffi_free(ptr) }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use chrono::Utc;
    use soil_contracts::{AnalysisResult, PlotId, PluginKind};

    #[derive(Default)]
    struct Echo;

    #[async_trait]
    impl Analyzer for Echo {
        fn meta(&self) -> PluginMeta {
            PluginMeta {
                id: "test.echo".into(),
                name: "Echo".into(),
                version: "1.0.0".into(),
                kind: PluginKind::Analytics,
                description: String::new(),
                requires_contracts_major: 0,
            }
        }

        async fn analyze(&self, window: &ReadingWindow) -> Result<AnalysisResult> {
            if window.readings.is_empty() {
                panic!("no readings");
            }
            Err(ContractError::Internal("unused".into()))
        } // !.Fix
    }

    fn window() -> ReadingWindow {
        let now = Utc::now();
        ReadingWindow {
            plot_id: PlotId::new(),
            from: now,
            to: now,
            readings: vec![],
        }
    }

    fn take(ptr: *mut c_char) -> String {
        let text = unsafe { CStr::from_ptr(ptr) }.to_str().unwrap().to_string();
        unsafe { ffi_free(ptr) };
        text
    } // !.Fix

    #[test]
    fn describe_reports_meta_and_capability() {
        let plugin = ExportAnalyzer(Echo);
        let envelope: Envelope<Descriptor> =
            serde_json::from_str(&take(ffi_describe(&plugin))).unwrap();
        let descriptor = envelope.into_result().unwrap();
        assert_eq!(descriptor.meta.id, "test.echo");
        assert_eq!(descriptor.capability, Capability::Analyzer);
        assert_eq!(descriptor.contracts_version, CONTRACTS_VERSION);
    }

    #[test]
    fn panic_is_reported_as_error() {
        let plugin = ExportAnalyzer(Echo);
        let method = CString::new(METHOD_ANALYZE).unwrap();
        let input = CString::new(serde_json::to_string(&window()).unwrap()).unwrap();
        let out = take(unsafe { ffi_call(&plugin, method.as_ptr(), input.as_ptr()) });
        let envelope: Envelope<Value> = serde_json::from_str(&out).unwrap();
        assert!(matches!(envelope, Envelope::Err(reason) if reason.contains("no readings")));
    }

    #[test]
    fn unknown_method_and_null_input_are_rejected() {
        let plugin = ExportAnalyzer(Echo);
        let method = CString::new("nope").unwrap();
        let out = take(unsafe { ffi_call(&plugin, method.as_ptr(), std::ptr::null()) });
        assert!(out.starts_with(r#"{"err""#));
    }

    #[test]
    fn block_on_completes_ready_future() {
        assert_eq!(block_on(async { 41 + 1 }), 42);
    }
}
