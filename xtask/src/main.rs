//! `cargo xtask {ci, layers, widgets, fmt, clippy, test, help}` — the quality gates.
//!
//! `ci` runs the whole gate set: rustfmt --check, clippy -D warnings across the
//! workspace, tests, the layering check and the shared-widget check. No external tools,
//! no nightly.

mod version;

use std::path::{Path, PathBuf};
use std::process::Command;

/// Workspace root (parent of the xtask crate).
pub fn root() -> Result<PathBuf, String> {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map(|p| p.to_path_buf())
        .ok_or_else(|| "xtask has no parent directory".to_string())
}

/// A `cargo` command (the one running xtask, else `cargo` on the PATH) run in the workspace root.
pub fn cargo() -> Result<Command, String> {
    let mut c = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
    c.current_dir(root()?);
    Ok(c)
}

/// Prints `what` and runs `cmd`, which must exit successfully.
pub fn run(mut cmd: Command, what: &str) -> Result<(), String> {
    eprintln!("$ {what}");
    let status = cmd
        .status()
        .map_err(|e| format!("{what}: failed to spawn: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{what}: exited with {status}"))
    }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rest: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
    let Some(task) = args.first().map(String::as_str) else {
        help();
        return Ok(());
    };
    match task {
        "ci" => ci(),
        "e2e" => e2e(),
        "layers" => layers(),
        "widgets" => widgets(&root()?, rest.first().copied()),
        "fmt" => cargo_ok(&["cargo", "fmt"]),
        "clippy" => clippy(),
        "test" => cargo_ok(&["cargo", "test", "--workspace"]),
        "i18n-report" => cargo_ok(&[
            "cargo",
            "test",
            "-p",
            "stencilcraft",
            "i18n::tests::untranslated_report",
            "--",
            "--exact",
            "--nocapture",
        ]),
        "version" => version::run(&root()?, &rest),
        "-h" | "--help" | "help" => {
            help();
            Ok(())
        }
        other => Err(format!(
            "xtask: unknown task {other} (methods: ci, layers, widgets, fmt, clippy, test, i18n-report, version)"
        )),
    }
}

fn ci() -> Result<(), String> {
    cargo_ok(&["cargo", "fmt", "--all", "--", "--check"])?;
    clippy()?;
    cargo_ok(&["cargo", "test", "--workspace"])?;
    layers()?;
    widgets(&root()?, None)?;
    println!("xtask ci: all gates passed");
    Ok(())
}

/// The weston end-to-end gate (docs/adr/0004): builds the app, then runs the `@weston` scenarios of
/// `apps/stencilcraft/specs/weston` on a headless Weston. It is not part of `ci`, which needs no
/// compositor; the e2e job of `.github/workflows/ci.yml` runs it. A machine without Weston fails
/// (`E2E_REQUIRE=1`) instead of passing a gate that ran nothing.
fn e2e() -> Result<(), String> {
    let mut build = cargo()?;
    build.args(["build", "-p", "stencilcraft"]);
    run(build, "cargo build -p stencilcraft")?;
    let mut test = cargo()?;
    test.args([
        "test",
        "-p",
        "stencilcraft-e2e",
        "--test",
        "weston",
        "--",
        "--nocapture",
    ])
    .env("E2E_WESTON", "1")
    .env("E2E_REQUIRE", "1");
    run(test, "cargo test -p stencilcraft-e2e --test weston")
}

/// The baseline of design-lint findings the UI had when the check was added. A count may fall, never rise.
const DESIGN_BASELINE: &str = "design-lint.baseline.toml";

