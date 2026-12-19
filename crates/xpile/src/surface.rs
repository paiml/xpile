//! Machine-readable CLI surface and declared command intents (`UG-S1`).

use anyhow::{anyhow, bail};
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
        ["ask", "observe", "plan", "act", "change", "repair"][self as usize]
    }
}

/// Exhaustive intent mapping for every registered `xpile` subcommand.
pub const INTENTS: &[(&str, Intent)] = &[
    ("attestations", Intent::Observe),
    ("audit", Intent::Observe),
    ("diamond", Intent::Observe),
    ("hybrid", Intent::Act),
    ("info", Intent::Observe),
    ("program", Intent::Ask),
    ("quorum", Intent::Observe),
    ("surface", Intent::Ask),
    ("transpile", Intent::Act),
];

type OptStr = Option<String>;
/// Described argument `(name, --long, -short, required, default, value_names)`.
pub type ArgSurface = (String, OptStr, OptStr, bool, OptStr, Vec<String>);
/// Described subcommand `(name, intent, about, args)`.
pub type CommandSurface = (String, Intent, String, Vec<ArgSurface>);

fn collect_arg(a: &Arg) -> ArgSurface {
    let mut dv = Vec::new();
    for v in a.get_default_values() {
        dv.push(v.to_string_lossy());
    }
    let mut vns = Vec::new();
    for s in a.get_value_names().into_iter().flatten() {
        vns.push(s.as_str().into());
    }
    let (id, req) = (a.get_id().as_str().into(), a.is_required_set());
    let l = a.get_long().map(|x| format!("--{x}"));
    let s = a.get_short().map(|x| format!("-{x}"));
    let def = (!dv.is_empty()).then(|| dv.join(","));
    (id, l, s, req, def, vns)
}

