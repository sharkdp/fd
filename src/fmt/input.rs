use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::dir_entry::starts_with_dash;
use crate::filesystem::strip_current_dir;

/// Removes the parent component of the path
pub fn basename(path: &Path) -> &OsStr {
    path.file_name().unwrap_or(path.as_os_str())
}

/// Returns a basename suitable for use as a command argument.
///
/// A basename beginning with `-` would be interpreted as an option by many
/// commands. Keep the path component that leads to it so the argument remains
/// a valid path without changing the ordinary basename behavior.
pub fn basename_for_exec(path: &Path) -> OsString {
    let name = basename(path);
    if starts_with_dash(Path::new(name)) {
        if starts_with_dash(path) {
            PathBuf::from(".").join(path).into_os_string()
        } else {
            path.as_os_str().to_owned()
        }
    } else {
        name.to_owned()
    }
}

/// Removes the extension from the path
pub fn remove_extension(path: &Path) -> OsString {
    let dirname = dirname(path);
    let stem = path.file_stem().unwrap_or(path.as_os_str());

    let path = PathBuf::from(dirname).join(stem);
    let stripped = strip_current_dir(&path);

    // Keep the `./` prefix on a name that starts with `-`, so that a command run
    // with `--exec` reads the placeholder as a path and not as an option, the way
    // `{}` already does.
    if starts_with_dash(stripped) {
        path.into_os_string()
    } else {
        stripped.to_owned().into_os_string()
    }
}

/// Removes the basename from the path.
pub fn dirname(path: &Path) -> OsString {
    path.parent()
        .map(|p| {
            if p == OsStr::new("") {
                OsString::from(".")
            } else {
                p.as_os_str().to_owned()
            }
        })
        .unwrap_or_else(|| path.as_os_str().to_owned())
}

#[cfg(test)]
mod path_tests {
    use super::*;
    use std::path::MAIN_SEPARATOR_STR;

    fn correct(input: &str) -> String {
        input.replace('/', MAIN_SEPARATOR_STR)
    }

    macro_rules! func_tests {
        ($($name:ident: $func:ident for $input:expr => $output:expr)+) => {
            $(
                #[test]
                fn $name() {
                    let input_path = PathBuf::from(&correct($input));
                    let output_string = OsString::from(correct($output));
                    assert_eq!($func(&input_path), output_string);
                }
            )+
        }
    }

    func_tests! {
        remove_ext_simple:  remove_extension  for  "foo.txt"      =>  "foo"
        remove_ext_dir:     remove_extension  for  "dir/foo.txt"  =>  "dir/foo"
        hidden:             remove_extension  for  ".foo"         =>  ".foo"
        remove_ext_utf8:    remove_extension  for  "💖.txt"       =>  "💖"
        remove_ext_empty:   remove_extension  for  ""             =>  ""
        remove_ext_dash:    remove_extension  for  "./-rf.jpg"    =>  "./-rf"
        remove_ext_dash_dir: remove_extension for  "dir/-rf.jpg"  =>  "dir/-rf"

        basename_simple:  basename  for  "foo.txt"      =>  "foo.txt"
        basename_dir:     basename  for  "dir/foo.txt"  =>  "foo.txt"
        basename_empty:   basename  for  ""             =>  ""
        basename_utf8_0:  basename  for  "💖/foo.txt"   =>  "foo.txt"
        basename_utf8_1:  basename  for  "dir/💖.txt"   =>  "💖.txt"

        dirname_simple:  dirname  for  "foo.txt"      =>  "."
        dirname_dir:     dirname  for  "dir/foo.txt"  =>  "dir"
        dirname_utf8_0:  dirname  for  "💖/foo.txt"   =>  "💖"
        dirname_utf8_1:  dirname  for  "dir/💖.txt"   =>  "dir"
    }

    #[test]
    fn basename_for_exec_keeps_parent_for_dash_name() {
        assert_eq!(
            basename_for_exec(Path::new(&correct("dir/-rf.jpg"))),
            OsString::from(correct("dir/-rf.jpg"))
        );
        assert_eq!(
            basename_for_exec(Path::new("-rf.jpg")),
            OsString::from(correct("./-rf.jpg"))
        );
    }

    #[test]
    #[cfg(windows)]
    fn dirname_root() {
        assert_eq!(dirname(&PathBuf::from("C:")), OsString::from("C:"));
        assert_eq!(dirname(&PathBuf::from("\\")), OsString::from("\\"));
    }

    #[test]
    #[cfg(not(windows))]
    fn dirname_root() {
        assert_eq!(dirname(&PathBuf::from("/")), OsString::from("/"));
    }
}
