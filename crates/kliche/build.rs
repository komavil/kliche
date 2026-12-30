// SPDX-License-Identifier: AGPL-3.0-or-later
//! Windows : icône et informations de version de l'exécutable. FILEVERSION / PRODUCTVERSION = quatre nombres (la
//! pré-version n'y entre pas), le numéro complet est dans les textes FileVersion / ProductVersion. Compilé par
//! `llvm-rc` (construction croisée) ou `rc.exe` ; `RC` pour forcer un autre outil.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../docs/logo/kliche.ico");
    println!("cargo:rerun-if-env-changed=RC");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let ico = std::fs::canonicalize("../../docs/logo/kliche.ico").expect("docs/logo/kliche.ico");
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let v = std::env::var("CARGO_PKG_VERSION").unwrap();
    let nombres = v.split(['-', '+']).next().unwrap().replace('.', ",") + ",0";
    let rc = format!(
        r#"1 ICON "{ico}"
1 VERSIONINFO
FILEVERSION {nombres}
PRODUCTVERSION {nombres}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "kliche"
      VALUE "FileDescription", "kliche"
      VALUE "FileVersion", "{v}"
      VALUE "InternalName", "kliche.exe"
      VALUE "LegalCopyright", "Gregory Roche and Claude Code, AGPL-3.0-or-later"
      VALUE "OriginalFilename", "kliche.exe"
      VALUE "ProductName", "kliche"
      VALUE "ProductVersion", "{v}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#,
        ico = ico.display().to_string().replace('\\', "\\\\")
    );
    let (src, res) = (out.join("kliche.rc"), out.join("kliche.res"));
    std::fs::write(&src, rc).unwrap();
    let outil = std::env::var("RC").unwrap_or_else(|_| if cfg!(windows) { "rc.exe".into() } else { "llvm-rc".into() });
    let ok = std::process::Command::new(&outil).arg("/nologo").arg("/fo").arg(&res).arg(&src).status().is_ok_and(|s| s.success());
    if ok {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    } else {
        println!("cargo:warning={outil} absent ou en échec : exécutable sans icône ni version");
    }
}
