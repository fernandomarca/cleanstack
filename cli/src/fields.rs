//! An aggregate's fields, from `name:type` arguments (or read back from its `Details` struct), and
//! the code each layer needs for them. Templates hold `{{placeholders}}` for that code, and
//! `{{#section}}` .. `{{/section}}` lines kept only when the fields need them.

use heck::ToUpperCamelCase;

use crate::names::Names;

/// Names a field may not take: the aggregate's own columns and methods, types the generator
/// derives from the aggregate's name, the model's functions and Rust keywords.
const RESERVED: [&str; 50] = [
    "id",
    "version",
    "expected_version",
    "created_at",
    "updated_at",
    "details",
    "events",
    "event",
    "error",
    "pull_events",
    "create",
    "restore",
    "update",
    "remove",
    "query",
    "find",
    "delete",
    "save",
    "add",
    "new",
    "as",
    "async",
    "await",
    "box",
    "break",
    "const",
    "continue",
    "crate",
    "dyn",
    "else",
    "enum",
    "extern",
    "false",
    "fn",
    "for",
    "if",
    "impl",
    "in",
    "let",
    "loop",
    "match",
    "mod",
    "move",
    "mut",
    "pub",
    "ref",
    "return",
    "self",
    "static",
    "type",
];
const MORE_RESERVED: [&str; 10] = [
    "struct", "super", "trait", "true", "unsafe", "use", "where", "while", "yield", "try",
];

pub const TYPES: &str = "string, text, int, bool, date or uuid";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 1 to 255 characters, trimmed: a value object in the domain.
    String,
    /// Any text, kept as written.
    Text,
    Int,
    Bool,
    Date,
    /// Another aggregate's id: aggregates refer to each other by id.
    Uuid,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub pascal: String,
    pub kind: Kind,
    pub optional: bool,
}

