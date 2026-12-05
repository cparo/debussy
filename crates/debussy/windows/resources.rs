//! Writes a compiled Windows resource file (`.res`) holding a program's icon and version details,
//! for the linker to put into the program (ADR-0219). `build.rs` uses it, and so does
//! `tests/windows_exe.rs`, which is where the tests below run.
//!
//! Every number in these formats is little-endian, and every structure in a `.res` file starts at a
//! multiple of 4 bytes.

use std::fmt;

/// The resource type of one image of an icon (`RT_ICON`).
const ICON: u16 = 3;
/// The resource type of an icon, which names its images (`RT_GROUP_ICON`).
const GROUP_ICON: u16 = 14;
/// The resource type of version details (`RT_VERSION`).
const VERSION: u16 = 16;
/// U.S. English.
const LANGUAGE: u16 = 0x0409;
/// UTF-16, as a code page.
const UNICODE: u16 = 1200;

/// Why a resource file could not be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(&'static str);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Error {}

/// What a program says about itself under Properties, Details.
#[derive(Debug, Clone, Copy)]
pub struct Details<'a> {
    /// The version, as `major.minor.patch`.
    pub version: &'a str,
    /// The program's name.
    pub product: &'a str,
    /// Its file name.
    pub file: &'a str,
    /// The copyright line.
    pub copyright: &'a str,
}

/// A resource file with the icon in `ico`, an `.ico` file's contents, and `details`.
///
/// # Errors
///
/// If `ico` is not an icon file, the version is not three numbers below 65536, or a text is too long.
pub fn resource_file(ico: &[u8], details: &Details<'_>) -> Result<Vec<u8>, Error> {
    // An empty resource first, which marks the file as one of 32-bit resources.
    let mut out = Vec::new();
    resource(&mut out, 0, 0, 0, 0, &[])?;
    let (group, images) = icon(ico)?;
    for (id, image) in (1u16..).zip(images) {
        resource(&mut out, ICON, id, 0x1010, LANGUAGE, image)?;
    }
    resource(&mut out, GROUP_ICON, 1, 0x1030, LANGUAGE, &group)?;
    let version = version_info(details)?;
    resource(&mut out, VERSION, 1, 0x0030, LANGUAGE, &version)?;
    Ok(out)
}

/// Adds zeros up to the next multiple of 4 bytes.
fn align(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(4), 0);
}

/// Adds one resource: its header, then `data`. `kind` and `id` are numbers, not names.
fn resource(
    out: &mut Vec<u8>,
    kind: u16,
    id: u16,
    memory_flags: u16,
    language: u16,
    data: &[u8],
) -> Result<(), Error> {
    let size = u32::try_from(data.len()).map_err(|_| Error("a resource is too large"))?;
    out.extend(size.to_le_bytes());
    out.extend(32u32.to_le_bytes()); // the size of this header
    for number in [kind, id] {
        out.extend(0xFFFFu16.to_le_bytes()); // a number follows, not a name
        out.extend(number.to_le_bytes());
    }
    out.extend(0u32.to_le_bytes()); // data version
    out.extend(memory_flags.to_le_bytes());
    out.extend(language.to_le_bytes());
    out.extend(0u32.to_le_bytes()); // version
    out.extend(0u32.to_le_bytes()); // characteristics
    out.extend(data);
    align(out);
    Ok(())
}

/// The `N` bytes of `data` at `at`.
fn bytes<const N: usize>(data: &[u8], at: usize) -> Result<[u8; N], Error> {
    data.get(at..)
        .and_then(|rest| rest.first_chunk())
        .copied()
        .ok_or(Error("the icon file is cut short"))
}

