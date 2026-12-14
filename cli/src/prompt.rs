//! Questions for what a command was not given, asked only in a terminal: scripts and pipes get
//! the defaults (or an error), never a prompt that would hang them.

use std::io::IsTerminal;

use crate::fields::{Fields, TYPES};

fn interactive() -> bool {
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

/// The new project's name: the one given, or asked for.
pub fn project_name(given: Option<String>, valid: fn(&str) -> bool) -> Result<String, String> {
    if let Some(name) = given {
        return Ok(name);
    }
    if !interactive() {
        return Err("give the project's name: `cleanstack new <name>`".to_owned());
    }

    cliclack::intro("cleanstack new").map_err(|error| error.to_string())?;
    cliclack::input("Project name")
        .placeholder("shop")
        .validate(move |name: &String| {
            if valid(name) {
                Ok(())
            } else {
                Err("lowercase letters, digits, `-` and `_`, starting with a letter")
            }
        })
        .interact()
        .map_err(|error| error.to_string())
}

/// An aggregate's fields: the ones given, or asked for in a terminal, or a single `name:string`.
pub fn fields(aggregate: &str, given: Vec<String>) -> Result<Fields, String> {
    if !given.is_empty() || !interactive() {
        return Fields::parse(&given);
    }

    let answer: String = cliclack::input(format!("Fields of `{aggregate}`, as name:type ({TYPES}; `?` optional)"))
        .default_input("name:string")
        .validate(|answer: &String| Fields::parse(&split(answer)).map(|_| ()))
        .interact()
        .map_err(|error| error.to_string())?;

    Fields::parse(&split(&answer))
}

fn split(answer: &str) -> Vec<String> {
    answer.split_whitespace().map(str::to_owned).collect()
}
