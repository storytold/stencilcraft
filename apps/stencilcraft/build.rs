//! Windows resources, and the build-time channel and version baked into the binary.
//!
//! `STENCILCRAFT_BUILD_CHANNEL=nightly-v1` selects the Launcher's nightly-v1 flavor: it must come
//! with an exact `STENCILCRAFT_VERSION` feed identity (`X.Y.Z-nightly.YYYYMMDD.<run>.<attempt>.g<sha12>`)
//! plus the matching `STENCILCRAFT_BUILD_SHA` and `STENCILCRAFT_BUILD_DATE`. Unset, empty or `stable`
//! is the stable build; anything else is a build error, so a runtime environment cannot promote it.
//!
//! The icon and VERSIONINFO go into `stencilcraft.exe` only. A missing resource compiler is a
//! warning, so a cross-compile from macOS or Linux still links, unless `STENCILCRAFT_REQUIRE_WINRES=1`
//! (set by the release workflow) turns it into an error.

#[path = "src/build_channel.rs"]
mod build_channel;

fn die(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1);
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=STENCILCRAFT_BUILD_CHANNEL");
    println!("cargo:rerun-if-env-changed=STENCILCRAFT_VERSION");
    println!("cargo:rerun-if-env-changed=STENCILCRAFT_OVERRIDE_VERSION");
    println!("cargo:rerun-if-env-changed=STENCILCRAFT_BUILD_SHA");
    println!("cargo:rerun-if-env-changed=STENCILCRAFT_BUILD_DATE");
    println!("cargo:rustc-check-cfg=cfg(stencilcraft_nightly_v1)");
    let nightly = match std::env::var("STENCILCRAFT_BUILD_CHANNEL").as_deref() {
        Ok("nightly-v1") => {
            println!("cargo:rustc-cfg=stencilcraft_nightly_v1");
            true
        }
        // An empty value (an unset CI input) means the default stable build.
        Ok("stable" | "") | Err(std::env::VarError::NotPresent) => false,
        // A non-UTF-8 value is as unusable as an unknown one: refuse it instead of guessing.
        Ok(_) | Err(std::env::VarError::NotUnicode(_)) => {
            die("unsupported STENCILCRAFT_BUILD_CHANNEL (expected stable or nightly-v1)")
        }
    };
    let built_version = if nightly {
        // The shared workflow exports the prepared version as `STENCILCRAFT_VERSION` and, for the
        // binary, an override of the same value; both must agree when both are set.
        let prepared = std::env::var("STENCILCRAFT_VERSION").ok();
        let overridden = std::env::var("STENCILCRAFT_OVERRIDE_VERSION").ok();
        if let (Some(prepared), Some(overridden)) = (&prepared, &overridden)
            && prepared != overridden
        {
            die("STENCILCRAFT_VERSION and STENCILCRAFT_OVERRIDE_VERSION disagree");
        }
        let Some(version) = overridden.or(prepared) else {
            die("nightly-v1 requires an explicit STENCILCRAFT_VERSION feed identity");
        };
        if !build_channel::is_nightly_version(&version) {
            die(
                "nightly-v1 requires STENCILCRAFT_VERSION to be X.Y.Z-nightly.YYYYMMDD.<run>.<attempt>.g<sha12>",
            );
        }
        let sha = std::env::var("STENCILCRAFT_BUILD_SHA").unwrap_or_default();
        if sha.len() != 40
            || !sha
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            die("nightly-v1 requires STENCILCRAFT_BUILD_SHA to be the 40-hex source commit");
        }
        if build_channel::nightly_commit(&version) != Some(&sha[..12]) {
            die("STENCILCRAFT_VERSION names a different commit than STENCILCRAFT_BUILD_SHA");
        }
        let date = std::env::var("STENCILCRAFT_BUILD_DATE").unwrap_or_default();
        let digits: Vec<char> = date.chars().filter(|c| c.is_ascii_digit()).collect();
        if date.len() != 10
            || date.as_bytes()[4] != b'-'
            || date.as_bytes()[7] != b'-'
            || digits.iter().collect::<String>() != date.replace('-', "")
        {
            die("nightly-v1 requires STENCILCRAFT_BUILD_DATE as YYYY-MM-DD");
        }
        if build_channel::nightly_date_digits(&version) != Some(&date.replace('-', "")) {
            die("STENCILCRAFT_VERSION names a different date than STENCILCRAFT_BUILD_DATE");
        }
        // A nightly-only name: `option_env!` reads the compiler's process environment, and stable
        // packaging always exports STENCILCRAFT_BUILD_SHA, which must not turn a Stable build nightly.
        println!("cargo:rustc-env=STENCILCRAFT_NIGHTLY_COMMIT={sha}");
        println!("cargo:rustc-env=STENCILCRAFT_BUILD_DATE={date}");
        version
    } else {
        std::env::var("CARGO_PKG_VERSION").unwrap_or_default()
    };
    // One compile-time identity for `--version`, About and the session record.
    println!("cargo:rustc-env=STENCILCRAFT_BUILT_VERSION={built_version}");

    emit_i18n_catalogs();

    println!("cargo:rerun-if-changed=../../assets/app-icon/stencilcraft.ico");
    println!("cargo:rerun-if-changed=../../assets/app-icon/stencilcraft-nightly.ico");
    println!("cargo:rerun-if-env-changed=STENCILCRAFT_REQUIRE_WINRES");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon(build_channel::windows_icon_path(nightly))
        .set(
            "ProductName",
            if nightly {
                "StencilCraft Nightly"
            } else {
                "StencilCraft"
            },
        )
        .set(
            "FileDescription",
            if nightly {
                "StencilCraft Nightly cut preparation"
            } else {
                "StencilCraft cut preparation"
            },
        )
        .set("CompanyName", "Learning Machines LLC")
        .set(
            "LegalCopyright",
            "Copyright (c) the StencilCraft authors. MIT OR Apache-2.0.",
        )
        .set("OriginalFilename", "stencilcraft.exe")
        .set("InternalName", "stencilcraft");
    if nightly {
        // The Launcher checks the PE ProductVersion against the exact feed identity, not FileVersion.
        res.set("ProductVersion", &built_version);
    }
    if let Err(e) = res.compile() {
        if std::env::var_os("STENCILCRAFT_REQUIRE_WINRES").is_some() {
            die(&format!("embedding Windows resources failed: {e}"));
        }
        println!("cargo:warning=stencilcraft.exe built without icon/version resources: {e}");
    }
}

