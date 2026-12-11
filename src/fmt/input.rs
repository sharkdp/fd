use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::dir_entry::starts_with_dash;
use crate::filesystem::strip_current_dir;

/// Removes the parent component of the path
pub fn basename(path: &Path) -> &OsStr {
    path.file_name().unwrap_or(path.as_os_str())
}

/// The basename of `path`, or the path itself when the basename starts with `-`.
///
/// A command run with `--exec` reads an argument that starts with `-` as an
/// option. Prefixing a bare name would name a different file once the file is in
/// a subdirectory, so the only safe value is the path.
pub fn basename_for_argument(path: &Path) -> &OsStr {
    let name = basename(path);
    if starts_with_dash(Path::new(name)) {
        path.as_os_str()
    } else {
        name
    }
}

/// Builds the path without its extension, and keeps its `./` prefix.
fn path_without_extension(path: &Path) -> PathBuf {
    let dirname = dirname(path);
    let stem = path.file_stem().unwrap_or(path.as_os_str());

    PathBuf::from(dirname).join(stem)
}

/// Removes the extension from the path
pub fn remove_extension(path: &Path) -> OsString {
    let path = path_without_extension(path);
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

/// The basename without its extension, or the path without its extension when
/// the basename starts with `-`. See [`basename_for_argument`].
pub fn basename_no_ext_for_argument(path: &Path) -> OsString {
    if starts_with_dash(Path::new(basename(path))) {
        path_without_extension(path).into_os_string()
    } else {
        remove_extension(basename(path).as_ref())
    }
}

/// Removes the basename from the path.
pub fn dirname(path: &Path) -> OsString {
    let dir = path
        .parent()
        .map(|p| {
            if p == OsStr::new("") {
                OsString::from(".")
            } else {
                p.as_os_str().to_owned()
            }
        })
        .unwrap_or_else(|| path.as_os_str().to_owned());

    // Keep the `./` prefix on a directory that starts with `-`, so that a
    // command run with `--exec` reads the placeholder as a path and not as an
    // option.
    if starts_with_dash(Path::new(&dir)) {
        PathBuf::from(".").join(dir).into_os_string()
    } else {
        dir
    }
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
        dirname_dash:    dirname  for  "-d/file.txt"  =>  "./-d"

        basename_no_ext_simple: basename_no_ext_for_argument for "dir/foo.txt"  => "foo"
        basename_no_ext_dash:   basename_no_ext_for_argument for "dir/-rf.jpg"  => "dir/-rf"
        basename_no_ext_utf8:   basename_no_ext_for_argument for "dir/💖.txt"   => "💖"
    }

    #[test]
    fn basename_for_argument_keeps_the_path_for_a_dash_name() {
        assert_eq!(
            basename_for_argument(Path::new("./folder/-rf.jpg")),
            OsStr::new("./folder/-rf.jpg")
        );
        assert_eq!(
            basename_for_argument(Path::new("./-rf.jpg")),
            OsStr::new("./-rf.jpg")
        );
    }

    #[test]
    fn basename_for_argument_keeps_a_normal_name() {
        assert_eq!(
            basename_for_argument(Path::new("./folder/party.jpg")),
            OsStr::new("party.jpg")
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
