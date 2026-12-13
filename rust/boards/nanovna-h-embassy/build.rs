use std::{env, path::PathBuf, process::Command};
fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let bin = env::var_os("ARM_GCC_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("HOME").unwrap())
                .join(".cache/toolchains/gcc-arm-none-eabi-8-2018-q4-major/bin")
        });
    let panel = "../../backend/dipstick";
    println!("cargo:rerun-if-env-changed=ARM_GCC_BIN");
    println!("cargo:rerun-if-changed={panel}");
    println!("cargo:rerun-if-changed=memory.x");
    println!("cargo:rustc-check-cfg=cfg(board_h4)");
    println!("cargo:rustc-check-cfg=cfg(f072_headless)");
    println!("cargo:rustc-cfg=f072_headless");
    for name in ["lite", "dt_fonts", "format"] {
        let obj = out.join(format!("{name}.o"));
        assert!(
            Command::new(bin.join("arm-none-eabi-gcc"))
                .args([
                    "-mcpu=cortex-m0",
                    "-mthumb",
                    "-std=c11",
                    "-Os",
                    "-fno-strict-aliasing",
                    "-fno-jump-tables",
                    "-ffunction-sections",
                    "-fdata-sections",
                    "-fstack-usage",
                    "-Werror=implicit-function-declaration",
                    "-DEMBASSY_F072",
                    "-c"
                ])
                .arg(format!("{panel}/{name}.c"))
                .arg("-o")
                .arg(&obj)
                .status()
                .unwrap()
                .success()
        );
        println!("cargo:rustc-link-arg={}", obj.display());
    }
    std::fs::copy("memory.x", out.join("memory.x")).unwrap();
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rustc-link-arg=-Tlink.x");
    println!(
        "cargo:rustc-link-arg=-Map={}",
        out.join("embassy.map").display()
    );
    println!(
        "cargo:rustc-link-search={}",
        bin.join("../arm-none-eabi/lib/thumb/v6-m/nofp").display()
    );
    println!("cargo:rustc-link-arg=-lc_nano");
}