/// The group resource for an `.ico` file, and the images it names as 1, 2 and so on.
///
/// The file's directory and the group's are the same but for the end of each entry: the file gives
/// the image's place in it (4 bytes), and the group the image's resource id (2 bytes).
fn icon(ico: &[u8]) -> Result<(Vec<u8>, Vec<&[u8]>), Error> {
    let header: [u8; 6] = bytes(ico, 0)?;
    let count = u16::from_le_bytes(bytes(ico, 4)?);
    if header[..4] != [0, 0, 1, 0] || count == 0 {
        return Err(Error("this is not an icon file"));
    }
    let mut group = header.to_vec();
    let mut images = Vec::new();
    for n in 0..count {
        let entry = 6 + 16 * usize::from(n);
        group.extend(bytes::<12>(ico, entry)?);
        group.extend((n + 1).to_le_bytes());
        let size = u32::from_le_bytes(bytes(ico, entry + 8)?) as usize;
        let start = u32::from_le_bytes(bytes(ico, entry + 12)?) as usize;
        let image = start
            .checked_add(size)
            .and_then(|end| ico.get(start..end))
            .ok_or(Error("the icon file is cut short"))?;
        images.push(image);
    }
    Ok((group, images))
}

/// The `VS_VERSIONINFO` structure.
fn version_info(details: &Details<'_>) -> Result<Vec<u8>, Error> {
    let mut numbers = details.version.split('.').map(str::parse::<u16>);
    let (Some(Ok(major)), Some(Ok(minor)), Some(Ok(patch)), None) = (
        numbers.next(),
        numbers.next(),
        numbers.next(),
        numbers.next(),
    ) else {
        return Err(Error("the version is not three numbers below 65536"));
    };
    let high = u32::from(major) << 16 | u32::from(minor);
    let low = u32::from(patch) << 16;
    let fixed: Vec<u8> = [
        0xFEEF_04BD, // signature
        0x0001_0000, // version of this structure
        high,        // file version
        low,
        high, // product version
        low,
        0x3F,        // which flags below are valid: all
        0,           // flags
        0x0004_0004, // for Windows NT, 32-bit API
        1,           // an application
        0,           // no subtype
        0,           // no date
        0,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect();

    let strings = [
        ("FileDescription", details.product),
        ("FileVersion", details.version),
        ("InternalName", details.product),
        ("LegalCopyright", details.copyright),
        ("OriginalFilename", details.file),
        ("ProductName", details.product),
        ("ProductVersion", details.version),
    ]
    .into_iter()
    .map(|(name, text)| {
        let value = utf16(text);
        // The only value counted in characters.
        node(name, 1, value.len() / 2, &value, &[])
    })
    .collect::<Result<Vec<_>, _>>()?;
    let table = format!("{LANGUAGE:04x}{UNICODE:04x}");
    let table = node(&table, 1, 0, &[], &strings)?;
    let strings = node("StringFileInfo", 1, 0, &[], &[table])?;

    let translation: Vec<u8> = [LANGUAGE, UNICODE]
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect();
    let translation = node("Translation", 0, translation.len(), &translation, &[])?;
    let variables = node("VarFileInfo", 1, 0, &[], &[translation])?;

    let children = [strings, variables];
    node("VS_VERSION_INFO", 0, fixed.len(), &fixed, &children)
}

/// `text` in UTF-16, with a zero at its end.
fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// One structure of the version details: its length, its value's length, whether that value is text
/// (1) or not (0), its name, its value and its children, the last two each starting at a multiple of
/// 4 bytes. The length leaves out any zeros after the structure.
fn node(
    name: &str,
    text: u16,
    value_length: usize,
    value: &[u8],
    children: &[Vec<u8>],
) -> Result<Vec<u8>, Error> {
    const TOO_LONG: Error = Error("the version details are too long");
    let mut out = vec![0, 0]; // the length, once it is known
    let value_length = u16::try_from(value_length).map_err(|_| TOO_LONG)?;
    out.extend(value_length.to_le_bytes());
    out.extend(text.to_le_bytes());
    out.extend(utf16(name));
    for part in std::iter::once(value).chain(children.iter().map(Vec::as_slice)) {
        if !part.is_empty() {
            align(&mut out);
            out.extend(part);
        }
    }
    let length = u16::try_from(out.len()).map_err(|_| TOO_LONG)?;
    out[..2].copy_from_slice(&length.to_le_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error as StdError;

    type Test = Result<(), Box<dyn StdError>>;

    const DETAILS: Details<'static> = Details {
        version: "1.22.333",
        product: "Débussy",
        file: "debussy.exe",
        copyright: "Copyright",
    };

    fn word(data: &[u8], at: usize) -> Result<u16, Error> {
        Ok(u16::from_le_bytes(bytes(data, at)?))
    }

    fn long(data: &[u8], at: usize) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(bytes(data, at)?))
    }

    /// Two images, of 5 and 8 bytes, the second first in the file.
    fn small_icon() -> Vec<u8> {
        let mut ico = vec![0, 0, 1, 0, 2, 0];
        ico.extend([16, 16, 0, 0, 1, 0, 32, 0, 5, 0, 0, 0, 46, 0, 0, 0]);
        ico.extend([0, 0, 0, 0, 1, 0, 32, 0, 8, 0, 0, 0, 38, 0, 0, 0]);
        ico.extend(b"LARGE256small");
        ico
    }

    /// A resource as read back: type, id, memory flags, language and data.
    type Resource = (u16, u16, u16, u16, Vec<u8>);

    fn read_resources(mut file: &[u8]) -> Result<Vec<Resource>, Box<dyn StdError>> {
        let mut found = Vec::new();
        while !file.is_empty() {
            let size = long(file, 0)? as usize;
            assert_eq!(long(file, 4)?, 32);
            assert_eq!((word(file, 8)?, word(file, 12)?), (0xFFFF, 0xFFFF));
            assert_eq!(
                (long(file, 16)?, long(file, 24)?, long(file, 28)?),
                (0, 0, 0)
            );
            found.push((
                word(file, 10)?,
                word(file, 14)?,
                word(file, 20)?,
                word(file, 22)?,
                file.get(32..32 + size).ok_or("cut short")?.to_vec(),
            ));
            let end = (32 + size).next_multiple_of(4);
            assert!(file[32 + size..end].iter().all(|&b| b == 0));
            file = &file[end..];
        }
        Ok(found)
    }

    #[test]
    fn test_resource_file_has_the_marker_the_images_the_group_and_the_version() -> Test {
        let file = resource_file(&small_icon(), &DETAILS)?;
        // What every 32-bit resource file starts with.
        let mut marker = [0u8; 32];
        marker[4] = 0x20;
        marker[8..10].fill(0xFF);
        marker[12..14].fill(0xFF);
        assert_eq!(file[..32], marker);

        let found = read_resources(&file)?;
        let summary: Vec<_> = found.iter().map(|r| (r.0, r.1, r.2, r.3)).collect();
        assert_eq!(
            summary,
            [
                (0, 0, 0, 0),
                (3, 1, 0x1010, 0x0409),
                (3, 2, 0x1010, 0x0409),
                (14, 1, 0x1030, 0x0409),
                (16, 1, 0x0030, 0x0409),
            ]
        );
        assert_eq!(found[1].4, b"small");
        assert_eq!(found[2].4, b"LARGE256");
        let mut group = vec![0, 0, 1, 0, 2, 0];
        group.extend([16, 16, 0, 0, 1, 0, 32, 0, 5, 0, 0, 0, 1, 0]);
        group.extend([0, 0, 0, 0, 1, 0, 32, 0, 8, 0, 0, 0, 2, 0]);
        assert_eq!(found[3].4, group);
        assert_eq!(found[4].4, version_info(&DETAILS)?);
        Ok(())
    }

    /// A version structure as read back: its name, whether its value is text, its value and its
    /// children.
    struct Node {
        name: String,
        text: u16,
        value: Vec<u8>,
        children: Vec<Node>,
    }

    fn text(data: &[u8]) -> String {
        let units: Vec<u16> = data
            .as_chunks()
            .0
            .iter()
            .map(|&b| u16::from_le_bytes(b))
            .take_while(|&u| u != 0)
            .collect();
        String::from_utf16_lossy(&units)
    }

    /// Reads the structure that fills `data`, checking what its lengths and places must be.
    fn read_node(data: &[u8]) -> Result<Node, Box<dyn StdError>> {
        assert_eq!(usize::from(word(data, 0)?), data.len());
        let text_value = word(data, 4)?;
        let name = text(&data[6..]);
        let mut at = (6 + 2 * (name.encode_utf16().count() + 1)).next_multiple_of(4);
        let mut length = usize::from(word(data, 2)?);
        if text_value == 1 {
            length *= 2;
        }
        let value = data.get(at..at + length).unwrap_or_default().to_vec();
        assert_eq!(value.len(), length, "{name}");
        at += length;
        let mut children = Vec::new();
        while at < data.len() {
            at = at.next_multiple_of(4);
            let length = usize::from(word(data, at)?);
            children.push(read_node(data.get(at..at + length).ok_or("cut short")?)?);
            at += length;
        }
        Ok(Node {
            name,
            text: text_value,
            value,
            children,
        })
    }

    #[test]
    fn test_version_info_reads_back() -> Test {
        let root = read_node(&version_info(&DETAILS)?)?;
        assert_eq!((root.name.as_str(), root.text), ("VS_VERSION_INFO", 0));
        assert_eq!(root.value.len(), 52);
        assert_eq!(long(&root.value, 0)?, 0xFEEF_04BD);
        for at in [8, 16] {
            assert_eq!(long(&root.value, at)?, 1 << 16 | 22);
            assert_eq!(long(&root.value, at + 4)?, 333 << 16);
        }
        let [strings, variables] = &root.children[..] else {
            return Err("not two children".into());
        };
        assert_eq!(strings.name, "StringFileInfo");
        assert_eq!(variables.name, "VarFileInfo");
        let [translation] = &variables.children[..] else {
            return Err("not one translation".into());
        };
        assert_eq!(
            (translation.name.as_str(), translation.text),
            ("Translation", 0)
        );
        assert_eq!(translation.value, [0x09, 0x04, 0xB0, 0x04]);
        let [table] = &strings.children[..] else {
            return Err("not one table".into());
        };
        // The same language and code page as the translation, or Windows finds no text.
        assert_eq!(table.name, "040904b0");
        let found: Vec<_> = table
            .children
            .iter()
            .map(|c| (c.name.as_str(), text(&c.value)))
            .collect();
        assert!(table.children.iter().all(|c| c.text == 1));
        assert!(found.contains(&("ProductName", "Débussy".into())));
        assert!(found.contains(&("FileVersion", "1.22.333".into())));
        assert!(found.contains(&("OriginalFilename", "debussy.exe".into())));
        assert_eq!(found.len(), 7);
        Ok(())
    }

    #[test]
    fn test_resource_file_refuses_what_it_cannot_write() {
        let ico = small_icon();
        let cut = &ico[..ico.len() - 1];
        for bad in [&b""[..], b"\0\0\x02\0\x01\0", b"\0\0\x01\0\0\0", cut] {
            assert!(resource_file(bad, &DETAILS).is_err(), "{bad:?}");
        }
        let mut far = ico.clone();
        far[18..22].fill(0xFF); // the first image's place
        assert!(resource_file(&far, &DETAILS).is_err());
        for version in ["1.2", "1.2.3.4", "1.2.x", "1.2.70000", ""] {
            let details = Details { version, ..DETAILS };
            assert!(resource_file(&ico, &details).is_err(), "{version:?}");
        }
        let copyright = &"x".repeat(40_000);
        let details = Details {
            copyright,
            ..DETAILS
        };
        assert!(resource_file(&ico, &details).is_err());
    }

    #[test]
    fn test_the_icon_has_every_size_windows_shows() -> Test {
        let ico = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/windows/debussy.ico"))?;
        let (group, images) = icon(&ico)?;
        let sizes: Vec<u8> = group[6..].chunks(14).map(|entry| entry[0]).collect();
        assert_eq!(sizes, [16, 20, 24, 32, 40, 48, 64, 0]); // 0 is 256
        let (large, small) = images.split_last().ok_or("no images")?;
        assert!(large.starts_with(b"\x89PNG"));
        for (image, size) in small.iter().zip(sizes) {
            // A bitmap header, with the height of the colours and the mask together.
            assert_eq!((long(image, 0)?, word(image, 14)?), (40, 32));
            assert_eq!(long(image, 4)?, u32::from(size));
            assert_eq!(long(image, 8)?, 2 * u32::from(size));
        }
        Ok(())
    }
}
