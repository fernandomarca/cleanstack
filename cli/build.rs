//! Assembles the project templates that `cleanstack new` writes (ADR 0004), one per framework
//! (ADR 0008), from the references in `../references/<framework>`: the files
//! `templates/<framework>/template.manifest` lists, without the lines between
//! `cleanstack:skip:start` and `cleanstack:skip:end`, plus `templates/<framework>/project/`.
//! Fails the build when an example word survives. Web code (ADR 0006) stays in the template,
//! with the list of web-only files, for `cleanstack new` to keep or leave out; the API stubs in
//! `templates/<framework>/api/` are indexed beside it.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

const SKIP_START: &str = "cleanstack:skip:start";
const SKIP_END: &str = "cleanstack:skip:end";
const WEB_START: &str = "cleanstack:web:start";
const WEB_END: &str = "cleanstack:web:end";
/// The template entry listing the web-only files, one per line; `write` turns it into `WEB`.
const WEB_INDEX: &str = ".cleanstack/web";
/// Files checked for the forbidden words; lock files and documentation are not.
const CODE_EXTENSIONS: [&str; 8] = ["rs", "ts", "tsx", "toml", "yml", "yaml", "html", "css"];

/// The frameworks with a template, as `layout::FRAMEWORKS` lists them.
const FRAMEWORKS: [&str; 2] = ["laravel-rust", "axum"];

fn main() {
    let cli = PathBuf::from(env("CARGO_MANIFEST_DIR"));
    let references = cli.join("../references");
    println!("cargo::rerun-if-env-changed=CLEANSTACK_BUNDLE");

    let files = if references.join("laravel-rust/core/domain/Cargo.toml").is_file() {
        let mut files = BTreeMap::new();
        for framework in FRAMEWORKS {
            for (relative, contents) in assemble(&cli, framework) {
                files.insert(format!("{framework}/{relative}"), contents);
            }
        }
        if let Ok(bundle) = std::env::var("CLEANSTACK_BUNDLE") {
            fs::write(&bundle, pack(&files)).unwrap_or_else(|error| panic!("{bundle}: {error}"));
        }
        files
    } else {
        let bundle = cli.join("template.bundle");
        println!("cargo::rerun-if-changed=template.bundle");
        let packed = fs::read(&bundle).unwrap_or_else(|_| {
            panic!(
                "outside the repository, the template comes from {}, which is missing",
                bundle.display()
            )
        });
        unpack(&packed)
    };

    write(&cli, &files);
}

/// One framework's template from the repository's files, checked for leaking example code.
fn assemble(cli: &Path, framework: &str) -> BTreeMap<String, Vec<u8>> {
    let repository = &cli.join("../references").join(framework);
    let manifest = Manifest::read(&cli.join(format!("templates/{framework}/template.manifest")));

    println!("cargo::rerun-if-changed=templates/{framework}/template.manifest");
    println!("cargo::rerun-if-changed=templates/{framework}/project");

    let mut files = BTreeMap::new();
    let mut problems = Vec::new();
    let stubs = cli.join(format!("templates/{framework}/api"));

    for include in manifest.include.iter().chain(&manifest.web) {
        let path = repository.join(include);
        assert!(
            path.exists(),
            "template.manifest lists `{include}`, which does not exist"
        );
        println!("cargo::rerun-if-changed={}", path.display());

        for file in walk(&path) {
            let relative = file
                .strip_prefix(repository)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let contents = fs::read(&file).unwrap();
            let contents = match String::from_utf8(contents) {
                Ok(text) => {
                    check_web_blocks(&relative, &text, &stubs);
                    process(&relative, &text, &manifest.forbid, &mut problems).into_bytes()
                }
                Err(binary) => binary.into_bytes(),
            };
            files.insert(relative, contents);
        }
    }

    let project = cli.join(format!("templates/{framework}/project"));
    for file in walk(&project) {
        let relative = file
            .strip_prefix(&project)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let contents = fs::read(&file).unwrap();
        if let Ok(text) = std::str::from_utf8(&contents) {
            check_web_blocks(&relative, text, &stubs);
        }
        files.insert(relative, contents);
    }

    let web: Vec<&str> = files
        .keys()
        .filter(|file| {
            manifest
                .web
                .iter()
                .any(|web| *file == web || file.starts_with(&format!("{web}/")))
        })
        .map(String::as_str)
        .collect();
    let web = web.join("\n").into_bytes();
    files.insert(WEB_INDEX.to_owned(), web);

    assert!(
        problems.is_empty(),
        "the project template would leak example code:\n  {}\nWrap it in `cleanstack:skip:start` / `cleanstack:skip:end` \
         comments, or leave the file out of cli/templates/{framework}/template.manifest.",
        problems.join("\n  ")
    );

    files
}

