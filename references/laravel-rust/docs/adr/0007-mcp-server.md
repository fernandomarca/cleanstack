# ADR 0007 — Serve the CLI to coding agents over MCP with `cleanstack mcp`

- **Status:** proposed
- **Date:** 2026-12-15
- 🇧🇷 [Versão em português](0007-mcp-server.pt-BR.md)
- Builds on [ADR 0004](0004-project-cli.md) and [ADR 0006](0006-api-only-projects.md)

## Context

Coding agents with a shell, such as Claude Code, can already use the CLI: each project's
`AGENTS.md` lists the commands, and `--dry-run` previews them. Three things are missing:

- **What the project holds.** No command lists its contexts, aggregates and events, so an agent
  reads the source tree to find them.
- **Typed input and output.** An agent builds a command line from prose and reads the result back
  from text written for people.
- **Clients without a shell**, which cannot use the CLI at all.

The Model Context Protocol (MCP) covers the three: a server declares tools with a JSON Schema, and
the client calls them. Over the stdio transport, the client starts the server as a child process
and exchanges JSON messages on its stdin and stdout.

The CLI is not ready for that: `plan.rs`, `new.rs` and `main.rs` print to stdout, and the `cargo`
and `rustfmt` processes they start inherit stdin, stdout or both. Any of these would corrupt the
protocol.

A prototype with one tool, on `rmcp` 3.14 (the official Rust SDK), answered the handshake, listed
the tool with the schema derived from its Rust types, and returned structured success and error
results. It also showed the cost: the CLI's dependencies would go from 56 to about 119 crates,
mostly `tokio` and `schemars`.

## Decision

`cleanstack mcp` runs an MCP server over stdio, in the same binary.

1. **The logic stops printing.** Creating a project, generating, syncing and upgrading return a
   result: files created and updated, warnings, and next steps. The command line prints it as
   today; the MCP server returns it as structured content. Child processes get no stdin, and their
   stdout never reaches the server's.
2. **Tools**, one per task:

   | Tool | Does | Writes |
   |---|---|---|
   | `describe_project` | stack, layout, contexts, aggregates with their fields, published events and who consumes them | no |
   | `new_project` | `cleanstack new`, full stack or API only | yes |
   | `scaffold`, `aggregate`, `resource`, `context`, `use_case`, `event`, `consumer` | the generators | yes |
   | `sync` | rewrites the registries | yes |
   | `upgrade_notes` | what changed since the project's layout | no |

   Every tool that writes into a project takes `dry_run`. Read-only tools say so in their
   annotations, so a client may run them without asking.
3. **The same rules as the command line.** Tools call the same functions: they never overwrite a
   file, refuse an older layout, and refuse pages in an API-only project. A refusal is a tool
   error with the message a person would read. Calls run one at a time.
4. **Which project.** Each tool takes an optional `root`. Without it, the server uses
   `CLAUDE_PROJECT_DIR`, which Claude Code sets, or else its working directory, and walks up to the
   project as the command line does.
5. **No shell.** Migrations, tests, `npm` and `upgrade --done` are not tools: results name them as
   next steps, and the agent runs them with its own permissions.
6. **New projects are ready.** `cleanstack new` writes an `.mcp.json` that starts `cleanstack mcp`,
   in both stacks. Claude Code asks for approval the first time. Other clients, and projects that
   already exist, register the same command; the README shows how.
7. **A default Cargo feature, `mcp`**, holds the server and its dependencies:
   `cargo install --no-default-features` builds the CLI without them.
8. **Tested over the protocol.** A test starts `cleanstack mcp`, performs the handshake, lists the
   tools, generates into the fixture, and checks that the files match the command line's and that
   stdout carries nothing but protocol messages.

## Consequences

- An agent learns what a project holds in one call, and cannot misspell a flag.
- Separating logic from printing also makes the generators easier to change for
  [ADR 0005](0005-core-per-context.md).
- The default build has about twice the dependencies and takes longer to install.
- Every new generator option has to reach both the command line and its tool; a test compares the
  two lists.
- `describe_project` reads the source by the CLI's own conventions, so code written by hand in
  another shape may be missing from it. It says so in its description.
- The `.mcp.json` expects `cleanstack` on the `PATH`; without it, the client reports that the
  server failed to start and everything else keeps working.
- Nothing changes in generated code, so `layout` is not bumped.

## Alternatives considered

- **Only documentation (`AGENTS.md` or a skill):** free, and it stays for agents with a shell, but
  it gives neither the project's contents nor typed results.
- **A `--json` flag on every command:** typed output without new dependencies, but no discovery and
  no clients without a shell. It becomes easy to add after step 1, if someone asks.
- **A separate `cleanstack-mcp` crate:** keeps the CLI small, but adds a second install and two
  versions that can disagree about the layout they generate.
- **Implementing the protocol by hand:** few messages are needed and no dependencies, but we would
  follow the specification's revisions ourselves.
- **A remote HTTP server:** the tools edit local files, so it would need access to them.
