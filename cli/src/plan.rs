//! Every change a generator wants, kept in memory until all of them are known to succeed, so a
//! failed generator writes nothing.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::layout::Framework;

pub struct Plan {
    root: PathBuf,
    /// The framework the project records, which the generators and `sync` dispatch on.
    framework: Framework,
    /// New contents by path relative to the root; `created` tells new files from edited ones.
    changes: BTreeMap<String, Change>,
}

struct Change {
    contents: String,
    created: bool,
}

impl Plan {
    pub fn new(root: PathBuf) -> Self {
        Self {
            framework: Framework::of(&root),
            root,
            changes: BTreeMap::new(),
        }
    }

    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    pub fn framework(&self) -> Framework {
        self.framework
    }

    /// Whether `file` exists, counting the files this plan creates.
    pub fn exists(&self, file: &str) -> bool {
        self.changes.contains_key(file) || self.root.join(file).exists()
    }

    pub fn create(&mut self, file: &str, contents: String) -> Result<(), String> {
        if self.exists(file) {
            return Err(format!("`{file}` already exists; nothing was written"));
        }

        self.changes.insert(
            file.to_owned(),
            Change {
                contents,
                created: true,
            },
        );

        Ok(())
    }

    /// Appends `addition` to `file`, creating it with `header` first when it is missing.
    pub fn append(&mut self, file: &str, header: &str, addition: &str) -> Result<(), String> {
        if !self.exists(file) {
            return self.create(file, format!("{header}\n{addition}"));
        }

        let current = self.read(file)?;
        self.update(file, format!("{}\n{addition}", current.trim_end()));

        Ok(())
    }

    /// Declares a module (`pub mod billing;`) in `file`, after its last declaration of the same kind,
    /// or at the end. Does nothing when the declaration is there: it never moves the user's code.
    pub fn declare(&mut self, file: &str, declaration: &str) -> Result<(), String> {
        let current = self.read(file)?;

        if current.lines().any(|line| line.trim() == declaration) {
            return Ok(());
        }

        let keyword = if declaration.starts_with("pub mod ") {
            "pub mod "
        } else {
            "mod "
        };
        let mut lines: Vec<&str> = current.lines().collect();
        let position = lines
            .iter()
            .rposition(|line| line.starts_with(keyword))
            .map_or(lines.len(), |last| last + 1);
        // In this repository, keep new modules out of a block the project template skips...
        let position = if lines
            .get(position)
            .is_some_and(|line| line.contains("cleanstack:skip:end"))
        {
            position + 1
        } else {
            position
        };
        lines.insert(position, declaration);
        self.update(file, lines.join("\n") + "\n");

        Ok(())
    }

    /// Adds `dependency` (such as `jiff.workspace = true`) to the `[dependencies]` of the manifest
    /// `file`, as `cargo add` would, unless the crate is there already.
    pub fn depend(&mut self, file: &str, dependency: &str) -> Result<(), String> {
        let current = self.read(file)?;
        let name = dependency.split(['.', ' ', '=']).next().unwrap_or(dependency);

        let mut lines: Vec<&str> = current.lines().collect();
        if lines
            .iter()
            .any(|line| line.split(['.', ' ', '=']).next() == Some(name))
        {
            return Ok(());
        }
        let section = lines
            .iter()
            .position(|line| line.trim() == "[dependencies]")
            .ok_or_else(|| format!("{file} has no [dependencies] section"))?;
        lines.insert(section + 1, dependency);
        self.update(file, lines.join("\n") + "\n");

        Ok(())
    }

    /// Replaces the contents of `file`, which exists, after the caller edited them with care.
    pub fn replace(&mut self, file: &str, contents: String) {
        self.update(file, contents);
    }

    /// Writes the whole of `file`, a file the CLI owns (a registry). Leaves it alone when unchanged.
    pub fn write(&mut self, file: &str, contents: String) {
        if self.read(file).is_ok_and(|current| current == contents) {
            return;
        }

        if self.exists(file) {
            self.update(file, contents);
        } else {
            self.changes.insert(
                file.to_owned(),
                Change {
                    contents,
                    created: true,
                },
            );
        }
    }

    /// The names of the directories inside `directory`, counting the ones this plan creates.
    pub fn directories(&self, directory: &str) -> Vec<String> {
        self.entries(directory, true)
    }

    /// The names of the files inside `directory`, counting the ones this plan creates.
    pub fn files(&self, directory: &str) -> Vec<String> {
        self.entries(directory, false)
    }

    pub fn read(&self, file: &str) -> Result<String, String> {
        match self.changes.get(file) {
            Some(change) => Ok(change.contents.clone()),
            None => fs::read_to_string(self.root.join(file)).map_err(|error| format!("{file}: {error}")),
        }
    }

    fn entries(&self, directory: &str, directories: bool) -> Vec<String> {
        let mut names = std::collections::BTreeSet::new();

        if let Ok(entries) = fs::read_dir(self.root.join(directory)) {
            for entry in entries.flatten() {
                if entry.path().is_dir() == directories {
                    names.insert(entry.file_name().to_string_lossy().into_owned());
                }
            }
        }

        let prefix = format!("{directory}/");
        for file in self.changes.keys() {
            if let Some(rest) = file.strip_prefix(&prefix) {
                match rest.split_once('/') {
                    Some((child, _)) if directories => names.insert(child.to_owned()),
                    None if !directories => names.insert(rest.to_owned()),
                    _ => false,
                };
            }
        }

        names.into_iter().collect()
    }

    /// The files this plan creates and the ones it changes.
    pub fn files_changed(&self) -> (Vec<String>, Vec<String>) {
        let (created, updated): (Vec<_>, Vec<_>) = self.changes.iter().partition(|(_, change)| change.created);
        let names = |changes: Vec<(&String, &Change)>| changes.into_iter().map(|(file, _)| file.clone()).collect();

        (names(created), names(updated))
    }

    /// Writes every change, then formats the files it wrote; returns warnings.
    pub fn apply(&self) -> Result<Vec<String>, String> {
        for (file, change) in &self.changes {
            let path = self.root.join(file);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|error| format!("{file}: {error}"))?;
            }
            fs::write(&path, &change.contents).map_err(|error| format!("{file}: {error}"))?;
        }

        let mut warnings = Vec::new();
        if !self.format() {
            warnings.push("rustfmt was not available; run `cargo fmt --all` before committing".to_owned());
        }
        if !self.format_pages() {
            warnings.push("could not format the pages; run `npm install` and `npm run check:fix`".to_owned());
        }

        Ok(warnings)
    }

    fn update(&mut self, file: &str, contents: String) {
        let created = self.changes.get(file).is_some_and(|change| change.created);
        self.changes.insert(file.to_owned(), Change { contents, created });
    }

    /// Lays out the React pages it wrote as `npm run check` expects, with the project's own
    /// formatter (Vite+), when its dependencies are installed.
    fn format_pages(&self) -> bool {
        let pages: Vec<&String> = self.changes.keys().filter(|file| file.ends_with(".tsx")).collect();
        let formatter = self.root.join("node_modules/.bin/vp");

        if pages.is_empty() {
            return true;
        }
        if !formatter.is_file() {
            return false;
        }

        Command::new(formatter)
            .arg("fmt")
            .args(&pages)
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    fn format(&self) -> bool {
        let files: Vec<&String> = self.changes.keys().filter(|file| file.ends_with(".rs")).collect();

        if files.is_empty() {
            return true;
        }

        Command::new("rustfmt")
            .args(["--edition", "2024"])
            .args(&files)
            .current_dir(&self.root)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }
}