/// Keeps the UI on the suite's shared widgets, with the suite's own checker (craft-design-lint).
///
/// `clippy.toml` must carry the suite's template, which makes `cargo clippy` refuse stock egui widgets,
/// stock tooltips and raw colour constructors. The sources named in `design-lint.toml` are then read for
/// literal sizes, named colour constants and style changes, and each file's count is held at its
/// baseline. `--list` prints every finding. `--write` merges the template into `clippy.toml` and records
/// the counts again after findings were removed; it refuses, and writes nothing, when a count is above
/// the recorded one or a file does not parse.
fn widgets(root: &Path, option: Option<&str>) -> Result<(), String> {
    use craft_design_lint::{Baseline, Config, check, check_clippy, write_clippy};
    let error = |e: craft_design_lint::Error| format!("xtask widgets: {e}");
    let config = Config::load(&root.join("design-lint.toml")).map_err(error)?;
    let baseline = root.join(DESIGN_BASELINE);
    match option {
        Some("--write") => {
            // A missing baseline records nothing, so only a tree with no findings can start one.
            let recorded = if baseline.is_file() {
                Baseline::load(&baseline).map_err(error)?
            } else {
                Baseline::default()
            };
            let report = check(&config, root).map_err(error)?;
            let lowered = lowered_baseline(&recorded, &report).map_err(|rises| {
                print!("{rises}");
                format!(
                    "xtask widgets: design-system findings above the baseline; {DESIGN_BASELINE} is unchanged"
                )
            })?;
            write_clippy(root).map_err(error)?;
            std::fs::write(&baseline, lowered.to_toml_with_header(BASELINE_HEADER))
                .map_err(|e| format!("xtask widgets: {DESIGN_BASELINE}: {e}"))?;
            println!(
                "Wrote clippy.toml and {DESIGN_BASELINE}: {}",
                report.summary_line()
            );
            Ok(())
        }
        Some("--list") => {
            print!(
                "{}",
                check(&config, root).map_err(error)?.render_with_table()
            );
            Ok(())
        }
        Some(other) => Err(format!(
            "xtask widgets: unknown option {other} (usage: cargo xtask widgets [--write|--list])"
        )),
        None => {
            check_clippy(root).map_err(error)?;
            let result = Baseline::load(&baseline)
                .map_err(error)?
                .check(&check(&config, root).map_err(error)?);
            print!("{}", own_command(&result.render()));
            if result.exit_code() == 0 {
                println!("xtask widgets: ok");
                Ok(())
            } else {
                Err("xtask widgets: design-system findings above the baseline".to_string())
            }
        }
    }
}

/// The comment at the top of the baseline file, naming this repository's commands.
const BASELINE_HEADER: &str = "# craft-design-lint baseline: finding counts per file and rule.\n# `cargo xtask widgets` fails when a count rises; after removing findings, lower it with `cargo xtask widgets --write`.\n\n";

/// The checker's output with its own command line replaced by the one this repository has.
fn own_command(rendered: &str) -> String {
    rendered.replace("`check --write-baseline`", "`cargo xtask widgets --write`")
}

/// The baseline `--write` may record: the counts of `report`, when none is above `recorded` and every
/// file parses. A recorded count only falls: a rise is a finding to remove, and a file that does not parse
/// would drop its counts, so either is an error: the checker's list of them.
fn lowered_baseline(
    recorded: &craft_design_lint::Baseline,
    report: &craft_design_lint::Report,
) -> Result<craft_design_lint::Baseline, String> {
    let result = recorded.check(report);
    if result.exit_code() == 0 {
        Ok(craft_design_lint::Baseline::from_report(report))
    } else {
        Err(result.render())
    }
}

fn clippy() -> Result<(), String> {
    cargo_ok(&[
        "cargo",
        "clippy",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ])
}

fn cargo_ok(argv: &[&str]) -> Result<(), String> {
    let (first, rest) = argv
        .split_first()
        .ok_or_else(|| "xtask: no command given".to_string())?;
    let status = Command::new(first)
        .args(rest)
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("xtask: {first} failed: {status}"))
    }
}

