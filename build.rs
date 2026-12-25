//! 编 Windows 版时把图标和版本信息放进 exe。没有 windres 就跳过，只是文件上没有图标。
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=tools/island.ico");
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    if env("CARGO_CFG_TARGET_OS") != "windows" || env("CARGO_CFG_TARGET_ENV") != "gnu" {
        return;
    }
    let (out, ver) = (env("OUT_DIR"), env("CARGO_PKG_VERSION"));
    let n = ver.replace('.', ",");
    let rc = format!(
        r#"#pragma code_page(65001)
1 ICON "{}/tools/island.ico"
1 VERSIONINFO
FILEVERSION {n},0
PRODUCTVERSION {n},0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "080404B0"
    BEGIN
      VALUE "ProductName", "灰湾岛"
      VALUE "FileDescription", "灰湾岛"
      VALUE "FileVersion", "{ver}"
      VALUE "ProductVersion", "{ver}"
      VALUE "OriginalFilename", "lulu.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0804, 1200
  END
END
"#,
        env("CARGO_MANIFEST_DIR")
    );
    let (src, obj) = (format!("{out}/island.rc"), format!("{out}/island.o"));
    std::fs::write(&src, rc).unwrap();
    let ok = ["x86_64-w64-mingw32-windres", "windres"].iter().any(|w| Command::new(w).args(["-c", "65001", "-i", &src, "-o", &obj]).status().is_ok_and(|s| s.success()));
    if ok {
        println!("cargo:rustc-link-arg-bin=lulu={obj}");
    } else {
        println!("cargo:warning=没有 windres，exe 上不带图标");
    }
}
