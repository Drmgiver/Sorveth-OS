//! Bounded ELF64 process-image preflight for the x86-64 user address space.
//!
//! This parser performs no allocation and copies no image bytes. It validates
//! the complete load plan before a later loader claims frames or edits PTEs.

pub const PAGE_SIZE: u64 = 4096;
pub const MAX_PROGRAM_HEADERS: usize = 64;
pub const MAX_LOAD_SEGMENTS: usize = 8;
pub const MAX_IMAGE_PAGES: u64 = 256;
pub const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;
const USER_MIN: u64 = PAGE_SIZE;
const USER_LIMIT: u64 = 1 << 47;
const ELF_HEADER_SIZE: usize = 64;
const PROGRAM_HEADER_SIZE: usize = 56;
const PT_LOAD: u32 = 1;
const PF_X: u32 = 1;
const PF_W: u32 = 2;
const PF_R: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    TruncatedHeader,
    InvalidMagic,
    UnsupportedClassOrEndian,
    UnsupportedType,
    InvalidLoadBias,
    UnsupportedMachine,
    InvalidHeader,
    TooManyProgramHeaders,
    TruncatedProgramHeaders,
    TooManyLoadSegments,
    InvalidLoadSegment,
    FileRangeOutsideImage,
    AddressOverflow,
    OutsideUserAddressSpace,
    WritableExecutableSegment,
    OverlappingSegments,
    EntryNotExecutable,
    ImageTooLarge,
    NoLoadSegments,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub virtual_address: u64,
    pub file_offset: u64,
    pub file_size: u64,
    pub memory_size: u64,
    pub flags: u32,
    pub page_start: u64,
    pub page_count: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub image_type: u16,
    pub load_bias: u64,
    pub entry: u64,
    pub segments: [Option<Segment>; MAX_LOAD_SEGMENTS],
    pub segment_count: u8,
    pub image_pages: u16,
}

fn read_u16(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes([
        *bytes.get(at)?,
        *bytes.get(at.checked_add(1)?)?,
    ]))
}

fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes([
        *bytes.get(at)?,
        *bytes.get(at.checked_add(1)?)?,
        *bytes.get(at.checked_add(2)?)?,
        *bytes.get(at.checked_add(3)?)?,
    ]))
}

fn read_u64(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes([
        *bytes.get(at)?,
        *bytes.get(at.checked_add(1)?)?,
        *bytes.get(at.checked_add(2)?)?,
        *bytes.get(at.checked_add(3)?)?,
        *bytes.get(at.checked_add(4)?)?,
        *bytes.get(at.checked_add(5)?)?,
        *bytes.get(at.checked_add(6)?)?,
        *bytes.get(at.checked_add(7)?)?,
    ]))
}

fn round_up_page(value: u64) -> Option<u64> {
    value
        .checked_add(PAGE_SIZE - 1)
        .map(|value| value & !(PAGE_SIZE - 1))
}

/// Validate an ELF64 little-endian x86-64 ET_EXEC image.
///
/// The accepted format is intentionally narrow: bounded program-header and
/// load-segment counts, non-overlapping page ranges, no W+X segments, and an
/// entry point inside an executable load segment. The returned layout can be
/// consumed by a frame-backed loader without trusting any ELF offset again.
pub fn parse(bytes: &[u8]) -> Result<Layout, Error> {
    parse_with_load_bias(bytes, 0)
}

