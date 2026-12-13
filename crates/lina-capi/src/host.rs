//! The host behind a C run: the standard host for everything it grants
//! (`read`, `write`, `readUrl` from the script's module roots, `eval` and
//! `run`, the environment and the data format descriptors), `log`
//! forwarded to the caller's callback, and `prop(name)` answered from the
//! run's properties and then the caller's property callback.

use std::ffi::{CStr, CString, c_void};

use lina::{Host, LogLevel, LogSink, Object, StandardHost, Value};

use crate::{
    LINA_LOG_DEBUG, LINA_LOG_ERROR, LINA_LOG_INFO, LINA_LOG_WARN, LinaLogFn, LinaPropertyFn,
    c_string,
};

pub(crate) struct CallbackHost {
    standard: StandardHost,
    log: LinaLogFn,
    /// The caller's `log_user_data`.
    user_data: UserData,
    property: LinaPropertyFn,
    /// The caller's `property_user_data`.
    property_user_data: UserData,
}

/// A caller's user data pointer. Lina never dereferences it, it only hands
/// it back to the caller's callback, so it may move between threads. It
/// stays a pointer, not an address, so that the callback gets back the
/// pointer it gave, provenance and all.
#[derive(Clone, Copy)]
struct UserData(*mut c_void);

// SAFETY: Lina only passes the pointer back to the callback it came with,
// which the caller promises may be called on the threads that run.
unsafe impl Send for UserData {}
// SAFETY: as above.
unsafe impl Sync for UserData {}

impl Default for CallbackHost {
    fn default() -> CallbackHost {
        CallbackHost {
            standard: StandardHost {
                log: LogSink::None,
                ..StandardHost::default()
            },
            log: None,
            user_data: UserData(std::ptr::null_mut()),
            property: None,
            property_user_data: UserData(std::ptr::null_mut()),
        }
    }
}

impl CallbackHost {
    pub(crate) fn restrict(&mut self) {
        self.standard.privileges = lina::Privileges::none();
    }

    /// Reads `readUrl("classpath://…")` from the classpath of `script`'s
    /// engine: its module roots, or the module files of a WebAssembly
    /// engine.
    pub(crate) fn set_classpath_of(&mut self, script: &lina::Script) {
        self.standard = std::mem::take(&mut self.standard).with_classpath_of(script);
    }

    pub(crate) fn set_log(&mut self, log: LinaLogFn, user_data: *mut c_void) {
        self.log = log;
        self.user_data = UserData(user_data);
    }

    pub(crate) fn set_property(&mut self, name: &str, value: &str) {
        self.standard
            .properties
            .insert(name.to_owned(), value.to_owned());
    }

    pub(crate) fn set_property_callback(
        &mut self,
        property: LinaPropertyFn,
        user_data: *mut c_void,
    ) {
        self.property = property;
        self.property_user_data = UserData(user_data);
    }

    /// Asks the caller's property callback.
    fn ask(&self, name: &str) -> Option<String> {
        let callback = self.property?;
        let name = CString::new(name).ok()?;
        // SAFETY: the caller of `lina_script_run` guarantees that
        // `property` is a valid function for the duration of the run, that
        // it does not unwind, and that it returns null or a NUL-terminated
        // string that stays valid until the run returns. The value is
        // copied at once.
        unsafe {
            let value = callback(self.property_user_data.0, name.as_ptr());
            if value.is_null() {
                return None;
            }
            Some(CStr::from_ptr(value).to_string_lossy().into_owned())
        }
    }
}

fn level_code(level: LogLevel) -> i32 {
    match level {
        LogLevel::Debug => LINA_LOG_DEBUG,
        LogLevel::Info => LINA_LOG_INFO,
        LogLevel::Warn => LINA_LOG_WARN,
        LogLevel::Error => LINA_LOG_ERROR,
    }
}

impl Host for CallbackHost {
    fn check_privilege(&self, privilege: lina::Privilege) -> lina_runtime::Result<()> {
        self.standard.check_privilege(privilege)
    }

    fn read(
        &self,
        content: &Value,
        mime: &str,
        properties: &Object,
        limits: &lina::Limits,
        watch: &lina_runtime::Watch,
    ) -> lina_runtime::Result<Value> {
        self.standard.read(content, mime, properties, limits, watch)
    }

    fn write(
        &self,
        value: &Value,
        mime: &str,
        properties: &Object,
        limits: &lina::Limits,
        watch: &lina_runtime::Watch,
    ) -> lina_runtime::Result<Value> {
        self.standard.write(value, mime, properties, limits, watch)
    }

    fn read_url(
        &self,
        url: &str,
        mime: Option<&str>,
        properties: &Object,
        limits: &lina::Limits,
        watch: &lina_runtime::Watch,
    ) -> lina_runtime::Result<Value> {
        self.standard.read_url(url, mime, properties, limits, watch)
    }

    fn env_var(&self, name: &str) -> lina_runtime::Result<Option<String>> {
        self.standard.env_var(name)
    }

    fn env_vars(&self) -> lina_runtime::Result<Vec<(String, String)>> {
        self.standard.env_vars()
    }

    fn data_formats(&self) -> Vec<Value> {
        self.standard.data_formats()
    }

    fn run_script(
        &self,
        request: &mut lina_runtime::ScriptRequest<'_>,
    ) -> lina_runtime::Result<lina_runtime::ScriptOutcome> {
        self.standard.run_script(request)
    }

    fn log(
        &self,
        level: LogLevel,
        prefix: &str,
        value: &Value,
        limits: &lina_runtime::Limits,
        watch: &lina_runtime::Watch,
    ) -> lina_runtime::Result<()> {
        let Some(callback) = self.log else {
            return Ok(());
        };
        let prefix = c_string(prefix);
        let text = c_string(lina::log_text(value, limits, watch)?);
        // SAFETY: the caller of `lina_script_run` guarantees that `log` is
        // a valid function for the duration of the run, that it does not
        // unwind, and that `log_user_data` is what it expects. Both strings
        // live until the callback returns.
        unsafe {
            callback(
                level_code(level),
                prefix.as_ptr(),
                text.as_ptr(),
                self.user_data.0,
            )
        };
        Ok(())
    }

    fn property(&self, name: &str) -> Option<String> {
        self.standard.property(name).or_else(|| self.ask(name))
    }

    fn properties(&self) -> Vec<(String, String)> {
        self.standard.properties()
    }
}
