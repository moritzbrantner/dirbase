//! Builds the embedded overview UI from `ui/` with Bun on every Cargo build that
//! needs it. The bundle is generated output and is not committed: Cargo embeds
//! the files this script writes to `OUT_DIR`. A missing Bun fails the build with
//! instructions instead of producing a binary without its overview UI.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

/// Output directory override understood by `ui/esbuild.config.mjs`.
const UI_OUT_DIR_ENV: &str = "DIRBASE_UI_OUT_DIR";

fn main() {
    if let Err(error) = build_overview_assets() {
        panic!("{error}");
    }
}

fn build_overview_assets() -> Result<(), String> {
    let manifest_dir =
        PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(|err| err.to_string())?);
    let out_dir = PathBuf::from(env::var("OUT_DIR").map_err(|err| err.to_string())?);
    let ui_dir = manifest_dir.join("ui");
    let output_files = [out_dir.join("overview.js"), out_dir.join("overview.css")];

    let mut input_files = vec![
        ui_dir.join("package.json"),
        ui_dir.join("bun.lock"),
        ui_dir.join("esbuild.config.mjs"),
        ui_dir.join("tsconfig.json"),
    ];
    collect_files(&ui_dir.join("src"), &mut input_files)
        .map_err(|err| format!("Failed to inspect UI sources: {err}"))?;
    for path in &input_files {
        println!("cargo:rerun-if-changed={}", path.display());
    }

    if !ui_dir.join("node_modules").is_dir() {
        run_bun(&ui_dir, &["install", "--frozen-lockfile"], &out_dir)?;
    }
    run_bun(&ui_dir, &["run", "build"], &out_dir)?;

    let missing: Vec<_> = output_files.iter().filter(|path| !path.exists()).collect();
    if !missing.is_empty() {
        return Err(format!("The overview UI build finished without producing {missing:?}."));
    }

    Ok(())
}

fn run_bun(ui_dir: &Path, args: &[&str], out_dir: &Path) -> Result<(), String> {
    let command = format!("bun {}", args.join(" "));
    let output = Command::new("bun")
        .args(args)
        .env(UI_OUT_DIR_ENV, out_dir)
        .current_dir(ui_dir)
        .output()
        .map_err(|err| match err.kind() {
            io::ErrorKind::NotFound => "Bun is required to build dirbase: Cargo builds the embedded overview UI from ui/ with Bun.\nInstall Bun (https://bun.sh) and rerun the Cargo command.".to_string(),
            _ => format!("Failed to start `{command}` for the overview UI: {err}"),
        })?;

    if output.status.success() {
        return Ok(());
    }

    let mut message = format!("`{command}` failed in {}.", ui_dir.display());
    for (label, stream) in [("stdout", &output.stdout), ("stderr", &output.stderr)] {
        let text = String::from_utf8_lossy(stream);
        if !text.trim().is_empty() {
            message.push_str(&format!("\n{label}:\n{}", text.trim()));
        }
    }
    Err(message)
}

fn collect_files(dir: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    if !dir.exists() {
        return Ok(());
    }

    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect_files(&path, files)?;
        } else if path.file_name().is_some_and(|name| name == "tailwind.generated.css") {
            // Written by the build itself; watching it would rerun every build.
            continue;
        } else {
            files.push(path);
        }
    }

    Ok(())
}
