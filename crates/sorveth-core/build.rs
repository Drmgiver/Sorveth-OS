// SPDX-License-Identifier: GPL-3.0-only

fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_QEMU_NATIVE_FIXTURE");
    if std::env::var_os("CARGO_FEATURE_QEMU_NATIVE_FIXTURE").is_none() {
        return;
    }
    for path in [
        "../../scripts/build-native-app-fixture.sh",
        "../../tests/native-app/fixture.S",
        "../../tests/native-app/fixture.ld",
    ] {
        println!("cargo:rerun-if-changed={path}");
    }
    let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("fixture.elf");
    let status = std::process::Command::new("bash")
        .arg("../../scripts/build-native-app-fixture.sh")
        .arg(output)
        .status()
        .expect("run the native ELF fixture builder");
    assert!(status.success(), "build the native ELF fixture");
}
