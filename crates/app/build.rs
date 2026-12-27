// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
//! Puts the icon, the version and the manifest into the program.
use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=res");
    println!("cargo:rerun-if-env-changed=ZEILAND_COMMIT");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let numbers = version.split('-').next().unwrap().replace('.', ",");
    let res = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("res").display().to_string().replace('\\', "/");
    let script = out.join("zeiland.rc");
    fs::write(&script, format!(r#"#pragma code_page(65001)
1 ICON "{res}/zeiland.ico"
1 24 "{res}/zeiland.manifest"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 1
{{
  BLOCK "StringFileInfo" {{ BLOCK "040904B0" {{
    VALUE "CompanyName", "ZEIGARN"
    VALUE "FileDescription", "ZeiLand"
    VALUE "FileVersion", "{version}"
    VALUE "InternalName", "ZeiLand"
    VALUE "LegalCopyright", "(c) 2026 ZEIGARN, github.com/zeigarn/ZeiLand, PolyForm Noncommercial 1.0.0"
    VALUE "OriginalFilename", "ZeiLand.exe"
    VALUE "ProductName", "ZeiLand"
    VALUE "ProductVersion", "{version}"
  }} }}
  BLOCK "VarFileInfo" {{ VALUE "Translation", 0x409, 1200 }}
}}
"#)).unwrap();
    let msvc = env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let (made, ran) = if msvc {
        let made = out.join("zeiland.res");
        let ran = Command::new("rc.exe").args(["/nologo", "/fo"]).arg(&made).arg(&script).status();
        (made, ran)
    } else {
        let made = out.join("zeiland.res.o");
        let ran = Command::new("x86_64-w64-mingw32-windres").args(["-O", "coff", "-o"]).arg(&made).arg(&script).status();
        (made, ran)
    };
    match ran {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bins={}", made.display()),
        other => println!("cargo:warning=without icon and version: {other:?}"),
    }
}