#[cfg(feature = "mcp")]
impl Field {
    /// The field as `parse` takes it: `due_on:date?`.
    pub fn argument(&self) -> String {
        let kind = match self.kind {
            Kind::String => "string",
            Kind::Text => "text",
            Kind::Int => "int",
            Kind::Bool => "bool",
            Kind::Date => "date",
            Kind::Uuid => "uuid",
        };
        format!("{}:{kind}{}", self.name, if self.optional { "?" } else { "" })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fields(Vec<Field>);

impl Fields {
    /// Parses `name:type` arguments (`type?` or `type:optional` for an optional one; `name` alone is
    /// a string). No arguments means a single `name:string`.
    pub fn parse(arguments: &[String]) -> Result<Self, String> {
        if arguments.is_empty() {
            return Self::parse(&["name:string".to_owned()]);
        }

        let mut fields: Vec<Field> = Vec::new();
        for argument in arguments {
            let (name, kind) = argument.split_once(':').unwrap_or((argument, "string"));
            let (kind, optional) = match kind.strip_suffix('?').or_else(|| kind.strip_suffix(":optional")) {
                Some(kind) => (kind, true),
                None => (kind, false),
            };
            let kind = match kind {
                "string" => Kind::String,
                "text" => Kind::Text,
                "int" | "integer" => Kind::Int,
                "bool" | "boolean" => Kind::Bool,
                "date" => Kind::Date,
                "uuid" => Kind::Uuid,
                other => return Err(format!("`{argument}`: unknown type `{other}`; use {TYPES}")),
            };

            Self::check_name(name)?;
            if fields.iter().any(|field| field.name == name) {
                return Err(format!("the field `{name}` is listed twice"));
            }

            fields.push(Field {
                name: name.to_owned(),
                pascal: name.to_upper_camel_case(),
                kind,
                optional,
            });
        }

        Ok(Self(fields))
    }

    /// Reads the fields back from the `{Aggregate}Details` struct of an aggregate made by the CLI.
    pub fn from_domain(source: &str, names: &Names) -> Result<Self, String> {
        let pascal = &names.pascal;
        let start = format!("pub struct {pascal}Details {{");
        let body = source
            .split_once(&start)
            .and_then(|(_, rest)| rest.split_once('}'))
            .map(|(body, _)| body)
            .ok_or_else(|| format!("no `{pascal}Details` struct"))?;

        let mut fields = Vec::new();
        for line in body.lines().map(str::trim).filter(|line| line.starts_with("pub ")) {
            let (name, ty) = line
                .trim_start_matches("pub ")
                .trim_end_matches(',')
                .split_once(':')
                .ok_or_else(|| format!("cannot read `{line}`"))?;
            let (name, ty) = (name.trim(), ty.trim());
            let field_pascal = name.to_upper_camel_case();
            let (ty, optional) = match ty.strip_prefix("Option<").and_then(|ty| ty.strip_suffix('>')) {
                Some(inner) => (inner, true),
                None => (ty, false),
            };
            let kind = match ty {
                _ if ty == format!("{pascal}{field_pascal}") => Kind::String,
                "String" => Kind::Text,
                "i64" => Kind::Int,
                "bool" => Kind::Bool,
                "jiff::civil::Date" | "civil::Date" | "Date" => Kind::Date,
                "Uuid" | "uuid::Uuid" => Kind::Uuid,
                _ => {
                    return Err(format!(
                        "the field `{name}` has the type `{ty}`, which the CLI does not know"
                    ));
                }
            };
            fields.push(Field {
                name: name.to_owned(),
                pascal: field_pascal,
                kind,
                optional,
            });
        }

        if fields.is_empty() {
            return Err(format!("`{pascal}Details` has no fields"));
        }

        Ok(Self(fields))
    }

    fn check_name(name: &str) -> Result<(), String> {
        let snake = name.starts_with(|character: char| character.is_ascii_lowercase())
            && !name.ends_with('_')
            && !name.contains("__")
            && name
                .chars()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_');

        if !snake || RESERVED.contains(&name) || MORE_RESERVED.contains(&name) {
            return Err(format!(
                "the field `{name}` must be snake case and not a keyword or one of id, version, created_at, \
                 updated_at, details, events, event, error, or a method of the aggregate or its model"
            ));
        }

        Ok(())
    }

    #[cfg(any(test, feature = "mcp"))]
    pub fn iter(&self) -> impl Iterator<Item = &Field> {
        self.0.iter()
    }

    pub fn has_dates(&self) -> bool {
        self.0.iter().any(|field| field.kind == Kind::Date)
    }

    fn strings(&self) -> impl Iterator<Item = &Field> {
        self.0.iter().filter(|field| field.kind == Kind::String)
    }

    /// The fields a request must send: the ones neither optional nor a checkbox.
    fn required(&self) -> impl Iterator<Item = &Field> {
        self.0
            .iter()
            .filter(|field| !field.optional && field.kind != Kind::Bool)
    }

    /// Renders a template: the names first, then the fields' code and sections.
    pub fn render(&self, names: &Names, template: &str) -> String {
        let rendered = names.render(template);
        let rendered = section(&rendered, "strings", self.strings().next().is_some());
        let rendered = section(&rendered, "required", self.required().next().is_some());
        let rendered = section(&rendered, "dates", self.has_dates());

        let mut rendered = rendered;
        for (placeholder, code) in self.snippets(names) {
            rendered = rendered.replace(&format!("{{{{{placeholder}}}}}"), &code);
        }

        rendered
    }

    fn snippets(&self, names: &Names) -> Vec<(&'static str, String)> {
        let first = &self.0[0];
        let first_string = self.strings().next();
        let required: Vec<String> = self.required().map(|field| format!("\"{}\"", field.name)).collect();

        vec![
            (
                "vo_imports",
                self.strings().map(|field| format!(", {}", vo(names, field))).collect(),
            ),
            (
                "value_objects",
                self.strings().map(|field| value_object(names, field)).collect(),
            ),
            (
                "details_fields",
                self.lines(|field| format!("pub {}: {},", field.name, domain_type(names, field))),
            ),
            ("error_variants", self.strings().map(error_variant).collect()),
            (
                "error_codes",
                self.error_match(|field| format!("\"{}.invalid_{}_{}\"", names.context, names.aggregate, field.name)),
            ),
            (
                "error_kinds",
                self.error_match(|field| format!("RuleKind::InvalidInput {{ field: \"{}\" }}", field.name)),
            ),
            ("getters", self.0.iter().map(getter(names)).collect()),
            (
                "sample_details",
                self.details(names, |field| domain_value(names, field, Sample::Example)),
            ),
            (
                "changed_details",
                self.details(names, |field| domain_value(names, field, Sample::Changed)),
            ),
            (
                "command_fields",
                self.lines(|field| format!("pub {}: {},", field.name, plain_type(field, "jiff::civil::Date"))),
            ),
            (
                "details_from_command",
                self.details(names, |field| parsed(names, field, "command")),
            ),
            (
                "sample_command",
                self.values(|field| command_value(field, Sample::Example)),
            ),
            (
                "changed_command",
                self.values(|field| command_value(field, Sample::Changed)),
            ),
            (
                "invalid_command",
                self.values(|field| match first_string {
                    Some(string) if string == field => optional(field, "\" \".to_owned()".to_owned()),
                    _ => command_value(field, Sample::Example),
                }),
            ),
            ("output_fields", self.lines(output_field)),
            (
                "output_from_aggregate",
                self.values(|field| from_aggregate(field, &names.aggregate, true)),
            ),
            (
                "model_fields",
                self.lines(|field| {
                    format!(
                        "pub {}: {},",
                        field.name,
                        plain_type(field, "laravel::time::civil::Date")
                    )
                }),
            ),
            (
                "details_from_model",
                self.details(names, |field| match field.kind {
                    Kind::String => parsed(names, field, "model"),
                    Kind::Text => format!("model.{}.clone()", field.name),
                    _ => format!("model.{}", field.name),
                }),
            ),
            (
                "model_values",
                self.values(|field| from_aggregate(field, &names.aggregate, false)),
            ),
            (
                "output_from_model",
                self.values(|field| match field.kind {
                    Kind::String | Kind::Text => format!("model.{}.clone()", field.name),
                    _ => format!("model.{}", field.name),
                }),
            ),
            ("columns", self.0.iter().map(column).collect()),
            ("input_fields", self.0.iter().map(input_field).collect()),
            // The Axum/SeaORM spellings of the same fields (ADR 0008): the entity, its
            // writes, its migration and the validated HTTP input.
            ("entity_fields", self.0.iter().map(entity_field).collect()),
            (
                "active_model_values",
                self.0
                    .iter()
                    .map(|field| {
                        format!(
                            "            {}: Set({}),\n",
                            field.name,
                            entity_value(field, &names.aggregate)
                        )
                    })
                    .collect(),
            ),
            (
                "update_columns",
                self.0
                    .iter()
                    .map(|field| {
                        format!(
                            "            .col_expr(entity::Column::{}, Expr::value({}))\n",
                            field.pascal,
                            column_value(field, &names.aggregate)
                        )
                    })
                    .collect(),
            ),
            (
                "details_from_model_axum",
                self.details(names, |field| match (field.kind, field.optional) {
                    (Kind::String, _) => parsed(names, field, "model"),
                    (Kind::Text, _) => format!("model.{}.clone()", field.name),
                    (Kind::Date, false) => format!("from_date(model.{})", field.name),
                    (Kind::Date, true) => format!("model.{}.map(from_date)", field.name),
                    _ => format!("model.{}", field.name),
                }),
            ),
            (
                "output_from_model_axum",
                self.values(|field| match (field.kind, field.optional) {
                    (Kind::String | Kind::Text, _) => format!("model.{}.clone()", field.name),
                    (Kind::Date, false) => format!("from_date(model.{})", field.name),
                    (Kind::Date, true) => format!("model.{}.map(from_date)", field.name),
                    _ => format!("model.{}", field.name),
                }),
            ),
            ("migration_columns", self.0.iter().map(migration_column).collect()),
            ("axum_input_fields", self.0.iter().map(axum_input_field).collect()),
            (
                "command_from_axum_input",
                self.values(|field| {
                    if field.optional || field.kind == Kind::Bool {
                        format!("self.{}", field.name)
                    } else {
                        format!("self.{}.expect(\"validated as required\")", field.name)
                    }
                }),
            ),
            (
                "trim_fields",
                self.strings()
                    .map(|field| format!("        trim(&mut self.{});\n", field.name))
                    .collect(),
            ),
            (
                "command_from_input",
                self.values(|field| format!("self.{}", field.name)),
            ),
            ("sample_json", self.json(Sample::Example)),
            ("changed_json", self.json(Sample::Changed)),
            ("first_field", first.name.clone()),
            ("first_changed_json", json_value(first, Sample::Changed)),
            ("required_fields", required.join(", ")),
            (
                "ts_fields",
                self.lines(|field| format!("    {}: {};", field.name, ts_type(field))),
            ),
            (
                "ts_nested_fields",
                self.lines(|field| format!("        {}: {};", field.name, ts_type(field))),
            ),
            (
                "th_cells",
                self.lines(|field| {
                    format!(
                        "{}<th className=\"px-4 py-3 font-medium\">{}</th>",
                        " ".repeat(36),
                        label(field)
                    )
                }),
            ),
            (
                "td_cells",
                self.lines(|field| format!("{}<td className=\"px-4 py-3\">{}</td>", " ".repeat(40), cell(field))),
            ),
            ("columns_count", (self.0.len() + 1).to_string()),
            ("create_fields", self.lines(|field| form_field(field, None))),
            (
                "edit_fields",
                self.lines(|field| form_field(field, Some(&names.aggregate))),
            ),
            ("form_components", self.form_components()),
            ("sample_form", self.form(Sample::Example, &[])),
            (
                "changed_form",
                self.form(Sample::Changed, &["(\"expected_version\", \"1\")"]),
            ),
            (
                "first_string",
                first_string.map(|field| field.name.clone()).unwrap_or_default(),
            ),
            (
                "FirstString",
                first_string.map(|field| field.pascal.clone()).unwrap_or_default(),
            ),
        ]
    }

    fn lines(&self, line: impl Fn(&Field) -> String) -> String {
        self.0.iter().map(|field| line(field) + "\n").collect()
    }

    /// `name: value, ...` for a struct literal.
    fn values(&self, value: impl Fn(&Field) -> String) -> String {
        self.0
            .iter()
            .map(|field| format!("{}: {}", field.name, value(field)))
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn details(&self, names: &Names, value: impl Fn(&Field) -> String) -> String {
        format!("{}Details {{ {} }}", names.pascal, self.values(value))
    }

    fn error_match(&self, arm: impl Fn(&Field) -> String) -> String {
        if self.strings().next().is_none() {
            return "match *self {}".to_owned();
        }

        let arms: String = self
            .strings()
            .map(|field| format!("Self::Invalid{} => {},\n", field.pascal, arm(field)))
            .collect();
        format!("match self {{\n{arms}}}")
    }

    fn json(&self, sample: Sample) -> String {
        self.0
            .iter()
            .map(|field| format!("\"{}\": {}", field.name, json_value(field, sample)))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

impl Fields {
    /// The React components the form fields use: only the ones needed, as unused ones fail the lint.
    fn form_components(&self) -> String {
        let mut components = String::new();
        if self.0.iter().any(|field| field.kind != Kind::Bool) {
            components.push_str(FIELD_COMPONENT);
        }
        if self.0.iter().any(|field| field.kind == Kind::Bool) {
            components.push_str(CHECKBOX_COMPONENT);
        }
        components
    }

    /// The `("name", "value")` pairs a browser would submit, then `extra`; an unchecked checkbox is
    /// left out.
    fn form(&self, sample: Sample, extra: &[&str]) -> String {
        self.0
            .iter()
            .filter_map(|field| {
                let value = match field.kind {
                    Kind::Bool if json_value(field, sample) == "true" => "\"on\"".to_owned(),
                    Kind::Bool => return None,
                    Kind::Int => format!("\"{}\"", json_value(field, sample)),
                    _ => json_value(field, sample),
                };
                Some(format!("(\"{}\", {value})", field.name))
            })
            .chain(extra.iter().map(|pair| (*pair).to_owned()))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

const FIELD_COMPONENT: &str = "
interface FieldProps {
    label: string;
    name: string;
    type?: string;
    multiline?: boolean;
    defaultValue?: string;
    error?: string;
}

function Field({ label, name, type = 'text', multiline = false, defaultValue, error }: FieldProps) {
    const className = 'rounded-md border border-[#e3e3e0] bg-transparent px-3 py-2 text-sm dark:border-[#3E3E3A]';

    return (
        <div className=\"flex flex-col gap-1\">
            <label htmlFor={name} className=\"text-sm font-medium\">
                {label}
            </label>
            {multiline ? (
                <textarea id={name} name={name} rows={4} defaultValue={defaultValue} className={className} />
            ) : (
                <input id={name} name={name} type={type} defaultValue={defaultValue} className={className} />
            )}
            {error && <p className=\"text-sm text-red-600\">{error}</p>}
        </div>
    );
}
";

const CHECKBOX_COMPONENT: &str = "
interface CheckboxProps {
    label: string;
    name: string;
    defaultChecked?: boolean;
    error?: string;
}

function Checkbox({ label, name, defaultChecked, error }: CheckboxProps) {
    return (
        <div className=\"flex flex-col gap-1\">
            <label className=\"flex items-center gap-2 text-sm font-medium\">
                <input name={name} type=\"checkbox\" defaultChecked={defaultChecked} />
                {label}
            </label>
            {error && <p className=\"text-sm text-red-600\">{error}</p>}
        </div>
    );
}
";

fn ts_type(field: &Field) -> String {
    let ty = match field.kind {
        Kind::Int => "number",
        Kind::Bool => "boolean",
        _ => "string",
    };
    if field.optional {
        format!("{ty} | null")
    } else {
        ty.to_owned()
    }
}

/// The field's name for people: `due_on` is "Due on".
fn label(field: &Field) -> String {
    let words = field.name.replace('_', " ");
    let mut characters = words.chars();
    characters
        .next()
        .map(|first| first.to_uppercase().chain(characters).collect())
        .unwrap_or_default()
}

fn cell(field: &Field) -> String {
    let value = format!("item.{}", field.name);
    match (field.kind, field.optional) {
        (Kind::Bool, _) => format!("{{{value} ? 'Yes' : 'No'}}"),
        (_, true) => format!("{{{value} ?? '—'}}"),
        _ => format!("{{{value}}}"),
    }
}

/// A form control for the field, filled from the page's `aggregate` prop when editing.
fn form_field(field: &Field, aggregate: Option<&str>) -> String {
    let name = &field.name;
    let label = label(field);
    let indent = " ".repeat(32);
    let current = aggregate.map(|aggregate| format!("{aggregate}.{name}"));

    if field.kind == Kind::Bool {
        let checked = match (&current, field.optional) {
            (Some(current), false) => format!(" defaultChecked={{{current}}}"),
            (Some(current), true) => format!(" defaultChecked={{{current} ?? false}}"),
            (None, _) => String::new(),
        };
        return format!("{indent}<Checkbox label=\"{label}\" name=\"{name}\"{checked} error={{errors.{name}}} />");
    }

    let kind = match field.kind {
        Kind::Text => " multiline",
        Kind::Int => " type=\"number\"",
        Kind::Date => " type=\"date\"",
        _ => "",
    };
    let value = match (&current, field.kind, field.optional) {
        (None, _, _) => String::new(),
        (Some(current), Kind::Int, false) => format!(" defaultValue={{String({current})}}"),
        (Some(current), Kind::Int, true) => format!(" defaultValue={{{current}?.toString() ?? ''}}"),
        (Some(current), _, false) => format!(" defaultValue={{{current}}}"),
        (Some(current), _, true) => format!(" defaultValue={{{current} ?? ''}}"),
    };

    format!("{indent}<Field label=\"{label}\" name=\"{name}\"{kind}{value} error={{errors.{name}}} />")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sample {
    Example,
    Changed,
}

/// Keeps the lines between `{{#name}}` and `{{/name}}` when `keep`, dropping the marker lines.
fn section(template: &str, name: &str, keep: bool) -> String {
    let (open, close) = (format!("{{{{#{name}}}}}"), format!("{{{{/{name}}}}}"));
    let mut inside = false;
    let mut kept = String::new();

    for line in template.split_inclusive('\n') {
        if line.trim() == open {
            inside = true;
        } else if line.trim() == close {
            inside = false;
        } else if !inside || keep {
            kept.push_str(line);
        }
    }

    kept
}

fn vo(names: &Names, field: &Field) -> String {
    format!("{}{}", names.pascal, field.pascal)
}

fn optional(field: &Field, code: String) -> String {
    if field.optional { format!("Some({code})") } else { code }
}

fn wrap(field: &Field, ty: String) -> String {
    if field.optional { format!("Option<{ty}>") } else { ty }
}

fn domain_type(names: &Names, field: &Field) -> String {
    match field.kind {
        Kind::String => wrap(field, vo(names, field)),
        _ => plain_type(field, "jiff::civil::Date"),
    }
}

/// The type outside the domain: strings are plain `String`s there.
fn plain_type(field: &Field, date: &str) -> String {
    let ty = match field.kind {
        Kind::String | Kind::Text => "String",
        Kind::Int => "i64",
        Kind::Bool => "bool",
        Kind::Date => date,
        Kind::Uuid => "uuid::Uuid",
    };
    wrap(field, ty.to_owned())
}

fn value_object(names: &Names, field: &Field) -> String {
    let vo = vo(names, field);
    let variant = format!("Invalid{}", field.pascal);
    let aggregate = &names.pascal;

    format!(
        "\n/// A value object: 1 to 255 characters, without surrounding spaces. Extend it with your own rules.\n\
         #[derive(Debug, Clone, PartialEq, Eq)]\n\
         pub struct {vo}(String);\n\n\
         impl {vo} {{\n\
         pub const MAX_LENGTH: usize = 255;\n\n\
         pub fn parse(value: &str) -> Result<Self, {aggregate}Error> {{\n\
         let value = value.trim();\n\n\
         if value.is_empty() || value.chars().count() > Self::MAX_LENGTH {{\n\
         return Err({aggregate}Error::{variant});\n\
         }}\n\n\
         Ok(Self(value.to_owned()))\n\
         }}\n\n\
         pub fn as_str(&self) -> &str {{\n\
         &self.0\n\
         }}\n\
         }}\n"
    )
}

fn error_variant(field: &Field) -> String {
    format!(
        "#[error(\"The {} must have between 1 and 255 characters.\")]\nInvalid{},\n",
        field.name.replace('_', " "),
        field.pascal
    )
}

fn getter(names: &Names) -> impl Fn(&Field) -> String + '_ {
    move |field| {
        let name = &field.name;
        let (ty, body) = match (field.kind, field.optional) {
            (Kind::String, false) => (format!("&{}", vo(names, field)), format!("&self.details.{name}")),
            (Kind::String, true) => (
                format!("Option<&{}>", vo(names, field)),
                format!("self.details.{name}.as_ref()"),
            ),
            (Kind::Text, false) => ("&str".to_owned(), format!("&self.details.{name}")),
            (Kind::Text, true) => ("Option<&str>".to_owned(), format!("self.details.{name}.as_deref()")),
            _ => (domain_type(names, field), format!("self.details.{name}")),
        };

        format!("\npub fn {name}(&self) -> {ty} {{\n{body}\n}}\n")
    }
}

fn domain_value(names: &Names, field: &Field, sample: Sample) -> String {
    match field.kind {
        Kind::String => optional(
            field,
            format!("{}::parse({}).unwrap()", vo(names, field), text(field, sample)),
        ),
        _ => command_value(field, sample),
    }
}

fn command_value(field: &Field, sample: Sample) -> String {
    let changed = sample == Sample::Changed;
    let value = match field.kind {
        Kind::String | Kind::Text => format!("{}.to_owned()", text(field, sample)),
        Kind::Int => if changed { "2" } else { "1" }.to_owned(),
        Kind::Bool => (!changed).to_string(),
        Kind::Date => if changed {
            "jiff::civil::date(2026, 2, 28)"
        } else {
            "jiff::civil::date(2026, 1, 31)"
        }
        .to_owned(),
        Kind::Uuid => format!("uuid::Uuid::from_u128({})", if changed { 11 } else { 10 }),
    };
    optional(field, value)
}

fn json_value(field: &Field, sample: Sample) -> String {
    let changed = sample == Sample::Changed;
    match field.kind {
        Kind::String | Kind::Text => text(field, sample),
        Kind::Int => if changed { "2" } else { "1" }.to_owned(),
        Kind::Bool => (!changed).to_string(),
        Kind::Date => if changed { "\"2026-02-28\"" } else { "\"2026-01-31\"" }.to_owned(),
        Kind::Uuid => format!(
            "\"00000000-0000-0000-0000-0000000000{}\"",
            if changed { "0b" } else { "0a" }
        ),
    }
}

fn text(field: &Field, sample: Sample) -> String {
    match (field.kind, sample) {
        (Kind::Text, Sample::Example) => "\"Example text\"",
        (Kind::Text, Sample::Changed) => "\"Changed text\"",
        (_, Sample::Example) => "\"Example\"",
        (_, Sample::Changed) => "\"Changed\"",
    }
    .to_owned()
}

/// A domain value from the plain value in `source` (`command` or `model`): strings are parsed.
fn parsed(names: &Names, field: &Field, source: &str) -> String {
    let name = &field.name;
    match (field.kind, field.optional) {
        (Kind::String, false) => format!("{}::parse(&{source}.{name})?", vo(names, field)),
        (Kind::String, true) => format!(
            "{source}.{name}.as_deref().map({}::parse).transpose()?",
            vo(names, field)
        ),
        _ => format!("{source}.{name}"),
    }
}

/// A plain value read from the aggregate in `aggregate`: owned for an output, borrowed when
/// `owned` is false and the model takes a reference.
fn from_aggregate(field: &Field, aggregate: &str, owned: bool) -> String {
    let name = &field.name;
    match (field.kind, field.optional) {
        (Kind::String, false) if owned => format!("{aggregate}.{name}().as_str().to_owned()"),
        (Kind::String, false) => format!("{aggregate}.{name}().as_str()"),
        (Kind::String, true) => format!("{aggregate}.{name}().map(|value| value.as_str().to_owned())"),
        (Kind::Text, false) if owned => format!("{aggregate}.{name}().to_owned()"),
        (Kind::Text, false) => format!("{aggregate}.{name}()"),
        (Kind::Text, true) => format!("{aggregate}.{name}().map(str::to_owned)"),
        _ => format!("{aggregate}.{name}()"),
    }
}

fn date_schema(field: &Field) -> String {
    if field.kind != Kind::Date {
        return String::new();
    }

    let ty = if field.optional { "Option<String>" } else { "String" };
    format!("#[schema(value_type = {ty}, format = Date)]\n")
}

fn output_field(field: &Field) -> String {
    format!(
        "{}pub {}: {},",
        date_schema(field),
        field.name,
        plain_type(field, "jiff::civil::Date")
    )
}

fn column(field: &Field) -> String {
    let method = match field.kind {
        Kind::String => "string",
        Kind::Text => "text",
        Kind::Int => "big_integer",
        Kind::Bool => "boolean",
        Kind::Date => "date",
        Kind::Uuid => "uuid",
    };
    let nullable = if field.optional { ".nullable()" } else { "" };

    format!("table.{method}(\"{}\"){nullable};\n", field.name)
}

fn input_field(field: &Field) -> String {
    let (doc, rules) = match (field.kind, field.optional) {
        (Kind::String, false) => (
            "1 to 255 characters; surrounding spaces are dropped.",
            "required, max_length(255)",
        ),
        (Kind::String, true) => (
            "Up to 255 characters; surrounding spaces are dropped.",
            "max_length(255)",
        ),
        (Kind::Date, false) => ("A calendar date, such as `2026-01-31`.", "required, date"),
        (Kind::Date, true) => ("A calendar date, such as `2026-01-31`.", "date"),
        (Kind::Bool, _) => ("Unchecked when left out.", ""),
        (_, false) => ("", "required"),
        (_, true) => ("", ""),
    };
    let doc = if doc.is_empty() {
        String::new()
    } else {
        format!("/// {doc}\n")
    };
    let rules = if rules.is_empty() {
        String::new()
    } else {
        format!("#[validate({rules})]\n")
    };
    let default = if field.kind == Kind::Bool && !field.optional {
        "#[serde(default)]\n"
    } else {
        ""
    };

    format!(
        "{doc}{rules}{default}{}pub {}: {},\n",
        date_schema(field),
        field.name,
        plain_type(field, "laravel::time::civil::Date")
    )
}

/// A SeaORM entity field: the column type each kind is stored as, nullable when optional.
/// Dates are the entity prelude's `Date` (chrono's `NaiveDate`).
fn entity_field(field: &Field) -> String {
    let (column_type, ty) = match field.kind {
        Kind::String => (Some("String(StringLen::N(255))"), "String"),
        Kind::Text => (Some("Text"), "String"),
        Kind::Int => (None, "i64"),
        Kind::Bool => (None, "bool"),
        Kind::Date => (Some("Date"), "Date"),
        Kind::Uuid => (None, "Uuid"),
    };
    let attribute = match (column_type, field.optional) {
        (Some(column_type), true) => format!("#[sea_orm(column_type = \"{column_type}\", nullable)]\n        "),
        (Some(column_type), false) => format!("#[sea_orm(column_type = \"{column_type}\")]\n        "),
        (None, true) => "#[sea_orm(nullable)]\n        ".to_owned(),
        (None, false) => String::new(),
    };

    format!(
        "        {attribute}pub {}: {},\n",
        field.name,
        wrap(field, ty.to_owned())
    )
}

/// The field's value for an `ActiveModel` insert: owned, with dates converted to chrono's.
fn entity_value(field: &Field, aggregate: &str) -> String {
    match (field.kind, field.optional) {
        (Kind::Date, false) => format!("to_date({aggregate}.{}())", field.name),
        (Kind::Date, true) => format!("{aggregate}.{}().map(to_date)", field.name),
        _ => from_aggregate(field, aggregate, true),
    }
}

/// The field's value for an `update_many` column expression: borrowed where the column
/// takes a reference, with dates converted to chrono's.
fn column_value(field: &Field, aggregate: &str) -> String {
    match (field.kind, field.optional) {
        (Kind::Date, false) => format!("to_date({aggregate}.{}())", field.name),
        (Kind::Date, true) => format!("{aggregate}.{}().map(to_date)", field.name),
        _ => from_aggregate(field, aggregate, false),
    }
}

/// A `sea-orm-migration` schema column for the field.
fn migration_column(field: &Field) -> String {
    let helper = match (field.kind, field.optional) {
        (Kind::String, false) => format!("string_len(\"{}\", 255)", field.name),
        (Kind::String, true) => format!("string_len_null(\"{}\", 255)", field.name),
        (Kind::Text, false) => format!("text(\"{}\")", field.name),
        (Kind::Text, true) => format!("text_null(\"{}\")", field.name),
        (Kind::Int, false) => format!("big_integer(\"{}\")", field.name),
        (Kind::Int, true) => format!("big_integer_null(\"{}\")", field.name),
        (Kind::Bool, false) => format!("boolean(\"{}\")", field.name),
        (Kind::Bool, true) => format!("boolean_null(\"{}\")", field.name),
        (Kind::Date, false) => format!("date(\"{}\")", field.name),
        (Kind::Date, true) => format!("date_null(\"{}\")", field.name),
        (Kind::Uuid, false) => format!("uuid(\"{}\")", field.name),
        (Kind::Uuid, true) => format!("uuid_null(\"{}\")", field.name),
    };

    format!("                    .col({helper})\n")
}

/// An Axum input field: a required field is an `Option` the `validator` rules require, so a
/// missing one is a `422` naming it; a checkbox-like `bool` defaults to `false`, as in the
/// Laravel for Rust input.
fn axum_input_field(field: &Field) -> String {
    let (doc, rules, ty, schema) = match (field.kind, field.optional) {
        (Kind::String, false) => (
            "1 to 255 characters; surrounding spaces are dropped.",
            "required, length(min = 1, max = 255)",
            "Option<String>",
            "#[schema(value_type = String, max_length = 255, required = true)]\n    ",
        ),
        (Kind::String, true) => (
            "Up to 255 characters; surrounding spaces are dropped.",
            "length(max = 255)",
            "Option<String>",
            "",
        ),
        (Kind::Text, false) => (
            "",
            "required, length(min = 1)",
            "Option<String>",
            "#[schema(value_type = String, required = true)]\n    ",
        ),
        (Kind::Text, true) => ("", "skip", "Option<String>", ""),
        (Kind::Int, false) => (
            "",
            "required",
            "Option<i64>",
            "#[schema(value_type = i64, required = true)]\n    ",
        ),
        (Kind::Int, true) => ("", "skip", "Option<i64>", ""),
        (Kind::Bool, false) => ("Unchecked when left out.", "skip", "bool", ""),
        (Kind::Bool, true) => ("", "skip", "Option<bool>", ""),
        (Kind::Date, false) => (
            "A calendar date, such as `2026-01-31`.",
            "required",
            "Option<jiff::civil::Date>",
            "#[schema(value_type = String, format = Date, required = true)]\n    ",
        ),
        (Kind::Date, true) => (
            "A calendar date, such as `2026-01-31`.",
            "skip",
            "Option<jiff::civil::Date>",
            "#[schema(value_type = Option<String>, format = Date)]\n    ",
        ),
        (Kind::Uuid, false) => (
            "",
            "required",
            "Option<Uuid>",
            "#[schema(value_type = Uuid, required = true)]\n    ",
        ),
        (Kind::Uuid, true) => ("", "skip", "Option<Uuid>", ""),
    };
    let doc = if doc.is_empty() {
        String::new()
    } else {
        format!("    /// {doc}\n")
    };
    let default = if field.kind == Kind::Bool && !field.optional {
        "    #[serde(default)]\n"
    } else {
        ""
    };

    format!(
        "{doc}    #[validate({rules})]\n{default}    {schema}pub {}: {ty},\n",
        field.name
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(arguments: &[&str]) -> Result<Fields, String> {
        Fields::parse(
            &arguments
                .iter()
                .map(|argument| (*argument).to_owned())
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn no_fields_means_a_name() {
        let names = Names::new("invoice", "billing", None).unwrap();
        let parsed = fields(&[]).unwrap();

        assert_eq!(
            parsed.iter().map(|field| field.name.as_str()).collect::<Vec<_>>(),
            ["name"]
        );
        assert_eq!(parsed.render(&names, "{{vo_imports}}"), ", InvoiceName");
    }

    #[test]
    fn types_and_optional_fields_are_read() {
        let parsed = fields(&[
            "number",
            "total:int",
            "paid:bool",
            "due_on:date?",
            "notes:text:optional",
        ])
        .unwrap();
        let kinds: Vec<_> = parsed.iter().map(|field| (field.kind, field.optional)).collect();

        assert_eq!(
            kinds,
            [
                (Kind::String, false),
                (Kind::Int, false),
                (Kind::Bool, false),
                (Kind::Date, true),
                (Kind::Text, true)
            ]
        );
    }

    #[test]
    fn unknown_types_reserved_and_repeated_names_are_refused() {
        assert!(fields(&["total:money"]).unwrap_err().contains("unknown type `money`"));
        assert!(fields(&["version:int"]).is_err());
        assert!(fields(&["type:string"]).is_err());
        assert!(fields(&["Total:int"]).is_err());
        assert!(fields(&["total:int", "total:bool"]).unwrap_err().contains("twice"));
    }

    #[test]
    fn the_fields_are_read_back_from_the_details_struct() {
        let names = Names::new("invoice", "billing", None).unwrap();
        let parsed = fields(&[
            "number",
            "total:int",
            "paid:bool",
            "due_on:date?",
            "notes:text?",
            "customer_id:uuid",
        ])
        .unwrap();
        let domain = parsed.render(&names, "pub struct InvoiceDetails {\n{{details_fields}}}\n");

        assert_eq!(Fields::from_domain(&domain, &names), Ok(parsed));
        assert!(Fields::from_domain("pub struct Other {}", &names).is_err());
    }

    #[test]
    fn sections_are_kept_only_when_the_fields_need_them() {
        let names = Names::new("invoice", "billing", None).unwrap();
        let template = "a\n{{#strings}}\nb {{first_string}}\n{{/strings}}\nc\n";

        assert_eq!(fields(&["title"]).unwrap().render(&names, template), "a\nb title\nc\n");
        assert_eq!(fields(&["total:int"]).unwrap().render(&names, template), "a\nc\n");
    }
}
