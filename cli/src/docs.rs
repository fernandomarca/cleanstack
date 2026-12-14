//! Keeps the glossary and the context map in step with the code, in English and in Portuguese
//! (step 5 of ADR 0004). It finds each table by the heading above it, only adds rows (or a
//! reaction to an event's row), never repeats one, and skips a document the project does not have.

use crate::names::Names;
use crate::plan::Plan;

struct Glossary {
    file: &'static str,
    header: &'static str,
    placeholder: &'static str,
}

const GLOSSARIES: [Glossary; 2] = [
    Glossary {
        file: "docs/glossary.md",
        header: "| Term | Meaning | In code |",
        placeholder: "_Describe it in the business's words._",
    },
    Glossary {
        file: "docs/glossary.pt-BR.md",
        header: "| Termo (código) | Significado | No código |",
        placeholder: "_Descreva nas palavras do negócio._",
    },
];

/// `(file, heading)` of the published events table in each context map.
const CONTEXT_MAPS: [(&str, &str); 2] = [
    ("docs/context-map.md", "## Published events"),
    ("docs/context-map.pt-BR.md", "## Eventos publicados"),
];

fn glossary_heading(file: &str, names: &Names) -> String {
    if file.ends_with(".pt-BR.md") {
        format!("## Contexto {}", names.context)
    } else {
        format!("## {} context", names.context_pascal)
    }
}

/// A section for the context in each glossary, with an empty table of terms.
pub fn context(plan: &mut Plan, names: &Names) -> Result<(), String> {
    for glossary in &GLOSSARIES {
        if !plan.exists(glossary.file) {
            continue;
        }

        let heading = glossary_heading(glossary.file, names);
        let current = plan.read(glossary.file)?;
        if current.lines().any(|line| line.trim() == heading) {
            continue;
        }

        let columns = "| --- | --- | --- |";
        plan.append(
            glossary.file,
            "",
            &format!("\n{heading}\n\n{}\n{columns}\n", glossary.header),
        )?;
    }

    Ok(())
}

/// A term of the context, `term` in code `in_code`, for its people to describe.
pub fn term(plan: &mut Plan, names: &Names, term: &str, in_code: &str) -> Result<(), String> {
    context(plan, names)?;

    for glossary in &GLOSSARIES {
        if !plan.exists(glossary.file) {
            continue;
        }

        let row = format!("| {term} | {} | `{in_code}` |", glossary.placeholder);
        let heading = glossary_heading(glossary.file, names);
        add_row(plan, glossary.file, &heading, &row, &format!("`{in_code}`"))?;
    }

    Ok(())
}

/// A row for a published event, with no reactions yet.
pub fn event(plan: &mut Plan, event_type: &str, version: u32, payload: &str) -> Result<(), String> {
    for (file, heading) in CONTEXT_MAPS {
        if !plan.exists(file) {
            continue;
        }

        let key = format!("| `{event_type}` | {version} |");
        add_row(plan, file, heading, &format!("{key} {payload} | — |"), &key)?;
    }

    Ok(())
}

/// Notes `reaction` in the row of the event it reacts to; returns whether a row was found.
pub fn reaction(plan: &mut Plan, event_type: &str, version: u32, reaction: &str) -> Result<bool, String> {
    let key = format!("| `{event_type}` | {version} |");
    let mut found = false;

    for (file, _) in CONTEXT_MAPS {
        if !plan.exists(file) {
            continue;
        }

        let current = plan.read(file)?;
        let mut changed = false;
        let lines: Vec<String> = current
            .lines()
            .map(|line| {
                let Some(cells) = line.strip_prefix(&key) else {
                    return line.to_owned();
                };
                found = true;
                let Some((payload, reactions)) = cells.trim_end().trim_end_matches('|').rsplit_once('|') else {
                    return line.to_owned();
                };
                let reactions = reactions.trim();
                if reactions.contains(reaction) {
                    return line.to_owned();
                }

                changed = true;
                let reactions = if reactions.is_empty() || reactions == "—" {
                    reaction.to_owned()
                } else {
                    format!("{reactions}, {reaction}")
                };
                format!("{key}{payload}| {reactions} |")
            })
            .collect();

        if changed {
            plan.replace(file, lines.join("\n") + "\n");
        }
    }

    Ok(found)
}

/// Adds `row` at the end of the table below `heading`, unless a row there contains `key`. A
/// missing heading means a document laid out differently: it is left alone.
fn add_row(plan: &mut Plan, file: &str, heading: &str, row: &str, key: &str) -> Result<(), String> {
    let current = plan.read(file)?;
    let mut lines: Vec<&str> = current.lines().collect();

    let Some(start) = lines.iter().position(|line| line.trim() == heading) else {
        return Ok(());
    };
    let section_end = lines[start + 1..]
        .iter()
        .position(|line| line.starts_with("## "))
        .map_or(lines.len(), |offset| start + 1 + offset);
    let Some(first) = lines[start..section_end].iter().position(|line| line.starts_with('|')) else {
        return Ok(());
    };
    let first = start + first;
    let end = lines[first..section_end]
        .iter()
        .position(|line| !line.starts_with('|'))
        .map_or(section_end, |offset| first + offset);

    if lines[first..end].iter().any(|line| line.contains(key)) {
        return Ok(());
    }

    lines.insert(end, row);
    plan.replace(file, lines.join("\n") + "\n");

    Ok(())
}