/// Layering: nothing below `crates/ui-egui` may depend on the UI world
/// (egui/eframe/winit/rfd); exports never depend on the engine; check by reading
/// manifests — cheap, honest, and refactor-safe enough while the tree is small.
fn layers() -> Result<(), String> {
    let mut fails: Vec<String> = Vec::new();
    for manifest in [
        "crates/svg",
        "crates/gcode",
        "crates/dispatch",
        "crates/tiling",
        "crates/layout",
        "crates/kerf",
        "crates/geom",
        "crates/doc",
        "crates/engine",
        "crates/mcp",
        "crates/testkit",
        "crates/machine",
        "crates/generate",
        "crates/scan",
        "crates/studio",
        "crates/raster",
        "crates/import",
        "crates/pdf",
    ] {
        let text = std::fs::read_to_string(format!("{manifest}/Cargo.toml"))
            .map_err(|e| format!("xtask layers: {manifest}: {e}"))?;
        for forbidden in ["egui", "eframe", "winit", "rfd", "stencilcraft-ui-egui"] {
            if manifestation_has_ui_dep(&text, forbidden) {
                fails.push(format!(
                    "{manifest} depends on {forbidden} (layering violation)"
                ));
            }
        }
        // Exports must not pull in the engine (keep them independent serializers).
        if ["crates/svg", "crates/gcode", "crates/pdf", "crates/import"].contains(&manifest)
            && text.contains("stencilcraft-engine")
        {
            fails.push(format!(
                "{manifest}: an export crate depends on the engine (export layering violation)"
            ));
        }
    }
    if fails.is_empty() {
        println!("xtask layers: ok");
        Ok(())
    } else {
        Err(format!(
            "xtask layers: {}\n  - {}",
            fails.len(),
            fails.join("\n  - ")
        ))
    }
}

fn manifestation_has_ui_dep(manifest: &str, forbidden: &str) -> bool {
    // Look at [dependencies] only (dev-deps may use UI crate test helpers).
    let mut in_dependencies = false;
    for line in manifest.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_dependencies = trimmed == "[dependencies]";
            continue;
        }
        if in_dependencies && trimmed.contains(forbidden) {
            return true;
        }
    }
    false
}

fn help() {
    println!("cargo xtask — StencilCraft automation");
    println!("  ci      fmt --check + clippy + tests + layers + widgets");
    println!(
        "  e2e     real window on a headless Weston: the @weston Gherkin scenarios (needs weston)"
    );
    println!("  layers  layering checks (nothing below ui-egui touches egui)");
    println!(
        "  widgets shared-widget check: clippy.toml carries the suite's list, findings stay at the baseline (--list, --write)"
    );
    println!("  fmt     cargo fmt --all");
    println!("  clippy  cargo clippy --workspace --all-targets");
    println!("  test    cargo test --workspace");
    println!("  i18n-report  show missing translations for menus, tools and New Document");
    println!("  version show or set the workspace version");
}

#[cfg(test)]
mod tests {
    use super::lowered_baseline;
    use craft_design_lint::{Baseline, Finding, Report};
    use std::path::{Path, PathBuf};

    fn report(findings: &[(&str, &'static str)]) -> Report {
        let findings = findings
            .iter()
            .map(|(path, rule)| Finding {
                path: PathBuf::from(path),
                ..Finding::new(rule, 1, 1, 1, String::new())
            })
            .collect();
        Report {
            findings,
            ..Report::default()
        }
    }

    fn recorded(text: &str) -> Result<Baseline, String> {
        Baseline::parse(Path::new("baseline.toml"), text).map_err(|e| e.to_string())
    }

    #[test]
    fn write_records_a_fall_and_refuses_a_rise_or_a_file_that_does_not_parse() -> Result<(), String>
    {
        let two = recorded("[\"a.rs\"]\nstyle-mutation = 2\n")?;
        let fallen = lowered_baseline(&two, &report(&[("a.rs", "style-mutation")]))?;
        assert_eq!(fallen.count("a.rs", "style-mutation"), 1);

        let three = [("a.rs", "style-mutation"); 3];
        assert!(lowered_baseline(&two, &report(&three)).is_err());
        // A count that moves to another file is a rise there, though the total is unchanged.
        let moved = [("a.rs", "style-mutation"), ("b.rs", "style-mutation")];
        assert!(lowered_baseline(&two, &report(&moved)).is_err());
        assert!(lowered_baseline(&two, &report(&[("a.rs", "parse")])).is_err());
        // With no baseline recorded, any finding is a rise.
        assert!(
            lowered_baseline(&Baseline::default(), &report(&[("a.rs", "style-mutation")])).is_err()
        );
        Ok(())
    }
}
