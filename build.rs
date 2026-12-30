use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-env-changed=TS_RC");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=build.rs");
    let Some(compiler) = env::var_os("TS_RC") else {
        return;
    };
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let version = env!("CARGO_PKG_VERSION");
    let parts = version.replace('.', ",");
    let rc = path.join("version.rc");
    fs::write(
        &rc,
        format!(
            r#"
1 VERSIONINFO
FILEVERSION {parts},0
PRODUCTVERSION {parts},0
FILEOS 0x40004
FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904B0"
  BEGIN
   VALUE "CompanyName", "Namsr\0"
   VALUE "FileDescription", "Tarkov Stats\0"
   VALUE "FileVersion", "{version}\0"
   VALUE "OriginalFilename", "tarkov-stats-app.exe\0"
   VALUE "ProductName", "Tarkov Stats\0"
   VALUE "ProductVersion", "{version}\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x0409, 1200
 END
END
"#
        ),
    )
    .unwrap();
    let msvc = env::var("CARGO_CFG_TARGET_ENV").unwrap() == "msvc";
    let out = path.join(if msvc { "version.res" } else { "version.o" });
    let mut cmd = Command::new(compiler);
    if msvc {
        cmd.args(["/nologo", "/fo"]).arg(&out).arg(rc);
    } else {
        cmd.arg(rc).arg("-O").arg("coff").arg("-o").arg(&out);
    }
    assert!(cmd.status().expect("Windows resource compiler").success());
    println!(
        "cargo:rustc-link-arg-bin=tarkov-stats-app={}",
        out.display()
    );
}
