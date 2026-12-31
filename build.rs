use std::{env, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    match env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("windows") => {
            if env::var("TARGET").as_deref() == Ok("x86_64-pc-windows-gnu") {
                mingw_library_paths();
            }
            println!("cargo:rerun-if-changed=assets/taskmgr.rc");
            println!("cargo:rerun-if-changed=assets/icon.ico");
            embed_resource::compile("assets/taskmgr.rc", embed_resource::NONE)
                .manifest_optional()
                .expect("compile application icon");
        }
        #[cfg(unix)]
        Ok("linux") => linux_xkbcommon(),
        _ => {}
    }
}

fn compiler_library(compiler: &cc::Tool, name: &str) -> Option<PathBuf> {
    let output = compiler.to_command().arg(format!("-print-file-name={name}")).output().ok()?;
    let path = PathBuf::from(String::from_utf8(output.stdout).ok()?.trim());
    (output.status.success() && path.is_absolute() && path.is_file()).then_some(path)
}

// When rust-lld is invoked directly it needs MinGW's runtime and Windows
// import library directories, normally supplied by the GCC driver.
fn mingw_library_paths() {
    let compiler = cc::Build::new().get_compiler();
    for name in ["libkernel32.a", "libgcc.a"] {
        let library =
            compiler_library(&compiler, name).unwrap_or_else(|| panic!("MinGW could not locate {name}"));
        println!("cargo:rustc-link-search=native={}", library.parent().unwrap().display());
    }
}

// Some desktops have the X11 runtime but lack the development linker name.
// Let the target compiler locate it and keep the alias inside Cargo's build tree.
#[cfg(unix)]
fn linux_xkbcommon() {
    use std::os::unix::fs::symlink;
    let compiler = cc::Build::new().get_compiler();
    if compiler_library(&compiler, "libxkbcommon-x11.so").is_none()
        && let Some(runtime) = compiler_library(&compiler, "libxkbcommon-x11.so.0")
    {
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        let link = out.join("libxkbcommon-x11.so");
        if !link.exists() {
            symlink(runtime, link).expect("link XKB runtime");
        }
        println!("cargo:rustc-link-search=native={}", out.display());
    }
}
