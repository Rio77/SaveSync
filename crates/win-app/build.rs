use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=../../assets/icon.ico");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let rc_path = manifest_dir.join("app.rc");
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_env == "gnu" {
        let obj_path = out_dir.join("savesync_res.o");
        let windres_candidates = ["x86_64-w64-mingw32-windres", "windres"];
        let mut compiled = false;
        let mut last_err = String::new();

        for tool in windres_candidates {
            match Command::new(tool)
                .arg("--input")
                .arg(&rc_path)
                .arg("--output")
                .arg(&obj_path)
                .arg("--output-format=coff")
                .arg("--target=pe-x86-64")
                .status()
            {
                Ok(status) if status.success() => {
                    compiled = true;
                    break;
                }
                Ok(status) => {
                    last_err = format!("{tool} exited with status {status}");
                }
                Err(e) => {
                    last_err = format!("{tool}: {e}");
                }
            }
        }

        if !compiled {
            panic!("Failed to compile Windows icon resource (app.rc): {last_err}");
        }
        // Pass object file directly so GNU ld never drops the .rsrc section.
        println!("cargo:rustc-link-arg={}", obj_path.display());
    } else if target_env == "msvc" {
        let res_path = out_dir.join("savesync_res.res");
        match Command::new("rc.exe")
            .arg("/nologo")
            .arg(format!("/fo{}", res_path.display()))
            .arg(&rc_path)
            .status()
        {
            Ok(status) if status.success() => {
                println!("cargo:rustc-link-arg={}", res_path.display());
            }
            Ok(status) => {
                println!("cargo:warning=rc.exe exited with status {status}; executable icon omitted");
            }
            Err(e) => {
                println!("cargo:warning=rc.exe not found ({e}); executable icon omitted");
            }
        }
    }
}
