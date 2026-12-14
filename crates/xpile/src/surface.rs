//! Machine-readable CLI surface and declared command intents (`UG-S1`).

use anyhow::{anyhow, bail, Result};
use clap::{Arg, Command};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Declared verb intent for every top-level `xpile` subcommand.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Ask,
    Observe,
    Plan,
    Act,
    Change,
    Repair,
}

impl Intent {
    /// Lowercase canonical intent name emitted in `paiml-surface/v1`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Observe => "observe",
            Self::Plan => "plan",
            Self::Act => "act",
            Self::Change => "change",
            Self::Repair => "repair",
        }
    }
}

/// Exhaustive intent mapping for every registered `xpile` subcommand.
pub const INTENTS: &[(&str, Intent)] = &[
    ("attestations", Intent::Observe),
    ("audit", Intent::Observe),
    ("diamond", Intent::Observe),
    ("hybrid", Intent::Act),
    ("info", Intent::Observe),
    ("quorum", Intent::Observe),
    ("surface", Intent::Ask),
    ("transpile", Intent::Act),
];

/// Described argument or flag on a subcommand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgSurface {
    pub name: String,
    pub long: Option<String>,
    pub short: Option<String>,
    pub required: bool,
    pub default: Option<String>,
    pub value_names: Vec<String>,
}

/// Described subcommand with its declared intent and arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandSurface {
    pub name: String,
    pub intent: Intent,
    pub about: String,
    pub args: Vec<ArgSurface>,
}

fn collect_arg(a: &Arg) -> ArgSurface {
    let dv = a.get_default_values();
    let default = (!dv.is_empty()).then(|| {
        dv.iter()
            .map(|v| v.to_string_lossy())
            .collect::<Vec<_>>()
            .join(",")
    });
    let value_names = a
        .get_value_names()
        .map_or_else(Vec::new, |v| v.iter().map(|s| s.as_str().into()).collect());
    ArgSurface {
        name: a.get_id().as_str().into(),
        long: a.get_long().map(|l| format!("--{l}")),
        short: a.get_short().map(|s| format!("-{s}")),
        required: a.is_required_set(),
        default,
        value_names,
    }
}

/// Build and validate the CLI surface against `intents`, failing on any drift.
pub fn build_surface(
    cmd: &Command,
    intents: &[(&str, Intent)],
) -> std::result::Result<Vec<CommandSurface>, String> {
    let mut map = BTreeMap::new();
    for &(name, intent) in intents {
        if map.insert(name, intent).is_some() {
            return Err(format!("duplicate intent entry for `{name}`"));
        }
    }
    let mut subs: Vec<_> = cmd
        .get_subcommands()
        .filter(|s| s.get_name() != "help")
        .collect();
    subs.sort_by_key(|s| s.get_name());
    let mut out = Vec::with_capacity(subs.len());
    for sub in subs {
        let name = sub.get_name();
        let intent = map
            .remove(name)
            .ok_or_else(|| format!("subcommand `{name}` has no declared intent"))?;
        let about = sub.get_about().map(ToString::to_string).unwrap_or_default();
        out.push(CommandSurface {
            name: name.into(),
            intent,
            about,
            args: sub.get_arguments().map(collect_arg).collect(),
        });
    }
    if !map.is_empty() {
        let orphan: Vec<_> = map.keys().copied().collect();
        return Err(format!("unknown command(s) in intent table: {orphan:?}"));
    }
    Ok(out)
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn format_json(commands: &[CommandSurface]) -> String {
    let jopt = |v: Option<&str>| v.map_or_else(|| "null".into(), json_escape);
    let ver = json_escape(env!("CARGO_PKG_VERSION"));
    let mut out = format!("{{\n  \"schema\": \"paiml-surface/v1\",\n  \"tool\": \"xpile\",\n  \"version\": {ver},\n  \"commands\": [\n");
    for (ci, c) in commands.iter().enumerate() {
        let cc = if ci + 1 < commands.len() { "," } else { "" };
        let _ = writeln!(
            out,
            "    {{\"name\": {}, \"intent\": {}, \"about\": {}, \"args\": [",
            json_escape(&c.name),
            json_escape(c.intent.as_str()),
            json_escape(&c.about)
        );
        for (ai, a) in c.args.iter().enumerate() {
            let ac = if ai + 1 < c.args.len() { "," } else { "" };
            let vn: Vec<_> = a.value_names.iter().map(|v| json_escape(v)).collect();
            let _ = writeln!(out, "      {{\"name\": {}, \"long\": {}, \"short\": {}, \"required\": {}, \"default\": {}, \"value_names\": [{}]}}{ac}", json_escape(&a.name), jopt(a.long.as_deref()), jopt(a.short.as_deref()), a.required, jopt(a.default.as_deref()), vn.join(", "));
        }
        let _ = writeln!(out, "    ]}}{cc}");
    }
    out.push_str("  ]\n}\n");
    out
}

fn format_human(commands: &[CommandSurface]) -> String {
    let mut out = format!("xpile {} (paiml-surface/v1)\n", env!("CARGO_PKG_VERSION"));
    for c in commands {
        let _ = writeln!(out, "  {:<14} [{}]  {}", c.name, c.intent.as_str(), c.about);
        for a in &c.args {
            let flag = a.long.as_deref().or(a.short.as_deref()).unwrap_or(&a.name);
            let req = if a.required { " (required)" } else { "" };
            let def = a
                .default
                .as_deref()
                .map_or(String::new(), |d| format!(" [default: {d}]"));
            let _ = writeln!(out, "    - {flag}{req}{def}");
        }
    }
    out
}

/// Execute `xpile surface`.
pub fn run(format: &str, json: bool, cmd: &Command) -> Result<()> {
    let commands = build_surface(cmd, INTENTS).map_err(|e| anyhow!("{e}"))?;
    let rendered = match if json { "json" } else { format } {
        "json" => format_json(&commands),
        "human" => format_human(&commands),
        other => bail!("unsupported surface format `{other}` (expected human or json)"),
    };
    print!("{rendered}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_cli() -> Command {
        Command::new("xpile")
            .subcommand(Command::new("alpha").about("first"))
            .subcommand(Command::new("beta").about("second"))
    }

    #[test]
    fn unlisted_subcommand_is_rejected() {
        let err = build_surface(&synthetic_cli(), &[("alpha", Intent::Ask)]).unwrap_err();
        assert!(err.contains("beta"), "expected missing `beta`, got: {err}");
    }

    #[test]
    fn orphan_intent_is_rejected() {
        let intents = [
            ("alpha", Intent::Ask),
            ("beta", Intent::Observe),
            ("ghost", Intent::Plan),
        ];
        let err = build_surface(&synthetic_cli(), &intents).unwrap_err();
        assert!(err.contains("ghost"), "expected orphan `ghost`, got: {err}");
    }

    #[test]
    fn duplicate_intent_is_rejected() {
        let err = build_surface(
            &synthetic_cli(),
            &[("alpha", Intent::Ask), ("alpha", Intent::Act)],
        )
        .unwrap_err();
        assert!(err.contains("duplicate"), "expected duplicate error: {err}");
    }

    #[test]
    fn json_escape_handles_quotes_backslashes_and_controls() {
        assert_eq!(json_escape("a\"b\\c\n\x07"), "\"a\\\"b\\\\c\\n\\u0007\"");
    }
}
