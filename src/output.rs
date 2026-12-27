use std::borrow::Cow;
use std::io::{self, Write};

use lscolors::{Indicator, LsColors, Style};

use crate::config::Config;
use crate::dir_entry::DirEntry;
use crate::fmt::FormatTemplate;
use crate::hyperlink::PathUrl;
use crate::sanitize::sanitize_for_term;
#[cfg(unix)]
use crate::sanitize::write_sanitized_bytes;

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

#[cfg(unix)]
fn replace_path_separator_bytes(path: &[u8], new_path_separator: &str) -> Vec<u8> {
    let separator = new_path_separator.as_bytes();
    let mut result = Vec::with_capacity(path.len());
    for &byte in path {
        if byte == b'/' {
            result.extend_from_slice(separator);
        } else {
            result.push(byte);
        }
    }
    result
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
    let path_bytes = path.as_os_str().as_bytes();
    let mut offset = 0;
    if let Some(parent) = path.parent() {
        offset = parent.as_os_str().as_bytes().len();
        while offset < path_bytes.len() && path_bytes[offset] == b'/' {
            offset += 1;
        }
    }

    if offset > 0 {
        let parent_bytes: Cow<'_, [u8]> = if let Some(ref separator) = config.path_separator {
            Cow::Owned(replace_path_separator_bytes(
                &path_bytes[..offset],
                separator,
            ))
        } else {
            Cow::Borrowed(&path_bytes[..offset])
        };
        let style = ls_colors
            .style_for_indicator(Indicator::Directory)
            .map(Style::to_nu_ansi_term_style)
            .unwrap_or_default();
        write!(stdout, "{}", style.prefix())?;
        write_sanitized_bytes(stdout, &parent_bytes)?;
        write!(stdout, "{}", style.suffix())?;
    }

    let style = entry
        .style(ls_colors)
        .map(Style::to_nu_ansi_term_style)
        .unwrap_or_default();
    write!(stdout, "{}", style.prefix())?;
    write_sanitized_bytes(stdout, &path_bytes[offset..])?;
    write!(stdout, "{}", style.suffix())?;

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
    let mut offset = 0;
    let path = entry.stripped_path(config);
    let path_str = path.to_string_lossy();

    if let Some(parent) = path.parent() {
        offset = parent.to_string_lossy().len();
        for c in path_str[offset..].chars() {
            if std::path::is_separator(c) {
                offset += c.len_utf8();
            } else {
                break;
            }
        }
    }

    if offset > 0 {
        let mut parent_str = Cow::from(&path_str[..offset]);
        if let Some(ref separator) = config.path_separator {
            *parent_str.to_mut() = replace_path_separator(&parent_str, separator);
        }

        let style = ls_colors
            .style_for_indicator(Indicator::Directory)
            .map(Style::to_nu_ansi_term_style)
            .unwrap_or_default();
        let safe_parent = sanitize_for_term(&parent_str, true);
        // We explicitly use prefix/suffix instead of paint so that we can use Sanitized
        write!(
            stdout,
            "{}{}{}",
            style.prefix(),
            safe_parent,
            style.suffix()
        )?;
    }

    let style = entry
        .style(ls_colors)
        .map(Style::to_nu_ansi_term_style)
        .unwrap_or_default();
    let safe_basename = sanitize_for_term(&path_str[offset..], true);
    // We explicitly use prefix/suffix instead of paint so that we can use Sanitized
    write!(
        stdout,
        "{}{}{}",
        style.prefix(),
        safe_basename,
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
fn print_entry_uncolorized<W: Write>(
    stdout: &mut W,
    entry: &DirEntry,
    config: &Config,
) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;

    if config.interactive_terminal || config.path_separator.is_some() {
        print_entry_uncolorized_base(stdout, entry, config)
    } else {
        // Piped output: raw bytes so invalid UTF-8 filenames reach downstream tools intact.
        stdout.write_all(entry.stripped_path(config).as_os_str().as_bytes())?;
        print_trailing_slash(stdout, entry, config, None)
    }
}