/// One file after another: its path on a line, its length in bytes on the next, then its bytes.
fn pack(files: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut packed = Vec::new();
    for (relative, contents) in files {
        packed.extend_from_slice(format!("{relative}\n{}\n", contents.len()).as_bytes());
        packed.extend_from_slice(contents);
    }
    packed
}

fn unpack(mut packed: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    let line = |packed: &mut &[u8]| -> String {
        let end = packed
            .iter()
            .position(|byte| *byte == b'\n')
            .expect("a broken template.bundle");
        let line = String::from_utf8(packed[..end].to_vec()).expect("a broken template.bundle");
        *packed = &packed[end + 1..];
        line
    };

    while !packed.is_empty() {
        let relative = line(&mut packed);
        let length: usize = line(&mut packed).parse().expect("a broken template.bundle");
        files.insert(relative, packed[..length].to_vec());
        packed = &packed[length..];
    }

    files
}

/// Writes the files into `OUT_DIR` and the index `new.rs` includes: one module per framework,
/// holding its files, the web-only ones among them, and its API stubs.
fn write(cli: &Path, files: &BTreeMap<String, Vec<u8>>) {
    let out = PathBuf::from(env("OUT_DIR")).join("template");
    let _ = fs::remove_dir_all(&out);

    let mut index = String::new();
    for framework in FRAMEWORKS {
        let module = framework.replace('-', "_");
        let prefix = format!("{framework}/");
        writeln!(index, "pub mod {module} {{").unwrap();
        index.push_str("    pub static FILES: &[(&str, &[u8])] = &[\n");
        for (relative, contents) in files {
            let Some(relative) = relative.strip_prefix(&prefix) else {
                continue;
            };
            if relative == WEB_INDEX {
                continue;
            }
            let target = out.join(framework).join(relative);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::write(&target, contents).unwrap();
            writeln!(
                index,
                "        ({relative:?}, include_bytes!({:?})),",
                target.display().to_string()
            )
            .unwrap();
        }
        index.push_str("    ];\n");

        let web = files
            .get(&format!("{prefix}{WEB_INDEX}"))
            .map(|web| String::from_utf8_lossy(web).into_owned())
            .unwrap_or_default();
        index.push_str("    pub static WEB: &[&str] = &[\n");
        for file in web.lines() {
            writeln!(index, "        {file:?},").unwrap();
        }
        index.push_str("    ];\n");

        let stubs = cli.join(format!("templates/{framework}/api"));
        println!("cargo::rerun-if-changed={}", stubs.display());
        index.push_str("    pub static API_STUBS: &[(&str, &str)] = &[\n");
        for stub in walk(&stubs) {
            let name = stub.strip_prefix(&stubs).unwrap().to_string_lossy().replace('\\', "/");
            let name = name
                .strip_suffix(".stub")
                .unwrap_or_else(|| panic!("{name}: API stubs end in .stub"));
            writeln!(
                index,
                "        ({name:?}, include_str!({:?})),",
                stub.display().to_string()
            )
            .unwrap();
        }
        index.push_str("    ];\n}\n");
    }

    fs::write(PathBuf::from(env("OUT_DIR")).join("template.rs"), index).unwrap();
}

struct Manifest {
    include: Vec<String>,
    web: Vec<String>,
    forbid: Vec<String>,
}