/// Generates `$OUT_DIR/craft_i18n.rs` from `CRAFT_I18N_DIR/locales/*/stencilcraft.tsv` (and
/// optional `common.tsv`) when `CRAFT_I18N_DIR` is set. Without `CRAFT_I18N_DIR` (and without
/// `CRAFT_I18N_REQUIRED=1`), emits an empty `&[]` slice so default builds remain English-only.
fn emit_i18n_catalogs() {
    use std::collections::BTreeMap;
    use std::fmt::Write as _;
    use std::path::PathBuf;

    println!("cargo:rerun-if-env-changed=CRAFT_I18N_DIR");
    println!("cargo:rerun-if-env-changed=CRAFT_I18N_REQUIRED");

    let required = std::env::var("CRAFT_I18N_REQUIRED").as_deref() == Ok("1");
    let out_dir = PathBuf::from(
        std::env::var_os("OUT_DIR").unwrap_or_else(|| die("OUT_DIR is not set for build.rs")),
    );
    let out_file = out_dir.join("craft_i18n.rs");

    let dir = match std::env::var("CRAFT_I18N_DIR") {
        Ok(value) if !value.trim().is_empty() => Some(PathBuf::from(value)),
        Ok(_) => None,
        Err(std::env::VarError::NotPresent) => None,
        Err(std::env::VarError::NotUnicode(_)) => {
            die("CRAFT_I18N_DIR must be valid UTF-8");
        }
    };

    let Some(dir) = dir else {
        if required {
            die("CRAFT_I18N_REQUIRED=1 requires CRAFT_I18N_DIR to be set");
        }
        write_if_changed(
            &out_file,
            "pub static CRAFT_I18N: &craft_i18n::Embedded = &[];\n",
        );
        return;
    };

    let locales_dir = if dir.join("locales").is_dir() {
        dir.join("locales")
    } else {
        dir
    };
    if !locales_dir.is_dir() {
        if required {
            die(&format!(
                "CRAFT_I18N_DIR locales directory not found: {}",
                locales_dir.display()
            ));
        }
        println!(
            "cargo:warning=CRAFT_I18N_DIR locales directory not found ({}); building English-only",
            locales_dir.display()
        );
        write_if_changed(
            &out_file,
            "pub static CRAFT_I18N: &craft_i18n::Embedded = &[];\n",
        );
        return;
    }

    println!("cargo:rerun-if-changed={}", locales_dir.display());
    let mut entries: BTreeMap<String, (Option<PathBuf>, Option<PathBuf>)> = BTreeMap::new();
    let read_dir = std::fs::read_dir(&locales_dir)
        .unwrap_or_else(|e| die(&format!("failed to read {}: {e}", locales_dir.display())));
    for entry in read_dir {
        let Ok(entry) = entry else { continue };
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(code) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let common = path.join("common.tsv");
        let app = path.join("stencilcraft.tsv");
        let has_common = common.is_file();
        let has_app = app.is_file();
        if !has_common && !has_app {
            continue;
        }
        if has_common {
            println!("cargo:rerun-if-changed={}", common.display());
        }
        if has_app {
            println!("cargo:rerun-if-changed={}", app.display());
        }
        entries.insert(
            code.to_string(),
            (has_common.then_some(common), has_app.then_some(app)),
        );
    }

    if required && entries.values().all(|(_, app)| app.is_none()) {
        die(&format!(
            "CRAFT_I18N_REQUIRED=1 but no stencilcraft.tsv catalogs found under {}",
            locales_dir.display()
        ));
    }

    let mut code = String::from("pub static CRAFT_I18N: &craft_i18n::Embedded = &[\n");
    for (locale, (common, app)) in entries {
        let common_expr = match common {
            Some(ref path) => format!("include_str!({})", rust_str_lit(path)),
            None => "\"\"".to_string(),
        };
        let app_expr = match app {
            Some(ref path) => format!("include_str!({})", rust_str_lit(path)),
            None => "\"\"".to_string(),
        };
        let _ = writeln!(
            code,
            "    ({}, {}, {}),",
            rust_str_lit_str(&locale),
            common_expr,
            app_expr
        );
    }
    code.push_str("];\n");
    write_if_changed(&out_file, &code);
}

fn rust_str_lit(path: &std::path::Path) -> String {
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    format!("{:?}", abs.to_string_lossy().as_ref())
}

fn rust_str_lit_str(s: &str) -> String {
    format!("{s:?}")
}

fn write_if_changed(path: &std::path::Path, content: &str) {
    if std::fs::read_to_string(path).ok().as_deref() == Some(content) {
        return;
    }
    if let Err(e) = std::fs::write(path, content) {
        die(&format!("failed to write {}: {e}", path.display()));
    }
}
