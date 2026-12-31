//! Puts the icon, manifest and version into the exe. Installed 4.x copies check the version of a
//! downloaded update, so it must be the package version.
use std::{env, fs, path::Path, path::PathBuf, process::Command};

fn main() {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon = root.join("../../calendar.ico");
    let manifest = root.join("app.manifest");
    for file in [&icon, &manifest] {
        println!("cargo:rerun-if-changed={}", file.display());
    }
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let numbers = version.replace('.', ",");
    let path = |p: &PathBuf| p.display().to_string().replace('\\', "/");
    let script = format!(
        r#"#pragma code_page(65001)
1 ICON "{icon}"
1 24 "{manifest}"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 1
{{
  BLOCK "StringFileInfo" {{
    BLOCK "041204b0" {{
      VALUE "FileDescription", "펫 캘린더"
      VALUE "ProductName", "PetCalendar"
      VALUE "OriginalFilename", "PetCalendar.exe"
      VALUE "FileVersion", "{version}.0"
      VALUE "ProductVersion", "{version}.0"
    }}
  }}
  BLOCK "VarFileInfo" {{ VALUE "Translation", 0x0412, 1200 }}
}}
"#,
        icon = path(&icon),
        manifest = path(&manifest)
    );
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let rc = out.join("app.rc");
    fs::write(&rc, script).unwrap();
    let object = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let object = out.join("app.res");
        let tool = sdk_tool().expect("rc.exe of the Windows SDK was not found");
        assert!(Command::new(tool).args(["/nologo", "/fo"]).arg(&object).arg(&rc).status().unwrap().success());
        object
    } else {
        let object = out.join("app.o");
        let done = Command::new("windres").args(["-c", "65001", "-O", "coff"]).arg(&rc).arg(&object).status();
        assert!(done.expect("windres (llvm-mingw) is not on PATH: run tools/rust-env.ps1").success());
        object
    };
    println!("cargo:rustc-link-arg-bins={}", object.display());
}

/// The resource compiler of the newest installed Windows SDK.
fn sdk_tool() -> Option<PathBuf> {
    let kits = Path::new(&env::var_os("ProgramFiles(x86)")?).join("Windows Kits/10/bin");
    let mut found: Vec<PathBuf> = fs::read_dir(kits).ok()?.flatten().map(|e| e.path().join("x64/rc.exe")).filter(|p| p.exists()).collect();
    found.sort();
    found.pop()
}
