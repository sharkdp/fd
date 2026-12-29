#[cfg(not(unix))]
use std::borrow::Cow;
use std::io::{self, Write};
#[cfg(not(unix))]
use std::path::Path;

use lscolors::{Indicator, LsColors, Style};

use crate::config::Config;
use crate::dir_entry::DirEntry;
use crate::fmt::FormatTemplate;
use crate::hyperlink::PathUrl;
#[cfg(unix)]
use crate::sanitize::sanitize_bytes_for_term;
use crate::sanitize::sanitize_for_term;

// TODO: when std::path::SEPARATORS is stabilized, use that.
// See https://github.com/rust-lang/rust/issues/153106
#[cfg(not(windows))]
const PATH_SEPARATORS: char = std::path::MAIN_SEPARATOR;

#[cfg(windows)]
const PATH_SEPARATORS: &[char] = &['\\', '/'];

fn replace_path_separator(path: &str, new_path_separator: &str) -> String {
    path.replace(PATH_SEPARATORS, new_path_separator)
}

// TODO: this function is performance critical and can probably be optimized
pub fn print_entry<W: Write>(stdout: &mut W, entry: &DirEntry, config: &Config) -> io::Result<()> {
    let mut has_hyperlink = false;
    if config.hyperlink
        && let Some(url) = PathUrl::new(entry.path())
    {
        write!(stdout, "\x1B]8;;{url}\x1B\\")?;
        has_hyperlink = true;
    }

    if let Some(ref format) = config.format {
        print_entry_format(stdout, entry, config, format)?;
    } else if let Some(ref ls_colors) = config.ls_colors {
        print_entry_colorized(stdout, entry, config, ls_colors)?;
    } else {
        print_entry_uncolorized(stdout, entry, config)?;
    };

    if has_hyperlink {
        write!(stdout, "\x1B]8;;\x1B\\")?;
    }

    if config.null_separator {
        write!(stdout, "\0")
    } else {
        writeln!(stdout)
    }
}

// Display a trailing slash if the path is a directory and the config option is enabled.
// If the path_separator option is set, display that instead.
// The trailing slash will not be colored.
#[inline]
fn print_trailing_slash<W: Write>(
    stdout: &mut W,
    entry: &DirEntry,
    config: &Config,
    style: Option<&Style>,
) -> io::Result<()> {
    if entry.file_type().is_some_and(|ft| ft.is_dir()) {
        write!(
            stdout,
            "{}",
            style
                .map(Style::to_nu_ansi_term_style)
                .unwrap_or_default()
                .paint(&config.actual_path_separator)
        )?;
    }
    Ok(())
}

// TODO: this function is performance critical and can probably be optimized
fn print_entry_format<W: Write>(
    stdout: &mut W,
    entry: &DirEntry,
    config: &Config,
    format: &FormatTemplate,
) -> io::Result<()> {
    let output = format.generate(
        entry.stripped_path(config),
        config.path_separator.as_deref(),
    );

    #[cfg(not(unix))]
    return print_entry_format_base(stdout, &output, config);

    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;

        if config.interactive_terminal {
            print_entry_format_base(stdout, &output, config)
        } else {
            // Preserve the original path bytes when stdout is not an interactive terminal.
            stdout.write_all(output.as_os_str().as_bytes())
        }
    }
}

fn print_entry_format_base<W: Write>(
    stdout: &mut W,
    output: &std::ffi::OsStr,
    config: &Config,
) -> io::Result<()> {
    let s = output.to_string_lossy();
    write!(
        stdout,
        "{}",
        sanitize_for_term(&s, config.interactive_terminal)
    )
}

// TODO: this function is performance critical and can probably be optimized
#[cfg(unix)]
fn print_entry_colorized<W: Write>(
    stdout: &mut W,
    entry: &DirEntry,
    config: &Config,
    ls_colors: &LsColors,
) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;

    let path = entry.stripped_path(config);
    let bytes = path.as_os_str().as_bytes();

    // The displayed path is the parent directory (styled as a directory)
    // followed by the file name (styled according to the file itself).
    let (parent_bytes, file_bytes) = match path.file_name() {
        Some(file_name) => bytes.split_at(bytes.len() - file_name.as_bytes().len()),
        None => (&bytes[..0], bytes),
    };

    if !parent_bytes.is_empty() {
        let parent_str = sanitize_bytes_for_term(parent_bytes).to_string();
        let parent_str = match config.path_separator {
            Some(ref separator) => replace_path_separator(&parent_str, separator),
            None => parent_str,
        };

        let style = ls_colors
            .style_for_indicator(Indicator::Directory)
            .map(Style::to_nu_ansi_term_style)
            .unwrap_or_default();
        // We explicitly use prefix/suffix instead of paint so that we can use Sanitized
        write!(stdout, "{}{}{}", style.prefix(), parent_str, style.suffix())?;
    }

    let style = entry
        .style(ls_colors)
        .map(Style::to_nu_ansi_term_style)
        .unwrap_or_default();
    // We explicitly use prefix/suffix instead of paint so that we can use Sanitized
    write!(
        stdout,
        "{}{}{}",
        style.prefix(),
        sanitize_bytes_for_term(file_bytes),
        style.suffix()
    )?;

    print_trailing_slash(
        stdout,
        entry,
        config,
        ls_colors.style_for_indicator(Indicator::Directory),
    )
}