/// Build and validate the CLI surface against `intents`, failing on any drift.
pub fn build_surface(cmd: &Command, map: &[(&str, Intent)]) -> Result<Vec<CommandSurface>, String> {
    let mut seen = BTreeMap::new();
    for &(name, intent) in map {
        if seen.insert(name, intent).is_some() {
            return Err(format!("duplicate intent entry for `{name}`"));
        }
    }
    let mut subs: Vec<_> = cmd.get_subcommands().collect();
    subs.retain(|s| s.get_name() != "help" && !s.is_hide_set());
    subs.sort_by_key(|s| s.get_name());
    let mut out = Vec::with_capacity(subs.len());
    for sub in subs {
        let name = sub.get_name();
        let intent = seen
            .remove(name)
            .ok_or_else(|| format!("missing `{name}`"))?;
        let about = sub.get_about().map(ToString::to_string).unwrap_or_default();
        let args = sub.get_arguments().map(collect_arg).collect();
        out.push((name.into(), intent, about, args));
    }
    if !seen.is_empty() {
        return Err(format!("unknown: {:?}", seen.keys().collect::<Vec<_>>()));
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
            c if (c as u32) < 0x20 => _ = write!(out, "\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn format_json(commands: &[CommandSurface]) -> String {
    let jopt = |v: Option<&str>| v.map_or_else(|| "null".into(), json_escape);
    let mut out = format!("{{\n  \"schema\": \"paiml-surface/v1\",\n  \"tool\": \"xpile\",\n  \"version\": {},\n  \"commands\": [\n", json_escape(env!("CARGO_PKG_VERSION")));
    for (ci, (cname, intent, about, args)) in commands.iter().enumerate() {
        let cc = if ci + 1 < commands.len() { "," } else { "" };
        let j = json_escape;
        let (cn, ci_s, ca) = (j(cname), j(intent.as_str()), j(about));
        _ = writeln!(
            out,
            "    {{\"name\": {cn}, \"intent\": {ci_s}, \"about\": {ca}, \"args\": ["
        );
        for (ai, (n, l, s, req, d, vns)) in args.iter().enumerate() {
            let ac = if ai + 1 < args.len() { "," } else { "" };
            let vn: Vec<_> = vns.iter().map(|v| json_escape(v)).collect();
            _ = writeln!(out, "      {{\"name\": {}, \"long\": {}, \"short\": {}, \"required\": {req}, \"default\": {}, \"value_names\": [{}]}}{ac}", json_escape(n), jopt(l.as_deref()), jopt(s.as_deref()), jopt(d.as_deref()), vn.join(", "));
        }
        _ = writeln!(out, "    ]}}{cc}");
    }
    out.push_str("  ]\n}\n");
    out
}

fn format_human(commands: &[CommandSurface]) -> String {
    let mut out = format!("xpile {} (paiml-surface/v1)\n", env!("CARGO_PKG_VERSION"));
    for (cname, intent, about, args) in commands {
        _ = writeln!(out, "  {cname:<14} [{}]  {about}", intent.as_str());
        for (n, l, s, req, d, _) in args {
            let flag = l.as_deref().or(s.as_deref()).unwrap_or(n);
            let rq = if *req { " (required)" } else { "" };
            _ = write!(out, "    - {flag}{rq}");
            let _ = d.as_deref().map(|v| write!(out, " [default: {v}]"));
            out.push('\n');
        }
    }
    out
}

/// Execute `xpile surface`.
pub fn run(format: &str, json: bool, cmd: &Command) -> anyhow::Result<()> {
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

    #[test]
    fn drift_and_escaping_checks() {
        let cli = Command::new("x").subcommand(Command::new("a"));
        let cli = cli.subcommand(Command::new("b"));
        let (a, b) = (("a", Intent::Ask), ("b", Intent::Observe));
        let r1 = build_surface(&cli, &[a]).unwrap_err();
        let r2 = build_surface(&cli, &[a, b, ("ghost", Intent::Plan)]).unwrap_err();
        let r3 = build_surface(&cli, &[a, ("a", Intent::Act)]).unwrap_err();
        assert!(r1.contains("b") && r2.contains("ghost") && r3.contains("duplicate"));
        assert_eq!(json_escape("a\"b\\c\n\x07"), "\"a\\\"b\\\\c\\n\\u0007\"");
    }

    #[test]
    fn intent_names_and_human_render_are_pinned() {
        let names: Vec<_> = [
            Intent::Ask,
            Intent::Observe,
            Intent::Plan,
            Intent::Act,
            Intent::Change,
            Intent::Repair,
        ]
        .iter()
        .map(|i| i.as_str())
        .collect();
        assert_eq!(names, ["ask", "observe", "plan", "act", "change", "repair"]);

        let cmds: Vec<CommandSurface> = vec![
            ("info".into(), Intent::Observe, "show info".into(), vec![]),
            (
                "transpile".into(),
                Intent::Act,
                "translate".into(),
                vec![
                    ("input".into(), None, None, true, None, vec![]),
                    (
                        "out".into(),
                        Some("--out".into()),
                        Some("-o".into()),
                        false,
                        Some("a.rs".into()),
                        vec![],
                    ),
                    ("v".into(), None, Some("-v".into()), false, None, vec![]),
                ],
            ),
        ];
        let expected = format!(
            "xpile {} (paiml-surface/v1)\n  info           [observe]  show info\n  transpile      [act]  translate\n    - input (required)\n    - --out [default: a.rs]\n    - -v\n",
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(format_human(&cmds), expected);
    }

    #[test]
    fn build_surface_skips_hidden_and_sorts_by_name() {
        let cli = Command::new("x")
            .subcommand(Command::new("b"))
            .subcommand(Command::new("secret").hide(true))
            .subcommand(Command::new("a"));
        let out = build_surface(&cli, &[("a", Intent::Ask), ("b", Intent::Observe)]).unwrap();
        let names: Vec<_> = out.iter().map(|(n, ..)| n.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
    }

    #[test]
    fn json_escape_pins_carriage_return_tab_and_low_controls() {
        assert_eq!(json_escape("a\rb\tc\u{1f}"), "\"a\\rb\\tc\\u001f\"");
        assert_eq!(json_escape("\r\t"), "\"\\r\\t\"");
    }

    #[test]
    fn json_escape_leaves_space_and_non_control_text_literal() {
        assert_eq!(json_escape(" "), "\" \"");
        assert_eq!(json_escape("a b~é→"), "\"a b~é→\"");
    }

    #[test]
    fn format_json_pins_shape_and_separators() {
        let cmds: Vec<CommandSurface> = vec![
            (
                "info".into(),
                Intent::Observe,
                "show\tinfo".into(),
                vec![
                    (
                        "out".into(),
                        Some("--out".into()),
                        Some("-o".into()),
                        true,
                        Some("x.rs".into()),
                        vec!["FILE".into()],
                    ),
                    ("b".into(), None, None, false, None, vec![]),
                ],
            ),
            ("plan".into(), Intent::Plan, String::new(), vec![]),
        ];
        let expected = format!(
            concat!(
                "{{\n",
                "  \"schema\": \"paiml-surface/v1\",\n",
                "  \"tool\": \"xpile\",\n",
                "  \"version\": \"{ver}\",\n",
                "  \"commands\": [\n",
                "    {{\"name\": \"info\", \"intent\": \"observe\", \"about\": \"show\\tinfo\", \"args\": [\n",
                "      {{\"name\": \"out\", \"long\": \"--out\", \"short\": \"-o\", \"required\": true, \"default\": \"x.rs\", \"value_names\": [\"FILE\"]}},\n",
                "      {{\"name\": \"b\", \"long\": null, \"short\": null, \"required\": false, \"default\": null, \"value_names\": []}}\n",
                "    ]}},\n",
                "    {{\"name\": \"plan\", \"intent\": \"plan\", \"about\": \"\", \"args\": [\n",
                "    ]}}\n",
                "  ]\n",
                "}}\n",
            ),
            ver = env!("CARGO_PKG_VERSION"),
        );
        assert_eq!(format_json(&cmds), expected);
    }

    #[test]
    fn collect_arg_joins_all_defaults_and_keeps_value_names() {
        let arg = Arg::new("mode")
            .long("mode")
            .default_values(["fast", "safe"])
            .value_names(["MODE", "LEVEL"]);
        let (id, l, s, req, def, vns) = collect_arg(&arg);
        assert_eq!(id, "mode");
        assert_eq!(l.as_deref(), Some("--mode"));
        assert_eq!(s, None);
        assert!(!req);
        assert_eq!(def.as_deref(), Some("fast,safe"));
        assert_eq!(vns, ["MODE", "LEVEL"]);
    }

    #[test]
    fn collect_arg_reports_a_bare_required_positional_without_flags() {
        let arg = Arg::new("input").required(true);
        let (id, l, s, req, def, vns) = collect_arg(&arg);
        assert_eq!(id, "input");
        assert_eq!(l, None);
        assert_eq!(s, None);
        assert!(req);
        assert_eq!(def, None);
        assert!(vns.is_empty());
    }

    #[test]
    fn collect_arg_reports_a_short_only_flag_with_its_single_default() {
        let arg = Arg::new("level").short('l').default_value("3");
        let (id, l, s, req, def, vns) = collect_arg(&arg);
        assert_eq!(id, "level");
        assert_eq!(l, None);
        assert_eq!(s.as_deref(), Some("-l"));
        assert!(!req);
        assert_eq!(def.as_deref(), Some("3"));
        assert!(vns.is_empty());
    }

    #[test]
    fn run_refuses_unknown_format_and_json_flag_wins() {
        let cmd = INTENTS.iter().fold(Command::new("xpile"), |c, (n, _)| {
            c.subcommand(Command::new(*n))
        });
        let err = run("xml", false, &cmd).unwrap_err();
        assert_eq!(
            err.to_string(),
            "unsupported surface format `xml` (expected human or json)"
        );
        assert!(
            run("xml", true, &cmd).is_ok(),
            "json=true must override format"
        );
        assert!(run("human", false, &cmd).is_ok());
    }

    #[test]
    fn build_surface_rejects_an_intent_entry_for_a_hidden_subcommand() {
        let cli = Command::new("x")
            .subcommand(Command::new("a"))
            .subcommand(Command::new("secret").hide(true));
        let err = build_surface(&cli, &[("a", Intent::Ask), ("secret", Intent::Plan)]).unwrap_err();
        assert!(err.contains("unknown") && err.contains("secret"), "{err}");
    }

    #[test]
    fn build_surface_with_no_commands_and_no_entries_returns_nothing() {
        let out = build_surface(&Command::new("x"), &[]).unwrap();
        assert!(out.is_empty());
    }

    #[test]
    fn build_surface_skips_the_generated_help_subcommand() {
        let mut cli = Command::new("x")
            .subcommand(Command::new("b"))
            .subcommand(Command::new("a"));
        cli.build();
        assert!(cli.get_subcommands().any(|s| s.get_name() == "help"));
        let out = build_surface(&cli, &[("a", Intent::Ask), ("b", Intent::Observe)]).unwrap();
        let names: Vec<_> = out.iter().map(|(n, ..)| n.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
    }
}
