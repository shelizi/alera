use std::ffi::OsString;
use std::sync::{Mutex, MutexGuard};

static TEST_ENVIRONMENT_LOCK: Mutex<()> = Mutex::new(());

pub(crate) struct Guard {
    _lock: MutexGuard<'static, ()>,
    previous: Vec<(&'static str, Option<OsString>)>,
}

pub(crate) fn set(values: &[(&'static str, &str)]) -> Guard {
    let lock = TEST_ENVIRONMENT_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut previous = Vec::with_capacity(values.len());
    for (key, value) in values {
        previous.push((*key, std::env::var_os(key)));
        std::env::set_var(key, value);
    }
    Guard {
        _lock: lock,
        previous,
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        for (key, previous) in self.previous.drain(..).rev() {
            match previous {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
    }
}