impl Manifest {
    fn read(path: &Path) -> Self {
        let mut manifest = Self {
            include: Vec::new(),
            web: Vec::new(),
            forbid: Vec::new(),
        };
        let mut section = "";

        for line in fs::read_to_string(path).unwrap().lines().map(str::trim) {
            match line {
                "" => {}
                _ if line.starts_with('#') => {}
                "[include]" | "[web]" | "[forbid]" => section = line,
                _ if section == "[include]" => manifest.include.push(line.to_owned()),
                _ if section == "[web]" => manifest.web.push(line.to_owned()),
                _ if section == "[forbid]" => manifest.forbid.push(line.to_owned()),
                _ => panic!("template.manifest: `{line}` is outside [include], [web] and [forbid]"),
            }
        }

        manifest
    }
}

fn process(file: &str, text: &str, forbid: &[String], problems: &mut Vec<String>) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut skipping = None;

    for (number, line) in text.lines().enumerate() {
        if line.contains(SKIP_START) {
            assert!(
                skipping.is_none(),
                "{file}:{}: `{SKIP_START}` inside another skipped block",
                number + 1
            );
            skipping = Some(number + 1);
        } else if line.contains(SKIP_END) {
            assert!(
                skipping.is_some(),
                "{file}:{}: `{SKIP_END}` without a start",
                number + 1
            );
            skipping = None;
        } else if skipping.is_none() {
            kept.push_str(line);
            kept.push('\n');
        }
    }

    if let Some(start) = skipping {
        panic!("{file}:{start}: `{SKIP_START}` is never closed");
    }

    let checked = Path::new(file)
        .extension()
        .is_some_and(|extension| CODE_EXTENSIONS.contains(&extension.to_string_lossy().as_ref()));
    if checked {
        for (number, line) in kept.lines().enumerate() {
            for word in line.split(|character: char| !character.is_alphanumeric() && character != '_') {
                if forbid.iter().any(|forbidden| forbidden == word) {
                    problems.push(format!(
                        "{file}: `{word}` in `{}` (line {} after skipping)",
                        line.trim(),
                        number + 1
                    ));
                }
            }
        }
    }

    kept
}

/// Fails the build on a web block that is never closed, nested or names a missing stub, so
/// `cleanstack new` can trust them.
fn check_web_blocks(file: &str, text: &str, stubs: &Path) {
    let mut open = None;

    for (number, line) in text.lines().enumerate() {
        if let Some(rest) = marker(line, WEB_START) {
            assert!(
                open.is_none(),
                "{file}:{}: `{WEB_START}` inside another web block",
                number + 1
            );
            open = Some(number + 1);
            if let Some(stub) = rest
                .split_whitespace()
                .next()
                .and_then(|word| word.strip_prefix("api="))
            {
                assert!(
                    stubs.join(format!("{stub}.stub")).is_file(),
                    "{file}:{}: no stub `{stub}` in {}",
                    number + 1,
                    stubs.display()
                );
            }
        } else if marker(line, WEB_END).is_some() {
            assert!(open.is_some(), "{file}:{}: `{WEB_END}` without a start", number + 1);
            open = None;
        }
    }

    if let Some(start) = open {
        panic!("{file}:{start}: `{WEB_START}` is never closed");
    }
}

/// What follows `token` on a marker line; a quoted mention, as in `cleanstack:web:start`, is not
/// a marker.
fn marker<'a>(line: &'a str, token: &str) -> Option<&'a str> {
    let (before, rest) = line.split_once(token)?;
    (!before.ends_with('`')).then_some(rest)
}

fn walk(path: &Path) -> Vec<PathBuf> {
    if path.is_file() {
        return vec![path.to_path_buf()];
    }
    if !path.is_dir() {
        return Vec::new();
    }

    let mut files = Vec::new();
    let mut entries: Vec<_> = fs::read_dir(path).unwrap().map(|entry| entry.unwrap().path()).collect();
    entries.sort();
    for entry in entries {
        files.extend(walk(&entry));
    }
    files
}

fn env(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("cargo sets {name}"))
}
