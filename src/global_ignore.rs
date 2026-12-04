use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// A global ignore file, possibly rewritten so filesystem-absolute patterns
/// match paths relative to the working directory.
///
/// `ignore` builds this file with the working directory as its root and treats
/// a leading `/` as "anchored to that root", not as a filesystem path. A line
/// like `/home/user/.opam` would otherwise become the glob `home/user/.opam`.
pub struct PreparedIgnore {
    path: PathBuf,
    cleanup: Option<PathBuf>,
}

impl PreparedIgnore {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for PreparedIgnore {
    fn drop(&mut self) {
        if let Some(path) = self.cleanup.take()
            && let Err(err) = fs::remove_file(&path)
        {
            print_error!("Could not remove temporary ignore file: {}", err);
        }
    }
}

pub fn prepare(ignore_file: &Path) -> PreparedIgnore {
    let Ok(content) = fs::read_to_string(ignore_file) else {
        return PreparedIgnore {
            path: ignore_file.to_path_buf(),
            cleanup: None,
        };
    };
    let Ok(cwd) = env::current_dir() else {
        return PreparedIgnore {
            path: ignore_file.to_path_buf(),
            cleanup: None,
        };
    };
    let Some(rewritten) = rewrite_absolute_patterns(&content, &cwd) else {
        return PreparedIgnore {
            path: ignore_file.to_path_buf(),
            cleanup: None,
        };
    };

    match write_temp(&rewritten) {
        Ok(path) => PreparedIgnore {
            path: path.clone(),
            cleanup: Some(path),
        },
        Err(err) => {
            print_error!("Could not rewrite global ignore file: {}", err);
            PreparedIgnore {
                path: ignore_file.to_path_buf(),
                cleanup: None,
            }
        }
    }
}

fn write_temp(content: &str) -> io::Result<PathBuf> {
    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = env::temp_dir().join(format!("fd-global-ignore-{}-{seq}", std::process::id()));
    let mut file = fs::File::create(&path)?;
    file.write_all(content.as_bytes())?;
    Ok(path)
}

/// Returns rewritten file text when at least one absolute pattern changed.
fn rewrite_absolute_patterns(content: &str, cwd: &Path) -> Option<String> {
    let mut changed = false;
    let mut out = String::with_capacity(content.len());
    for line in content.split_inclusive('\n') {
        let (body, newline) = line
            .strip_suffix('\n')
            .map(|body| (body, "\n"))
            .unwrap_or((line, ""));
        let rewritten = rewrite_line(body, cwd);
        changed |= rewritten != body;
        out.push_str(&rewritten);
        out.push_str(newline);
    }
    changed.then_some(out)
}

fn rewrite_line(line: &str, cwd: &Path) -> String {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('\\') {
        return line.to_string();
    }
    let (negation, pattern) = match trimmed.strip_prefix('!') {
        Some(rest) => ("!", rest),
        None => ("", trimmed),
    };
    let directory_only = pattern.ends_with('/');
    let pattern_body = pattern.trim_end_matches('/');
    if pattern_body.is_empty() || !Path::new(pattern_body).is_absolute() {
        return line.to_string();
    }

    let mut patterns = Vec::new();
    if let Some(relative) = relativize(pattern_body, cwd) {
        patterns.push(suffix(relative, directory_only));
    }
    for absolute in absolute_globs(pattern_body) {
        let pattern = suffix(absolute, directory_only);
        if !patterns.contains(&pattern) {
            patterns.push(pattern);
        }
    }
    if patterns.is_empty() {
        return line.to_string();
    }
    patterns
        .into_iter()
        .map(|pattern| format!("{negation}{pattern}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn suffix(pattern: String, directory_only: bool) -> String {
    if directory_only {
        format!("{pattern}/")
    } else {
        pattern
    }
}

fn relativize(pattern: &str, cwd: &Path) -> Option<String> {
    let pattern_path = Path::new(pattern);
    if let Some(relative) = relative_to(pattern_path, cwd) {
        return Some(relative);
    }
    let cwd = fs::canonicalize(cwd).ok()?;
    let pattern_path = canonicalize_pattern(pattern_path)?;
    relative_to(&pattern_path, &cwd)
}

fn relative_to(pattern: &Path, root: &Path) -> Option<String> {
    let relative = pattern.strip_prefix(root).ok()?;
    if relative.as_os_str().is_empty() {
        return None;
    }
    let relative = relative.to_str()?.replace('\\', "/");
    Some(format!("/{relative}"))
}

/// Glob that matches this absolute path even when the walker does not strip
/// the working directory (an explicit search path outside it).
fn absolute_globs(pattern: &str) -> Vec<String> {
    let mut globs = Vec::new();
    if let Some(glob) = anywhere_glob(pattern) {
        globs.push(glob);
    }
    if let Some(canonical) = canonicalize_pattern(Path::new(pattern))
        && let Some(text) = canonical.to_str()
        && let Some(glob) = anywhere_glob(text)
        && !globs.contains(&glob)
    {
        globs.push(glob);
    }
    globs
}

fn anywhere_glob(pattern: &str) -> Option<String> {
    let without_root = pattern.trim_start_matches(['/', '\\']);
    if without_root.is_empty() {
        return None;
    }
    Some(format!("**/{without_root}"))
}

fn canonicalize_pattern(pattern: &Path) -> Option<PathBuf> {
    let mut missing = Vec::new();
    let mut current = pattern;
    loop {
        if current.exists() {
            let mut canonical = fs::canonicalize(current).ok()?;
            for part in missing.iter().rev() {
                canonical.push(part);
            }
            return Some(canonical);
        }
        missing.push(current.file_name()?.to_os_string());
        current = current.parent()?;
    }
}
