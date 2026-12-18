//! `key:generate`: write a fresh `APP_KEY` into the project's `.env`, with the
//! Laravel for Rust reference's name and effect. The key signs the session cookie
//! (see `Config::app_key`), so rotating it signs everyone out. It needs no
//! database: it runs in a fresh checkout, before `migrate`.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

use rand::distr::{Alphanumeric, SampleString};

use super::Outcome;

/// Generate a new `APP_KEY` and write it to `.env` in the current directory,
/// creating the file when there is none and leaving every other variable as it
/// was. The key itself is never printed.
pub fn generate() -> Outcome {
    let path = Path::new(".env");
    let existing = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Outcome::error(format!("Reading .env failed: {error}")),
    };

    // 64 alphanumeric characters: dotenv-safe unquoted, and as long as the
    // ephemeral signing key `local` and `testing` fall back to.
    let key = Alphanumeric.sample_string(&mut rand::rng(), 64);
    match write(path, &with_app_key(&existing, &key)) {
        Ok(()) => Outcome::line("Application key set successfully.".to_owned()),
        Err(error) => Outcome::error(format!("Writing .env failed: {error}")),
    }
}

/// The `.env` text with `APP_KEY` set to `key`: the existing line is replaced in
/// place (duplicates go, so exactly one key remains), a missing one is appended,
/// and every other line — comments and blanks included — stays untouched.
fn with_app_key(existing: &str, key: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut replaced = false;
    for line in existing.lines() {
        if is_app_key(line) {
            if !replaced {
                lines.push(format!("APP_KEY={key}"));
                replaced = true;
            }
        } else {
            lines.push(line.to_owned());
        }
    }
    if !replaced {
        lines.push(format!("APP_KEY={key}"));
    }
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// Whether a `.env` line assigns `APP_KEY` (an `export` prefix and spaces around
/// the `=` still count; a commented-out line does not).
fn is_app_key(line: &str) -> bool {
    let line = line.trim();
    let line = line.strip_prefix("export ").map_or(line, str::trim_start);
    line.strip_prefix("APP_KEY")
        .is_some_and(|rest| rest.trim_start().starts_with('='))
}

/// Write `text` to `path`, creating it readable only by its owner where the
/// platform has file modes: a fresh `.env` holds a secret from its first byte.
/// An existing file keeps its permissions.
fn write(path: &Path, text: &str) -> std::io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::with_app_key;

    #[test]
    fn a_commented_key_is_left_alone_and_a_real_one_appended() {
        let text = with_app_key("# APP_KEY=old\nAPP_ENV=local", "new-key");
        assert_eq!(text, "# APP_KEY=old\nAPP_ENV=local\nAPP_KEY=new-key\n");
    }

    #[test]
    fn duplicates_collapse_to_the_first_line() {
        let text = with_app_key("APP_KEY=one\nAPP_ENV=local\nexport APP_KEY = two\n", "new-key");
        assert_eq!(text, "APP_KEY=new-key\nAPP_ENV=local\n");
    }
}
