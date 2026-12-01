use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=assets/soundboard-app.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let sdk_arch = match arch.as_str() {
        "x86_64" => "x64",
        "x86" => "x86",
        "aarch64" => "arm64",
        other => {
            println!("cargo:warning=Unsupported Windows target arch for rc.exe: {other}");
            return;
        }
    };

    let Some(rc_exe) = find_rc_exe(sdk_arch) else {
        println!(
            "cargo:warning=rc.exe not found in PATH or Windows Kits 10; skipping Windows icon/version resource embedding"
        );
        return;
    };

    let manifest_dir = env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".to_string());
    let ico_path = Path::new(&manifest_dir)
        .join("assets")
        .join("soundboard-app.ico");
    if !ico_path.is_file() {
        println!(
            "cargo:warning=Windows app icon not found at {}; skipping resource embedding",
            ico_path.display()
        );
        return;
    }

    let ico_rc_path = ico_path.to_string_lossy().replace('\\', "/");
    let major = env::var("CARGO_PKG_VERSION_MAJOR").unwrap_or_else(|_| "1".to_string());
    let minor = env::var("CARGO_PKG_VERSION_MINOR").unwrap_or_else(|_| "0".to_string());
    let patch = env::var("CARGO_PKG_VERSION_PATCH").unwrap_or_else(|_| "0".to_string());
    let ver_commas = format!("{major},{minor},{patch},0");
    let ver_dots = format!("{major}.{minor}.{patch}.0");

    let rc_content = format!(
        r#"1 ICON "{ico_rc_path}"

1 VERSIONINFO
FILEVERSION {ver_commas}
PRODUCTVERSION {ver_commas}
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "CompanyName", "Soundboard\0"
            VALUE "FileDescription", "Soundboard\0"
            VALUE "FileVersion", "{ver_dots}\0"
            VALUE "InternalName", "soundboard-kb\0"
            VALUE "OriginalFilename", "soundboard-kb.exe\0"
            VALUE "ProductName", "Soundboard\0"
            VALUE "ProductVersion", "{ver_dots}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
    );

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR must be set"));
    let rc_path = out_dir.join("app_icon.rc");
    let res_path = out_dir.join("app_icon.res");

    if let Err(err) = fs::write(&rc_path, rc_content) {
        println!("cargo:warning=Failed to write {}: {err}", rc_path.display());
        return;
    }

    let status = Command::new(&rc_exe)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .status();

    match status {
        Ok(exit) if exit.success() => {
            println!("cargo:rustc-link-arg-bins={}", res_path.display());
        }
        Ok(exit) => {
            println!(
                "cargo:warning=rc.exe ({}) exited with {exit}; skipping Windows resource embedding",
                rc_exe.display()
            );
        }
        Err(err) => {
            println!(
                "cargo:warning=Failed to execute rc.exe ({}): {err}",
                rc_exe.display()
            );
        }
    }
}

fn find_rc_exe(sdk_arch: &str) -> Option<PathBuf> {
    if let Some(paths) = env::var_os("PATH") {
        for dir in env::split_paths(&paths) {
            let candidate = dir.join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    for env_var in ["ProgramFiles(x86)", "ProgramFiles"] {
        let Some(root) = env::var_os(env_var) else {
            continue;
        };
        let kits_bin = PathBuf::from(root)
            .join("Windows Kits")
            .join("10")
            .join("bin");
        if !kits_bin.is_dir() {
            continue;
        }

        let mut versioned_dirs: Vec<(Vec<u64>, PathBuf)> = Vec::new();
        if let Ok(entries) = fs::read_dir(&kits_bin) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let name = entry.file_name();
                let name_str = name.to_string_lossy();
                let parts: Option<Vec<u64>> =
                    name_str.split('.').map(|s| s.parse::<u64>().ok()).collect();
                if let Some(ver) = parts {
                    versioned_dirs.push((ver, path));
                }
            }
        }
        versioned_dirs.sort_by(|a, b| b.0.cmp(&a.0));

        for (_, dir) in versioned_dirs {
            let candidate = dir.join(sdk_arch).join("rc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }

        let unversioned = kits_bin.join(sdk_arch).join("rc.exe");
        if unversioned.is_file() {
            return Some(unversioned);
        }
    }

    None
}
