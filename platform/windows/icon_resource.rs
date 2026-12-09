//! Serialize the official ICO as a Win32 .res understood by the MSVC linker.
//! Keep the small, SDK-independent conversion here rather than requiring rc.exe
//! on PATH in every environment that can build the native Windows binary.

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const LANG_NEUTRAL: u16 = 0;
const APP_ICON_ID: u16 = 1; // GPUI's Windows backend loads numeric icon 1.

fn word(buf: &mut Vec<u8>, value: u16) {
    buf.extend(value.to_le_bytes());
}

fn dword(buf: &mut Vec<u8>, value: u32) {
    buf.extend(value.to_le_bytes());
}

fn record(buf: &mut Vec<u8>, kind: u16, id: u16, flags: u16, data: &[u8]) {
    dword(buf, u32::try_from(data.len()).expect("resource size fits DWORD"));
    dword(buf, 32); // header size for two ordinal identifiers
    word(buf, 0xffff);
    word(buf, kind);
    word(buf, 0xffff);
    word(buf, id);
    dword(buf, 0); // data version
    word(buf, flags);
    word(buf, LANG_NEUTRAL);
    dword(buf, 0); // version
    dword(buf, 0); // characteristics
    buf.extend(data);
    buf.resize(buf.len().next_multiple_of(4), 0);
}

pub fn compile(ico: &[u8]) -> Option<Vec<u8>> {
    let header = ico.get(..6)?;
    if header[..4] != [0, 0, 1, 0] {
        return None;
    }
    let count = u16::from_le_bytes(header[4..6].try_into().ok()?);
    if count == 0 {
        return None;
    }
    let dir_end = 6 + usize::from(count) * 16;
    let directory = ico.get(6..dir_end)?;
    let mut group = header.to_vec();
    let mut resource = Vec::new();
    record(&mut resource, 0, 0, 0, &[]); // required leading null record

    for (index, entry) in directory.chunks_exact(16).enumerate() {
        let image_id = u16::try_from(index + 1).ok()?;
        let size = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
        if size == 0 || offset < dir_end {
            return None;
        }
        let image = ico.get(offset..offset.checked_add(size)?)?;
        record(&mut resource, RT_ICON, image_id, 0x1010, image);
        group.extend(&entry[..12]);
        word(&mut group, image_id); // group indexes images by ID, not file offset
    }

    record(&mut resource, RT_GROUP_ICON, APP_ICON_ID, 0x1030, &group);
    Some(resource)
}
