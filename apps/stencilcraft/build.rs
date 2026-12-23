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

    emit_i18n_and_fonts();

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

/// Generates `$OUT_DIR/craft_i18n.rs` from `CRAFT_I18N_DIR` via `craft-i18n-build` and
/// `$OUT_DIR/craft_fonts.rs` from `CRAFT_FONTS_DIR` via `craft-fonts-build` (cutting any
/// `role: ui` CJK interface faces to the embedded catalogs' characters). Without either checkout
/// (and without `*_REQUIRED=1`), writes empty tables so local builds keep working in English.
fn emit_i18n_and_fonts() {
    let locales = match craft_i18n_build::Catalogs::new("stencilcraft").write("craft_i18n.rs") {
        Ok(locales) => locales,
        Err(error) => {
            println!("cargo::error={error}");
            Vec::new()
        }
    };
    let wasm = craft_fonts_build::target_is_wasm();
    let catalogs: Vec<std::path::PathBuf> = locales
        .iter()
        .flat_map(|locale| locale.files())
        .map(std::path::Path::to_path_buf)
        .collect();
    let embed = craft_fonts_build::Embed::new()
        .subset_to(catalogs)
        .filter(move |face| !wasm || face.has_script("Jpan"));
    let embed = if wasm { embed.required(false) } else { embed };
    if let Err(error) = embed.write("craft_fonts.rs") {
        println!("cargo::error={error}");
    }
}
