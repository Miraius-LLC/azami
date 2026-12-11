use serde::Deserialize;
use std::{fmt::Write as _, fs, io, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Figure {
    title: String,
    description: String,
    caption: String,
    diagram: Diagram,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Diagram {
    Hub {
        server: String,
        ledger: String,
        connection: String,
        machines: Vec<Machine>,
    },
    Worker {
        summary: String,
        evidence: String,
        panes: Vec<Pane>,
    },
    Comparison {
        unit: String,
        before: Measurement,
        after: Measurement,
        aa: Measurement,
    },
    Layout {
        regions: Vec<Region>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Machine {
    name: String,
    members: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pane {
    name: String,
    member: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Measurement {
    value: f64,
    source: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Region {
    name: String,
    boxes: Vec<String>,
}

struct Theme {
    name: &'static str,
    paper: &'static str,
    ink: &'static str,
    muted: &'static str,
    panel: &'static str,
    emphasis: &'static str,
    inset: &'static str,
    border: &'static str,
    accent: &'static str,
    gradient: [&'static str; 3],
}

const THEMES: [Theme; 2] = [
    Theme {
        name: "light",
        paper: "#fcf8fc",
        ink: "#2b1730",
        muted: "#604964",
        panel: "#f7edf6",
        emphasis: "#f4e5f3",
        inset: "#fffafd",
        border: "#b877b5",
        accent: "#9b229f",
        gradient: ["#701487", "#a922ac", "#cb45c6"],
    },
    Theme {
        name: "dark",
        paper: "#18101d",
        ink: "#f4e9f5",
        muted: "#d4bed3",
        panel: "#2b1d32",
        emphasis: "#36243c",
        inset: "#261a2c",
        border: "#986794",
        accent: "#d46bd0",
        gradient: ["#a844ad", "#d46bd0", "#ed9be4"],
    },
];

pub fn run(root: &Path, write: bool) -> io::Result<()> {
    let assets = root.join("docs/assets");
    let mut sources = Vec::new();
    let mut svgs = Vec::new();
    for folder in ["readme", "release", "experiments"] {
        let entries = match fs::read_dir(assets.join(folder)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for entry in entries {
            let path = entry?.path();
            match path.extension().and_then(|ext| ext.to_str()) {
                Some("toml") => sources.push(path),
                Some("svg")
                    if path
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .is_some_and(|stem| {
                            stem.ends_with("-light") || stem.ends_with("-dark")
                        }) =>
                {
                    svgs.push(path);
                }
                _ => {}
            }
        }
    }
    sources.sort();
    if sources.is_empty() {
        return Err(io::Error::other("No figure sources found"));
    }

    // Render every input before replacing any output.
    let mut outputs = Vec::new();
    for source in sources {
        let stem = source
            .file_stem()
            .and_then(|name| name.to_str())
            .ok_or_else(|| {
                io::Error::other(format!("Invalid figure source name: {}", source.display()))
            })?;
        let input = fs::read_to_string(&source)?;
        let figure: Figure = toml::from_str(&input)
            .map_err(|err| io::Error::other(format!("{}: {err}", source.display())))?;
        for theme in &THEMES {
            let svg = render(&figure, theme)
                .map_err(|err| io::Error::other(format!("{}: {err}", source.display())))?;
            outputs.push((
                source.with_file_name(format!("{stem}-{}.svg", theme.name)),
                svg,
            ));
        }
    }

    svgs.sort();
    for path in svgs {
        if !outputs.iter().any(|(expected, _)| *expected == path) {
            return Err(io::Error::other(format!(
                "{} has no TOML source",
                path.display()
            )));
        }
    }
    for (path, svg) in outputs {
        if write {
            fs::write(path, svg)?;
        } else {
            match fs::read(&path) {
                Ok(existing) if existing == svg.as_bytes() => {}
                Ok(_) => return Err(stale_figure(&path, "is out of date")),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Err(stale_figure(&path, "is missing"));
                }
                Err(error) => return Err(error),
            }
        }
    }
    Ok(())
}

fn stale_figure(path: &Path, reason: &str) -> io::Error {
    io::Error::other(format!(
        "{} {reason}. Run cargo xtask figures --write.",
        path.display()
    ))
}

fn render(figure: &Figure, theme: &Theme) -> Result<String, &'static str> {
    let height = match &figure.diagram {
        Diagram::Hub { machines, .. }
            if (2..=4).contains(&machines.len())
                && machines.iter().all(|m| (1..=2).contains(&m.members.len())) =>
        {
            447
        }
        Diagram::Worker { panes, .. } if (1..=3).contains(&panes.len()) => 487,
        Diagram::Comparison {
            unit,
            before,
            after,
            aa,
        } => {
            let all = [before, after, aa];
            if unit.trim().is_empty()
                || all
                    .iter()
                    .any(|m| !m.value.is_finite() || m.value < 0.0 || m.source.trim().is_empty())
            {
                return Err(
                    "A comparison needs a unit, finite non-negative values and a source for each value",
                );
            }
            331
        }
        Diagram::Layout { regions }
            if (1..=4).contains(&regions.len())
                && regions.iter().all(|r| (1..=3).contains(&r.boxes.len())) =>
        {
            331
        }
        Diagram::Layout { .. } => return Err("A layout needs 1–4 regions with 1–3 boxes each"),
        Diagram::Hub { .. } => return Err("A hub needs 2–4 machines with 1–2 Members each"),
        Diagram::Worker { .. } => return Err("A Worker diagram needs 1–3 panes"),
    };
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="840" height="{height}" viewBox="0 0 840 {height}" role="img" aria-labelledby="figure-title figure-description">
  <title id="figure-title">{}</title>
  <desc id="figure-description">{}</desc>
  <defs>
    <linearGradient id="accent"><stop stop-color="{}"/><stop offset=".53" stop-color="{}"/><stop offset="1" stop-color="{}"/></linearGradient>
    <marker id="arrow" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="6" markerHeight="6" orient="auto"><path d="M0 0l8 4-8 4z" fill="{}"/></marker>
  </defs>
  <style>
    text {{ font-family: system-ui, sans-serif; fill: {}; font-size: 15px; }}
    .paper {{ fill: {}; }}
    .panel {{ fill: {}; }}
    .emphasis {{ fill: {}; }}
    .inset {{ fill: {}; }}
    rect {{ stroke: {}; }}
    .accent {{ fill: url(#accent); stroke: none; }}
    .title {{ font-size: 27px; font-weight: 700; }}
    .heading {{ font-size: 22px; font-weight: 700; }}
    .label {{ font-size: 18px; font-weight: 700; }}
    .muted {{ fill: {}; }}
    .tag {{ fill: {}; font-size: 14px; font-weight: 700; text-anchor: middle; }}
    .chip {{ font-size: 14px; font-weight: 600; text-anchor: middle; }}
    .line {{ fill: none; stroke: {}; stroke-width: 2; }}
    .return {{ stroke-dasharray: 4 4; }}
  </style>
"#,
        escape(&figure.title),
        escape(&figure.description),
        theme.gradient[0],
        theme.gradient[1],
        theme.gradient[2],
        theme.accent,
        theme.ink,
        theme.paper,
        theme.panel,
        theme.emphasis,
        theme.inset,
        theme.border,
        theme.muted,
        theme.accent,
        theme.accent,
    );
    card(&mut svg, (1, 1, 838, height - 2), 20, "paper");
    text(&mut svg, 28, 43, "title", &figure.title);
    match &figure.diagram {
        Diagram::Hub {
            server,
            ledger,
            connection,
            machines,
        } => {
            hub(&mut svg, server, ledger, connection, machines);
        }
        Diagram::Worker {
            summary,
            evidence,
            panes,
        } => worker(&mut svg, summary, evidence, panes),
        Diagram::Comparison {
            unit,
            before,
            after,
            aa,
        } => {
            comparison(&mut svg, theme, unit, before, after, aa);
        }
        Diagram::Layout { regions } => layout(&mut svg, regions),
    }
    text(&mut svg, 28, height - 26, "muted", &figure.caption);
    svg.push_str("</svg>\n");
    Ok(svg)
}

fn hub(svg: &mut String, server: &str, ledger: &str, connection: &str, machines: &[Machine]) {
    card(svg, (216, 75, 408, 127), 15, "emphasis");
    card(svg, (234, 93, 5, 44), 2, "accent");
    text(svg, 250, 109, "heading", server);
    text(svg, 250, 135, "muted", "Decides and records Run state");
    card(svg, (234, 151, 372, 35), 8, "inset");
    text(svg, 249, 174, "", &format!("Ledger · {ledger}"));

    let width = (788 - 22 * (machines.len() - 1)) / machines.len();
    let center = 26 + width / 2;
    let last = center + (machines.len() - 1) * (width + 22);
    writeln!(
        svg,
        r#"  <path d="M420 202v43M{center} 245H{last}" class="line"/>"#
    )
    .unwrap();
    for (index, machine) in machines.iter().enumerate() {
        let x = 26 + index * (width + 22);
        writeln!(
            svg,
            r#"  <path d="M{} 245v22" class="line"/>"#,
            x + width / 2
        )
        .unwrap();
        card(svg, (x, 267, width, 115), 14, "panel");
        text(svg, x + 16, 298, "label", &machine.name);
        text(svg, x + 16, 321, "muted", "Worker");

        let count = machine.members.len();
        let chip_width = (width - 32 - 8 * (count - 1)) / count;
        for (offset, member) in machine.members.iter().enumerate() {
            let chip_x = x + 16 + offset * (chip_width + 8);
            card(svg, (chip_x, 335, chip_width, 31), 8, "inset");
            text(svg, chip_x + chip_width / 2, 356, "chip", member);
        }
    }
    card(svg, (370, 232, 100, 26), 13, "paper");
    text(svg, 420, 250, "tag", connection);
}

fn worker(svg: &mut String, summary: &str, evidence: &str, panes: &[Pane]) {
    card(svg, (26, 70, 788, 359), 15, "panel");
    card(svg, (50, 93, 722, 61), 10, "emphasis");
    card(svg, (66, 107, 5, 33), 2, "accent");
    text(svg, 82, 131, "heading", "Worker");
    text(svg, 181, 131, "muted", summary);
    svg.push_str("  <path d=\"M411 154v25\" class=\"line\" marker-end=\"url(#arrow)\"/>\n");

    card(svg, (50, 183, 722, 204), 12, "emphasis");
    text(svg, 68, 213, "label", "Herdr");
    let width = (685 - 21 * (panes.len() - 1)) / panes.len();
    for (index, pane) in panes.iter().enumerate() {
        let x = 68 + index * (width + 21);
        card(svg, (x, 227, width, 141), 10, "inset");
        text(svg, x + 15, 255, "label", &pane.name);
        card(svg, (x + 15, 267, width - 30, 84), 8, "panel");
        text(svg, x + 30, 298, "label", &pane.member);
        text(svg, x + 30, 326, "muted", "Member");
        let hook_x = x + width - 113;
        card(svg, (hook_x, 309, 83, 28), 7, "emphasis");
        text(svg, hook_x + 41, 328, "tag", "Hook");
        writeln!(
            svg,
            r#"  <path d="M{} 337v67" class="line return"/>"#,
            hook_x + 41
        )
        .unwrap();
    }
    let return_start = (68 + width - 72).min(477);
    writeln!(svg, r#"  <path d="M{return_start} 404H795V124h-20" class="line return" marker-end="url(#arrow)"/>"#).unwrap();
    card(svg, (366, 391, 222, 26), 13, "inset");
    text(svg, 477, 409, "tag", evidence);
}

fn comparison(
    svg: &mut String,
    theme: &Theme,
    unit: &str,
    before: &Measurement,
    after: &Measurement,
    aa: &Measurement,
) {
    writeln!(
        svg,
        r#"  <defs>
    <pattern id="aa-hatch" width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
      <path d="M0 0v6" stroke="{}" stroke-width="4"/>
    </pattern>
  </defs>
  <style>
    .bar-before {{ fill: {}; stroke: none; }}
    .bar-after {{ fill: {}; stroke: none; }}
    .bar-aa {{ fill: url(#aa-hatch); stroke: {}; }}
  </style>"#,
        theme.ink, theme.muted, theme.accent, theme.ink,
    )
    .unwrap();
    card(svg, (26, 70, 788, 206), 15, "panel");
    let max = before.value.max(after.value).max(aa.value);
    for (index, (label, measure, class)) in [
        ("Before", before, "bar-before"),
        ("After", after, "bar-after"),
        ("A/A width", aa, "bar-aa"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 95 + index * 54;
        writeln!(svg, "  <g><title>{}</title>", escape(&measure.source)).unwrap();
        text(svg, 48, y + 19, "label", label);
        card(svg, (176, y, 472, 27), 6, "inset");
        let width = if max > 0.0 {
            (measure.value / max * 472.0).round() as usize
        } else {
            0
        };
        if width > 0 {
            card(svg, (176, y, width, 27), 6, class);
        }
        text(svg, 665, y + 19, "", &format!("{} {unit}", measure.value));
        svg.push_str("  </g>\n");
    }
}

fn layout(svg: &mut String, regions: &[Region]) {
    let width = (788 - 24 * (regions.len() - 1)) / regions.len();
    for (index, region) in regions.iter().enumerate() {
        let x = 26 + index * (width + 24);
        if index > 0 {
            writeln!(
                svg,
                r#"  <path d="M{} 169h20" class="line" marker-end="url(#arrow)"/>"#,
                x - 24
            )
            .unwrap();
        }
        card(svg, (x, 70, width, 206), 14, "panel");
        text(svg, x + 16, 106, "label", &region.name);
        for (row, label) in region.boxes.iter().enumerate() {
            let y = 125 + row * 46;
            card(svg, (x + 14, y, width - 28, 36), 8, "inset");
            text(svg, x + 26, y + 23, "", label);
        }
    }
}

fn card(svg: &mut String, (x, y, w, h): (usize, usize, usize, usize), radius: usize, class: &str) {
    writeln!(
        svg,
        r#"  <rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{radius}" class="{class}"/>"#
    )
    .unwrap();
}

fn text(svg: &mut String, x: usize, y: usize, class: &str, label: &str) {
    writeln!(
        svg,
        r#"  <text x="{x}" y="{y}" class="{class}">{}</text>"#,
        escape(label)
    )
    .unwrap();
}

fn escape(text: &str) -> String {
    let mut escaped = String::new();
    for ch in text.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '\u{0}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => escaped.push(' '),
            _ => escaped.push(ch),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_release_comparisons_and_experiment_layouts() {
        let workspace = tempfile::tempdir().unwrap();
        let assets = workspace.path().join("docs/assets");
        let release = assets.join("release");
        let experiments = assets.join("experiments");
        fs::create_dir_all(&release).unwrap();
        fs::create_dir(&experiments).unwrap();
        fs::write(
            release.join("compare.toml"),
            r#"
title = "Deploy time"
description = "A comparison with a repeated baseline"
caption = "Same checkout and configuration"
[diagram]
kind = "comparison"
unit = "ms"
before = { value = 100, source = "measure.md:12" }
after = { value = 75, source = "measure.md:14" }
aa = { value = 3, source = "measure.md:10" }
"#,
        )
        .unwrap();
        fs::write(
            experiments.join("flow.toml"),
            r#"
title = "Deployment flow"
description = "Two stages"
caption = "Build the application before running it"
[diagram]
kind = "layout"
regions = [
    { name = "Build", boxes = ["Compile"] },
    { name = "Run", boxes = ["Start", "Observe"] },
]
"#,
        )
        .unwrap();
        run(workspace.path(), true).unwrap();
        run(workspace.path(), false).unwrap();
        let comparison = fs::read_to_string(release.join("compare-light.svg")).unwrap();
        for label in ["100 ms", "75 ms", "3 ms", "measure.md:14"] {
            assert!(comparison.contains(label), "{label}");
        }
        for theme in &THEMES {
            let svg =
                fs::read_to_string(release.join(format!("compare-{}.svg", theme.name))).unwrap();
            for bar in [
                r#"y="95" width="472" height="27" rx="6" class="bar-before""#,
                r#"y="149" width="354" height="27" rx="6" class="bar-after""#,
                r#"y="203" width="14" height="27" rx="6" class="bar-aa""#,
            ] {
                assert!(svg.contains(bar), "{bar}");
            }
            assert!(svg.contains(&format!(".bar-before {{ fill: {};", theme.muted)));
            assert!(svg.contains(&format!(".bar-after {{ fill: {};", theme.accent)));
            assert!(svg.contains(".bar-aa { fill: url(#aa-hatch);"));
        }
        let flow = fs::read_to_string(experiments.join("flow-dark.svg")).unwrap();
        assert!(flow.contains("Compile"));
        assert!(flow.contains("Observe"));
        assert!(flow.contains("marker-end"));
    }

    #[test]
    fn checks_both_themes_without_rewriting_stale_output() {
        let workspace = tempfile::tempdir().unwrap();
        let assets = workspace.path().join("docs/assets/readme");
        fs::create_dir_all(&assets).unwrap();
        fs::write(
            assets.join("example.toml"),
            r#"
title = "One <server>"
description = "Server & Members"
caption = "Example deployment"

[diagram]
kind = "hub"
server = "Azami"
ledger = "PostgreSQL or SQLite"
connection = "Direct TLS"

[[diagram.machines]]
name = "Machine A"
members = ["Member A"]
[[diagram.machines]]
name = "Machine B"
members = ["Member B"]
"#,
        )
        .unwrap();

        run(workspace.path(), true).unwrap();
        let light_path = assets.join("example-light.svg");
        let dark_path = assets.join("example-dark.svg");
        let light = fs::read_to_string(&light_path).unwrap();
        let dark = fs::read_to_string(&dark_path).unwrap();
        assert!(light.contains("One &lt;server&gt;"));
        assert!(light.contains("Server &amp; Members"));
        assert!(dark.contains("Machine B"));
        assert_ne!(light, dark);
        run(workspace.path(), false).unwrap();

        fs::write(&dark_path, "stale").unwrap();
        let error = run(workspace.path(), false).unwrap_err();
        assert!(error.to_string().contains("example-dark.svg"));
        assert_eq!(fs::read_to_string(dark_path).unwrap(), "stale");
        assert_eq!(fs::read_to_string(light_path).unwrap(), light);
    }
}
