use heck::{ToKebabCase, ToUpperCamelCase};

/// Module names the core already uses; a context or aggregate may not take them.
const RESERVED: [&str; 7] = ["shared", "ports", "testing", "outbox", "inbox", "app", "crate"];

/// Every spelling of an aggregate (or a use case's action) and its context that the templates need.
pub struct Names {
    /// The aggregate, or the action of a use case, in snake case.
    pub aggregate: String,
    pub pascal: String,
    pub plural: String,
    /// The plural in Pascal case, for type names: `CreditNotes`.
    pub pascal_plural: String,
    pub context: String,
    pub context_pascal: String,
    pub table: String,
    /// The plural in kebab case, for URLs: `credit-notes`.
    pub url: String,
    /// In words, for people: `credit note`.
    pub human: String,
}

impl Names {
    pub fn new(aggregate: &str, context: &str, table: Option<&str>) -> Result<Self, String> {
        for (label, name) in [("name", aggregate), ("context", context)] {
            if !is_snake_case(name) || RESERVED.contains(&name) {
                return Err(format!(
                    "the {label} `{name}` must be snake case (such as `credit_note`) and not one of {RESERVED:?}"
                ));
            }
        }

        Ok(Self {
            aggregate: aggregate.to_owned(),
            pascal: aggregate.to_upper_camel_case(),
            plural: format!("{aggregate}s"),
            pascal_plural: format!("{aggregate}s").to_upper_camel_case(),
            context: context.to_owned(),
            context_pascal: context.to_upper_camel_case(),
            table: table.map_or_else(|| format!("{aggregate}s"), str::to_owned),
            url: format!("{aggregate}s").to_kebab_case(),
            human: aggregate.replace('_', " "),
        })
    }

    pub fn render(&self, template: &str) -> String {
        template
            .replace("{{Aggregates}}", &self.pascal_plural)
            .replace("{{Aggregate}}", &self.pascal)
            .replace("{{aggregates}}", &self.plural)
            .replace("{{aggregate}}", &self.aggregate)
            .replace("{{Context}}", &self.context_pascal)
            .replace("{{context}}", &self.context)
            .replace("{{table}}", &self.table)
            .replace("{{url}}", &self.url)
            .replace("{{Humans}}", &capitalized(&format!("{}s", self.human)))
            .replace("{{Human}}", &capitalized(&self.human))
            .replace("{{humans}}", &format!("{}s", self.human))
            .replace("{{human}}", &self.human)
            .replace("{{Action}}", &self.pascal)
            .replace("{{action}}", &self.aggregate)
    }
}

fn capitalized(words: &str) -> String {
    let mut characters = words.chars();
    characters
        .next()
        .map(|first| first.to_uppercase().chain(characters).collect())
        .unwrap_or_default()
}

fn is_snake_case(name: &str) -> bool {
    name.starts_with(|character: char| character.is_ascii_lowercase())
        && !name.ends_with('_')
        && !name.contains("__")
        && name
            .chars()
            .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_')
}
