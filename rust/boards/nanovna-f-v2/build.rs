use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "none" {
        return;
    }
    assert_eq!(env::var("TARGET").unwrap(), "thumbv7em-none-eabihf");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let sdk = PathBuf::from(env::var_os("AT32_SDK").expect("run ./check"));
    let root = PathBuf::from("../../..");
    let board = root.join("NANOVNA_F_V2");
    let ui = root.join("vna_modules");
    let cdc = sdk.join("middlewares/usbd_class/cdc");
    let drivers = sdk.join("middlewares/usbd_drivers");
    let usb = sdk.join("project/at_start_f403a/examples/usb_device/virtual_comport/inc");
    let conf = fs::read_to_string(usb.join("usb_conf.h")).unwrap();
    fs::write(
        out.join("usb_conf.h"),
        conf.replace("at32f403a_407_board.h", "at32f403a_407.h"),
    )
    .unwrap();
    let inc = [
        out.clone(),
        board.clone(),
        ui.clone(),
        root,
        usb,
        sdk.join("libraries/cmsis/cm4/core_support"),
        sdk.join("libraries/cmsis/cm4/device_support"),
        sdk.join("libraries/drivers/inc"),
        drivers.join("inc"),
        cdc.clone(),
    ];
    println!("cargo:rerun-if-env-changed=AT32_SDK");
    for f in [
        "memory.x",
        "usb.c",
        "../../../NANOVNA_F_V2",
        "../../../vna_modules",
    ] {
        println!("cargo:rerun-if-changed={f}");
    }
    let flags = [
        "-mcpu=cortex-m4",
        "-mthumb",
        "-mfpu=fpv4-sp-d16",
        "-mfloat-abi=hard",
    ];
    // Limit class data stages to the driver's control buffer and identify this board.
    let class = fs::read_to_string(cdc.join("cdc_class.c")).unwrap();
    let marker = "case USB_REQ_TYPE_CLASS:";
    assert_eq!(class.matches(marker).count(), 1);
    fs::write(out.join("cdc_class.c"),class.replace(marker,
        "case USB_REQ_TYPE_CLASS: if (setup->wLength > sizeof(pcdc->g_cmd)) { usbd_ctrl_unsupport(pudev); break; }")).unwrap();
    let desc = fs::read_to_string(cdc.join("cdc_desc.h")).unwrap();
    fs::write(
        out.join("cdc_desc.h"),
        desc.replace("AT32 Virtual Com Port  ", "NanoVNA-F V2 Embassy"),
    )
    .unwrap();
    fs::copy(cdc.join("cdc_desc.c"), out.join("cdc_desc.c")).unwrap();
    let archive = out.join("libboard.a");
    let mut ar = Command::new("arm-none-eabi-ar");
    ar.arg("rcs").arg(&archive);
    for source in [
        board.join("dipstick.c"),
        board.join("hw.c"),
        board.join("dt_fonts_x15.c"),
        ui.join("dt_screens.c"),
        ui.join("dt_gfx.c"),
        PathBuf::from("usb.c"),
        sdk.join("libraries/drivers/src/at32f403a_407_usb.c"),
        sdk.join("libraries/drivers/src/at32f403a_407_crm.c"),
        drivers.join("src/usbd_core.c"),
        drivers.join("src/usbd_int.c"),
        drivers.join("src/usbd_sdr.c"),
        out.join("cdc_class.c"),
        out.join("cdc_desc.c"),
    ] {
        let obj = out.join(source.file_name().unwrap()).with_extension("o");
        let mut cc = Command::new("arm-none-eabi-gcc");
        cc.arg(format!(
            "-DDT_RUST_VERSION=\"{}\"",
            env!("CARGO_PKG_VERSION")
        ));
        cc.args(flags).args([
            "-std=gnu11",
            "-O2",
            "-fno-strict-aliasing",
            "-fdata-sections",
            "-ffunction-sections",
            "-ffreestanding",
            "-include",
            "stddef.h",
            "-DDT_V2",
            "-DDT_FV2",
            "-DDT_SCALE2=3",
            "-DDT_EMBASSY",
            "-DAT32F403AVGT7",
        ]);
        for dir in &inc {
            cc.arg("-I").arg(dir);
        }
        assert!(
            cc.arg("-c")
                .arg(&source)
                .arg("-o")
                .arg(&obj)
                .status()
                .unwrap()
                .success(),
            "{}",
            source.display()
        );
        ar.arg(obj);
    }
    assert!(ar.status().unwrap().success());
    fs::copy("memory.x", out.join("memory.x")).unwrap();
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rustc-link-arg=-Tlink.x");
    println!("cargo:rustc-link-lib=static=board");
    for lib in ["m", "c_nano", "gcc", "nosys"] {
        let res = Command::new("arm-none-eabi-gcc")
            .args(flags)
            .arg(format!("-print-file-name=lib{lib}.a"))
            .output()
            .unwrap();
        let file = PathBuf::from(String::from_utf8(res.stdout).unwrap().trim());
        assert!(file.is_file(), "missing {lib}");
        println!(
            "cargo:rustc-link-search={}",
            file.parent().unwrap().display()
        );
        println!("cargo:rustc-link-lib=static={lib}");
    }
}
