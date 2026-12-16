//! Helpers shared by unit tests only.

use crate::error::{Error, Result};

/// Run `attempt`, retrying while Linux answers "Text file busy".
///
/// Tests write a small script and run it at once. If another test thread
/// forks at that very moment, the script is still open for writing in the
/// child for a few milliseconds and `exec` fails with that error. It is a
/// test-only race and goes away within milliseconds.
pub fn retry_while_text_file_busy<T>(mut attempt: impl FnMut() -> Result<T>) -> Result<T> {
    let mut retries_left = 100;
    loop {
        match attempt() {
            Err(Error::Io { source, .. } | Error::Launch { source, .. })
                if source.kind() == std::io::ErrorKind::ExecutableFileBusy && retries_left > 0 =>
            {
                retries_left -= 1;
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            other => return other,
        }
    }
}
