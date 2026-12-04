//! Exercise the kernel loader's preflight with bytes produced by binutils.

#[path = "../../crates/sorveth-core/src/process_image.rs"]
mod process_image;

#[test]
fn independently_linked_native_application_preflights() {
    let path = std::env::var_os("SORVETH_APP_FIXTURE").expect("build the fixture first");
    let image = std::fs::read(path).unwrap();
    let layout = process_image::parse_with_load_bias(&image, 0x40_0000).unwrap();
    assert_eq!(layout.image_type, 3);
    assert_eq!(layout.load_bias, 0x40_0000);
    assert_eq!(layout.entry, 0x40_0000);
    assert_eq!(layout.segment_count, 2);
    assert_eq!(layout.image_pages, 2);

    let text = layout.segments[0].unwrap();
    assert_eq!(text.flags, 5);
    assert_eq!(text.virtual_address, layout.entry);
    assert_eq!(text.page_count, 1);
    let mut instructions = vec![0; text.memory_size as usize];
    process_image::materialize_segment(&image, text, &mut instructions).unwrap();
    assert_eq!(&instructions[..2], &[0x8b, 0x05]); // RIP-relative load
    assert!(instructions.windows(2).any(|pair| pair == [0xf3, 0x90]));

    let data = layout.segments[1].unwrap();
    assert_eq!(data.flags, 6);
    assert_eq!(data.virtual_address, 0x40_1000);
    assert_eq!(data.page_count, 1);
    assert_eq!(data.file_size, 4);
    assert_eq!(data.memory_size, 36);
    let mut memory = vec![0xa5; data.memory_size as usize];
    process_image::materialize_segment(&image, data, &mut memory).unwrap();
    assert_eq!(&memory[..4], &0x534f_5256u32.to_le_bytes());
    assert!(memory[4..].iter().all(|byte| *byte == 0));
}
