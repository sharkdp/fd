//! Platform-specific wrapper around the child process command builder.
//!
//! On Unix, this re-exports `argmax::Command`. On Windows, `argmax` only
//! provides a conservative command-line length estimate and does not allow
//! custom argument quoting. We need custom quoting to keep single quotes
//! intact when the child process is an MSYS2/Cygwin program (see #1585), so
//! the Windows implementation wraps `std::process::Command` directly.

#[cfg(not(windows))]
pub use argmax::Command;

#[cfg(windows)]
pub use self::windows::Command;

#[cfg(windows)]
mod windows {
    use std::ffi::{OsStr, OsString};
    use std::io;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command as StdCommand, ExitStatus, Output, Stdio};

    // Keep in sync with argmax's non-Unix implementation.
    const REASONABLE_DEFAULT_LENGTH: i64 = 8 * 1024;
    const POINTER_SIZE_CONSERVATIVE: i64 = 8;

    #[derive(Debug)]
    pub struct Command {
        inner: StdCommand,
        remaining_argument_length: i64,
    }

    fn arg_size(arg: &OsStr) -> i64 {
        POINTER_SIZE_CONSERVATIVE + arg.len() as i64 + 1
    }

    /// Quote an argument for the Windows MSVC parser.
    ///
    /// The result includes a leading space because `raw_arg` does not add a
    /// separator. Single quotes are preserved by double quoting the argument,
    /// which is also understood by the MSYS2/Cygwin argument parser.
    fn quoted_arg(arg: &OsStr) -> OsString {
        let mut out = vec![b' ' as u16, b'"' as u16];
        let mut backslashes = 0;
        for ch in arg.encode_wide() {
            match ch {
                0x5c => backslashes += 1,
                0x22 => {
                    out.extend(std::iter::repeat_n(0x5c, backslashes * 2 + 1));
                    out.push(0x22);
                    backslashes = 0;
                }
                _ => {
                    out.extend(std::iter::repeat_n(0x5c, backslashes));
                    out.push(ch);
                    backslashes = 0;
                }
            }
        }
        out.extend(std::iter::repeat_n(0x5c, backslashes * 2));
        out.push(b'"' as u16);
        OsString::from_wide(&out)
    }

    impl Command {
        pub fn new<S: AsRef<OsStr>>(program: S) -> Self {
            let program = program.as_ref();
            Self {
                inner: StdCommand::new(program),
                remaining_argument_length: REASONABLE_DEFAULT_LENGTH - arg_size(program) - 1,
            }
        }

        fn check_size<I, S>(&self, args: I) -> io::Result<i64>
        where
            I: IntoIterator<Item = S>,
            S: AsRef<OsStr>,
        {
            let mut size = 0;
            for arg in args {
                let arg = arg.as_ref();
                if arg.len() as i64 > REASONABLE_DEFAULT_LENGTH {
                    return Err(io::ErrorKind::Other.into());
                }
                size += arg_size(arg);
            }
            if size > self.remaining_argument_length {
                return Err(io::ErrorKind::Other.into());
            }
            Ok(size)
        }

        pub fn args_would_fit<I, S>(&self, args: I) -> bool
        where
            I: IntoIterator<Item = S>,
            S: AsRef<OsStr>,
        {
            self.check_size(args).is_ok()
        }

        pub fn try_arg<S: AsRef<OsStr>>(&mut self, arg: S) -> io::Result<&mut Self> {
            self.try_args(&[arg])
        }

        pub fn try_args<I, S>(&mut self, args: I) -> io::Result<&mut Self>
        where
            I: IntoIterator<Item = S> + Copy,
            S: AsRef<OsStr>,
        {
            let size = self.check_size(args)?;
            for arg in args {
                let arg = arg.as_ref();
                if arg.encode_wide().any(|ch| ch == b'\'' as u16) {
                    self.inner.raw_arg(quoted_arg(arg));
                } else {
                    self.inner.arg(arg);
                }
            }
            self.remaining_argument_length -= size;
            Ok(self)
        }

        pub fn stdin<T: Into<Stdio>>(&mut self, cfg: T) -> &mut Self {
            self.inner.stdin(cfg);
            self
        }

        pub fn stdout<T: Into<Stdio>>(&mut self, cfg: T) -> &mut Self {
            self.inner.stdout(cfg);
            self
        }

        pub fn stderr<T: Into<Stdio>>(&mut self, cfg: T) -> &mut Self {
            self.inner.stderr(cfg);
            self
        }

        pub fn spawn(&mut self) -> io::Result<Child> {
            self.inner.spawn()
        }

        pub fn output(&mut self) -> io::Result<Output> {
            self.inner.output()
        }

        pub fn status(&mut self) -> io::Result<ExitStatus> {
            self.inner.status()
        }

        pub fn get_program(&self) -> &OsStr {
            self.inner.get_program()
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn quoted(s: &str) -> String {
            let os = quoted_arg(OsStr::new(s));
            let units: Vec<u16> = os.encode_wide().collect();
            assert_eq!(units[0], b' ' as u16);
            String::from_utf16(&units[1..]).unwrap()
        }

        #[test]
        fn quotes_single_quotes() {
            assert_eq!(quoted("hello'world'"), "\"hello'world'\"");
        }

        #[test]
        fn quotes_spaces_and_single_quotes() {
            assert_eq!(quoted("it's a test"), "\"it's a test\"");
        }

        #[test]
        fn escapes_double_quotes_and_backslashes() {
            assert_eq!(quoted(r#"a\"b'c"#), r#""a\\\"b'c""#);
            assert_eq!(quoted(r#"a'b\"#), r#""a'b\\""#);
        }
    }
}
