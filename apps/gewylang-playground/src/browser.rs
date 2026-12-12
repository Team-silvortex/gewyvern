use super::{MAX_SOURCE, Scenario, evaluate};
use std::cell::RefCell;

// One worker owns one Wasm instance. JS fills the allocated slice before
// running, then copies the result before the next call can resize it.
thread_local! {
    static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn prepare(size: usize) -> *mut u8 {
    BUFFER.with_borrow_mut(|buffer| {
        buffer.clear();
        if size > MAX_SOURCE {
            return std::ptr::null_mut();
        }
        buffer.resize(size, 0);
        buffer.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn replay(scenario: u32) -> *const u8 {
    BUFFER.with_borrow_mut(|buffer| {
        let scenario = match scenario {
            0 => Scenario::RouteOnly,
            1 => Scenario::Error,
            2 => Scenario::Result,
            _ => return std::ptr::null(),
        };
        let Ok(source) = std::str::from_utf8(buffer) else {
            return std::ptr::null();
        };
        *buffer = evaluate(source, scenario).to_string().into_bytes();
        buffer.as_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn result_length() -> usize {
    BUFFER.with_borrow(Vec::len)
}
