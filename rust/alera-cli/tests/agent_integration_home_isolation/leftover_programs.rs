//! A Host keeps its Terminals alive when it is killed, and the tests kill
//! theirs. The workers of those Terminals then stay for hours, and on Windows
//! they lock `alera.exe` for the next build.

/// Ends every program this test process started, and what those started, when
/// the test process itself ends. Nothing else can be in the job, so a running
/// Alera and the programs of other tests stay untouched.
#[cfg(windows)]
pub fn end_with_this_test_process() {
    use std::ffi::c_void;
    use std::sync::Once;
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows::Win32::System::Threading::GetCurrentProcess;

    static JOINED: Once = Once::new();
    JOINED.call_once(|| {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // Safe: `limits` has the layout and size of its information class. The
        // handle is never closed here, so Windows closes it, and ends the job,
        // when this process is gone, also after a crash.
        let joined = unsafe {
            CreateJobObjectW(None, None).and_then(|job| {
                SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast::<c_void>(),
                    size_of_val(&limits) as u32,
                )?;
                AssignProcessToJobObject(job, GetCurrentProcess())
            })
        };
        joined.expect("the programs of this test cannot be ended with it");
    });
}

#[cfg(not(windows))]
pub fn end_with_this_test_process() {}