// TODO: this function is performance critical and can probably be optimized
#[cfg(not(unix))]
fn print_entry_colorized<W: Write>(
    stdout: &mut W,
    entry: &DirEntry,
    config: &Config,
    ls_colors: &LsColors,
) -> io::Result<()> {
    let path = entry.stripped_path(config);
    let path_str = sanitize_path_for_color(path);

    // The displayed path is the parent directory (styled as a directory)
    // followed by the file name (styled according to the file itself).
    let offset = match path.file_name() {
        Some(file_name) => path_str.len() - sanitize_path_for_color(Path::new(file_name)).len(),
        None => 0,
    };

    if offset > 0 {
        let mut parent_str = Cow::from(&path_str[..offset]);
        if let Some(ref separator) = config.path_separator {
            *parent_str.to_mut() = replace_path_separator(&parent_str, separator);
        }

        let style = ls_colors
            .style_for_indicator(Indicator::Directory)
            .map(Style::to_nu_ansi_term_style)
            .unwrap_or_default();
        // We explicitly use prefix/suffix instead of paint so that we can use Sanitized
        write!(stdout, "{}{}{}", style.prefix(), parent_str, style.suffix())?;
    }

    let style = entry
        .style(ls_colors)
        .map(Style::to_nu_ansi_term_style)
        .unwrap_or_default();
    // We explicitly use prefix/suffix instead of paint so that we can use Sanitized
    write!(
        stdout,
        "{}{}{}",
        style.prefix(),
        &path_str[offset..],
        style.suffix()
    )?;

    print_trailing_slash(
        stdout,
        entry,
        config,
        ls_colors.style_for_indicator(Indicator::Directory),
    )
}

/// Sanitize a path for colorized output. On unix, invalid UTF-8 bytes are
/// escaped rather than replaced with U+FFFD.
#[cfg(not(unix))]
fn sanitize_path_for_color(path: &Path) -> Cow<'_, str> {
    Cow::Owned(sanitize_for_term(&path.to_string_lossy(), true).to_string())
}

// TODO: this function is performance critical and can probably be optimized
fn print_entry_uncolorized_base<W: Write>(
    stdout: &mut W,
    entry: &DirEntry,
    config: &Config,
) -> io::Result<()> {
    let path = entry.stripped_path(config);

    let mut path_string = path.to_string_lossy();
    if let Some(ref separator) = config.path_separator {
        *path_string.to_mut() = replace_path_separator(&path_string, separator);
    }
    let safe = sanitize_for_term(&path_string, config.interactive_terminal);
    write!(stdout, "{safe}")?;
    print_trailing_slash(stdout, entry, config, None)
}

#[cfg(not(unix))]
fn print_entry_uncolorized<W: Write>(
    stdout: &mut W,
    entry: &DirEntry,
    config: &Config,
) -> io::Result<()> {
    print_entry_uncolorized_base(stdout, entry, config)
}

#[cfg(unix)]
fn write_path_bytes<W: Write>(
    stdout: &mut W,
    path: &std::path::Path,
    path_separator: Option<&str>,
) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    use std::path::Component;

    let Some(separator) = path_separator else {
        return stdout.write_all(path.as_os_str().as_bytes());
    };
    let separator = separator.as_bytes();
    let mut needs_separator = false;
    for component in path.components() {
        match component {
            Component::RootDir => {
                stdout.write_all(separator)?;
                needs_separator = false;
            }
            _ => {
                if needs_separator {
                    stdout.write_all(separator)?;
                }
                stdout.write_all(component.as_os_str().as_bytes())?;
                needs_separator = true;
            }
        }
    }
    Ok(())
}

#[cfg(unix)]
fn print_entry_uncolorized<W: Write>(
    stdout: &mut W,
    entry: &DirEntry,
    config: &Config,
) -> io::Result<()> {
    if config.interactive_terminal {
        print_entry_uncolorized_base(stdout, entry, config)
    } else {
        // Piped output: raw bytes so invalid UTF-8 filenames reach downstream tools intact.
        let path = entry.stripped_path(config);
        write_path_bytes(stdout, path, config.path_separator.as_deref())?;
        print_trailing_slash(stdout, entry, config, None)
    }
}
