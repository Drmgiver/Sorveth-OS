// SPDX-License-Identifier: GPL-3.0-only

fn main() {
    for (feature, name) in [
        ("CARGO_FEATURE_QEMU_NATIVE_FIXTURE", "fixture"),
        ("CARGO_FEATURE_QEMU_SPACE", "space-board"),
        ("CARGO_FEATURE_QEMU_NOTE_EDITOR", "space-note"),
    ] {
        println!("cargo:rerun-if-env-changed={feature}");
        if std::env::var_os(feature).is_none() {
            continue;
        }
        let source = format!("tests/native-app/{name}.S");
        for path in [
            "../../scripts/build-native-app-fixture.sh",
            "../../tests/native-app/fixture.ld",
        ] {
            println!("cargo:rerun-if-changed={path}");
        }
        println!("cargo:rerun-if-changed=../../{source}");
        let output = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap())
            .join(format!("{name}.elf"));
        let status = std::process::Command::new("bash")
            .arg("../../scripts/build-native-app-fixture.sh")
            .arg(output)
            .arg(source)
            .status()
            .expect("run the native ELF app builder");
        assert!(status.success(), "build the native ELF app");
    }
}