/// Validate an ELF image and apply a page-aligned load bias to ET_DYN images.
pub fn parse_with_load_bias(bytes: &[u8], load_bias: u64) -> Result<Layout, Error> {
    if bytes.len() < ELF_HEADER_SIZE {
        return Err(Error::TruncatedHeader);
    }
    if bytes.get(0..4) != Some(&b"\x7fELF"[..]) {
        return Err(Error::InvalidMagic);
    }
    if bytes[4] != 2 || bytes[5] != 1 || bytes[6] != 1 {
        return Err(Error::UnsupportedClassOrEndian);
    }
    let image_type = read_u16(bytes, 16).ok_or(Error::InvalidHeader)?;
    if image_type != 2 && image_type != 3 {
        return Err(Error::UnsupportedType);
    }
    if (image_type == 2 && load_bias != 0)
        || (image_type == 3 && load_bias & (PAGE_SIZE - 1) != 0)
    {
        return Err(Error::InvalidLoadBias);
    }
    if read_u16(bytes, 18) != Some(62) {
        return Err(Error::UnsupportedMachine);
    }
    if read_u32(bytes, 20) != Some(1)
        || read_u16(bytes, 52) != Some(ELF_HEADER_SIZE as u16)
        || read_u16(bytes, 54) != Some(PROGRAM_HEADER_SIZE as u16)
    {
        return Err(Error::InvalidHeader);
    }
    if bytes.len() > MAX_FILE_BYTES {
        return Err(Error::ImageTooLarge);
    }

    let raw_entry = read_u64(bytes, 24).ok_or(Error::TruncatedHeader)?;
    let entry = raw_entry.checked_add(load_bias).ok_or(Error::AddressOverflow)?;
    let program_offset = read_u64(bytes, 32).ok_or(Error::TruncatedHeader)?;
    let program_count = read_u16(bytes, 56).ok_or(Error::TruncatedHeader)? as usize;
    if program_count == 0 || program_count > MAX_PROGRAM_HEADERS {
        return Err(Error::TooManyProgramHeaders);
    }
    let phoff = usize::try_from(program_offset).map_err(|_| Error::TruncatedProgramHeaders)?;
    let table_size = program_count
        .checked_mul(PROGRAM_HEADER_SIZE)
        .ok_or(Error::TruncatedProgramHeaders)?;
    let table_end = phoff
        .checked_add(table_size)
        .ok_or(Error::TruncatedProgramHeaders)?;
    if phoff < ELF_HEADER_SIZE || table_end > bytes.len() {
        return Err(Error::TruncatedProgramHeaders);
    }

    let mut layout = Layout {
        image_type,
        load_bias,
        entry,
        segments: [None; MAX_LOAD_SEGMENTS],
        segment_count: 0,
        image_pages: 0,
    };
    let mut executable_entry = false;
    for index in 0..program_count {
        let at = phoff + index * PROGRAM_HEADER_SIZE;
        if read_u32(bytes, at) != Some(PT_LOAD) {
            continue;
        }
        if layout.segment_count as usize == MAX_LOAD_SEGMENTS {
            return Err(Error::TooManyLoadSegments);
        }

        let flags = read_u32(bytes, at + 4).ok_or(Error::TruncatedProgramHeaders)?;
        let file_offset = read_u64(bytes, at + 8).ok_or(Error::TruncatedProgramHeaders)?;
        let raw_virtual_address =
            read_u64(bytes, at + 16).ok_or(Error::TruncatedProgramHeaders)?;
        let virtual_address = raw_virtual_address
            .checked_add(load_bias)
            .ok_or(Error::AddressOverflow)?;
        let file_size = read_u64(bytes, at + 32).ok_or(Error::TruncatedProgramHeaders)?;
        let memory_size = read_u64(bytes, at + 40).ok_or(Error::TruncatedProgramHeaders)?;
        let alignment = read_u64(bytes, at + 48).ok_or(Error::TruncatedProgramHeaders)?;

        if flags & !(PF_R | PF_W | PF_X) != 0
            || memory_size == 0
            || file_size > memory_size
            || (flags & (PF_W | PF_X)) == (PF_W | PF_X)
        {
            return Err(if (flags & (PF_W | PF_X)) == (PF_W | PF_X) {
                Error::WritableExecutableSegment
            } else {
                Error::InvalidLoadSegment
            });
        }
        if alignment > 1
            && (!alignment.is_power_of_two()
                || raw_virtual_address % alignment != file_offset % alignment)
        {
            return Err(Error::InvalidLoadSegment);
        }
        if raw_virtual_address % PAGE_SIZE != file_offset % PAGE_SIZE {
            return Err(Error::InvalidLoadSegment);
        }
        let file_end = file_offset
            .checked_add(file_size)
            .ok_or(Error::FileRangeOutsideImage)?;
        if file_end > bytes.len() as u64 {
            return Err(Error::FileRangeOutsideImage);
        }
        let memory_end = virtual_address
            .checked_add(memory_size)
            .ok_or(Error::AddressOverflow)?;
        if virtual_address < USER_MIN || memory_end > USER_LIMIT || memory_end <= virtual_address {
            return Err(Error::OutsideUserAddressSpace);
        }
        let page_start = virtual_address & !(PAGE_SIZE - 1);
        let page_end = round_up_page(memory_end).ok_or(Error::AddressOverflow)?;
        let page_count = (page_end - page_start) / PAGE_SIZE;
        if page_count == 0 || page_count > u16::MAX as u64 {
            return Err(Error::ImageTooLarge);
        }
        let segment = Segment {
            virtual_address,
            file_offset,
            file_size,
            memory_size,
            flags,
            page_start,
            page_count: page_count as u16,
        };

        for previous in layout.segments.iter().flatten() {
            let previous_end = previous
                .page_start
                .checked_add(previous.page_count as u64 * PAGE_SIZE)
                .ok_or(Error::AddressOverflow)?;
            if page_start < previous_end && previous.page_start < page_end {
                return Err(Error::OverlappingSegments);
            }
        }
        layout.image_pages = layout
            .image_pages
            .checked_add(page_count as u16)
            .ok_or(Error::ImageTooLarge)?;
        if layout.image_pages as u64 > MAX_IMAGE_PAGES {
            return Err(Error::ImageTooLarge);
        }
        if flags & PF_X != 0 && entry >= virtual_address && entry < memory_end {
            executable_entry = true;
        }

        let slot = layout.segment_count as usize;
        layout.segments[slot] = Some(segment);
        layout.segment_count += 1;
    }
    if layout.segment_count == 0 {
        return Err(Error::NoLoadSegments);
    }
    if !executable_entry {
        return Err(Error::EntryNotExecutable);
    }
    Ok(layout)
}

/// Populate one validated segment buffer, zero-filling its memory tail.
///
/// The caller supplies exactly the segment's declared memory size. The byte
/// range is checked again so a stale or forged descriptor cannot index the
/// image outside its file contents.
pub fn materialize_segment(
    image: &[u8],
    segment: Segment,
    destination: &mut [u8],
) -> Result<(), Error> {
    if destination.len() as u64 != segment.memory_size || segment.file_size > segment.memory_size {
        return Err(Error::InvalidLoadSegment);
    }
    let file_end = segment
        .file_offset
        .checked_add(segment.file_size)
        .ok_or(Error::FileRangeOutsideImage)?;
    if file_end > image.len() as u64 {
        return Err(Error::FileRangeOutsideImage);
    }
    let start = usize::try_from(segment.file_offset).map_err(|_| Error::FileRangeOutsideImage)?;
    let file_size = usize::try_from(segment.file_size).map_err(|_| Error::FileRangeOutsideImage)?;
    destination.fill(0);
    destination[..file_size].copy_from_slice(&image[start..start + file_size]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_u16(bytes: &mut [u8], at: usize, value: u16) {
        bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u32(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u64(bytes: &mut [u8], at: usize, value: u64) {
        bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
    }

    fn test_image() -> [u8; 4100] {
        let mut bytes = [0u8; 4100];
        bytes[0..4].copy_from_slice(b"\x7fELF");
        bytes[4] = 2;
        bytes[5] = 1;
        bytes[6] = 1;
        put_u16(&mut bytes, 16, 2);
        put_u16(&mut bytes, 18, 62);
        put_u32(&mut bytes, 20, 1);
        put_u64(&mut bytes, 24, 0x400000);
        put_u64(&mut bytes, 32, ELF_HEADER_SIZE as u64);
        put_u16(&mut bytes, 52, ELF_HEADER_SIZE as u16);
        put_u16(&mut bytes, 54, PROGRAM_HEADER_SIZE as u16);
        put_u16(&mut bytes, 56, 1);
        put_u32(&mut bytes, 64, PT_LOAD);
        put_u32(&mut bytes, 68, PF_R | PF_X);
        put_u64(&mut bytes, 72, 4096);
        put_u64(&mut bytes, 80, 0x400000);
        put_u64(&mut bytes, 96, 4);
        put_u64(&mut bytes, 104, 4096);
        put_u64(&mut bytes, 112, PAGE_SIZE);
        bytes[4096..4100].copy_from_slice(&[0x90, 0x90, 0xeb, 0xfe]);
        bytes
    }

    #[test]
    fn accepts_bounded_executable_segment_and_reports_page_plan() {
        let bytes = test_image();
        let layout = parse(&bytes).unwrap();
        assert_eq!(layout.image_type, 2);
        assert_eq!(layout.load_bias, 0);
        assert_eq!(layout.entry, 0x400000);
        assert_eq!(layout.segment_count, 1);
        assert_eq!(layout.image_pages, 1);
        let segment = layout.segments[0].unwrap();
        assert_eq!(segment.page_start, 0x400000);
        assert_eq!(segment.page_count, 1);
        assert_eq!(segment.file_size, 4);
        assert_eq!(segment.memory_size, PAGE_SIZE);
        assert_eq!(segment.flags, PF_R | PF_X);
        let mut memory = [0xa5; 4096];
        materialize_segment(&bytes, segment, &mut memory).unwrap();
        assert_eq!(&memory[..4], &[0x90, 0x90, 0xeb, 0xfe]);
        assert!(memory[4..].iter().all(|byte| *byte == 0));
    }

    #[test]
    fn relocates_pie_segments_with_a_page_aligned_bias() {
        let mut bytes = test_image();
        put_u16(&mut bytes, 16, 3);
        put_u64(&mut bytes, 24, 0);
        put_u64(&mut bytes, 80, 0);
        let bias = 0x40000000;
        let layout = parse_with_load_bias(&bytes, bias).unwrap();
        assert_eq!(layout.image_type, 3);
        assert_eq!(layout.load_bias, bias);
        assert_eq!(layout.entry, bias);
        assert_eq!(layout.segments[0].unwrap().virtual_address, bias);
        assert_eq!(layout.segments[0].unwrap().page_start, bias);
    }

    #[test]
    fn rejects_unaligned_pie_bias_and_bias_on_fixed_image() {
        let mut pie = test_image();
        put_u16(&mut pie, 16, 3);
        assert_eq!(
            parse_with_load_bias(&pie, 1),
            Err(Error::InvalidLoadBias)
        );
        assert_eq!(
            parse_with_load_bias(&test_image(), PAGE_SIZE),
            Err(Error::InvalidLoadBias)
        );
    }

    #[test]
    fn rejects_writable_executable_segments() {
        let mut bytes = test_image();
        put_u32(&mut bytes, 68, PF_R | PF_W | PF_X);
        assert_eq!(parse(&bytes), Err(Error::WritableExecutableSegment));
    }

    #[test]
    fn rejects_truncated_file_payload() {
        let mut bytes = test_image();
        put_u64(&mut bytes, 96, 16);
        assert_eq!(parse(&bytes), Err(Error::FileRangeOutsideImage));
    }

    #[test]
    fn rejects_non_executable_entry_point() {
        let mut bytes = test_image();
        put_u64(&mut bytes, 24, 0x500000);
        assert_eq!(parse(&bytes), Err(Error::EntryNotExecutable));
    }
}
