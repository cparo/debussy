//! The part of an MPEG-4 file Debussy reads and writes itself (ISO/IEC 14496-12): which tracks an
//! untrusted file has, and how much of the decoded audio is the encoder's delay and padding
//! (ADR-0198). Every size is checked against the box around it, and nothing is allocated with a
//! size taken from the file.

use std::io::{Read, Seek, SeekFrom, Write};
use std::ops::Range;

use platform_interfaces::Error;

use super::signature::{Timing, read_at};

/// The most boxes read inside one box.
const MAX_BOXES: usize = 1024;
/// The comment in which iTunes, Apple's encoder and this module say how long the delay is.
const GAPLESS: &[u8] = b"iTunSMPB";

fn broken(what: &str) -> Error {
    Error::Undecodable(format!("a broken MPEG-4 file: {what}"))
}

/// One box: its kind, and where its contents are.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Atom {
    kind: [u8; 4],
    start: u64,
    body: Range<u64>,
}

/// The boxes of the file at `range`, up to and including the first of the kind `last`.
fn boxes(
    file: &mut (impl Read + Seek),
    range: Range<u64>,
    last: Option<&[u8; 4]>,
) -> Result<Vec<Atom>, Error> {
    let mut found = Vec::new();
    let mut at = range.start;
    // Some writers end a list with a few zero bytes.
    while range.end.saturating_sub(at) >= 8 {
        if found.len() == MAX_BOXES {
            return Err(broken("too many boxes"));
        }
        let head = read_at(file, at, 16)?;
        let (Some(size), Some(kind)) = (u32_at(&head, 0), head.get(4..8)) else {
            return Err(broken("it ends early"));
        };
        let room = range.end - at;
        let (header, size) = match size {
            0 => (8, room),
            1 => {
                let wide = u64::from(u32_at(&head, 8).ok_or_else(|| broken("it ends early"))?);
                let low = u64::from(u32_at(&head, 12).ok_or_else(|| broken("it ends early"))?);
                (16, wide << 32 | low)
            }
            size => (8, u64::from(size)),
        };
        if size < header || size > room {
            return Err(broken("a box does not fit"));
        }
        let mut atom = Atom {
            kind: [0; 4],
            start: at,
            body: at + header..at + size,
        };
        atom.kind.copy_from_slice(kind);
        at += size;
        let done = last == Some(&atom.kind);
        found.push(atom);
        if done {
            break;
        }
    }
    Ok(found)
}

/// The big-endian number at `at` in `bytes`.
fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_be_bytes(bytes.try_into().ok()?))
}

/// The first `most` bytes inside `atom`.
fn contents(file: &mut (impl Read + Seek), atom: &Atom, most: u64) -> Result<Vec<u8>, Error> {
    let length = (atom.body.end - atom.body.start).min(most);
    Ok(read_at(file, atom.body.start, length)?)
}

/// The boxes of the kind `kind` directly inside `atom`.
fn inside(file: &mut (impl Read + Seek), atom: &Atom, kind: &[u8; 4]) -> Result<Vec<Atom>, Error> {
    let mut all = boxes(file, atom.body.clone(), None)?;
    all.retain(|a| &a.kind == kind);
    Ok(all)
}

/// The box reached from `atom` by the first box of each kind in `path` in turn.
fn find(
    file: &mut (impl Read + Seek),
    atom: &Atom,
    path: &[&[u8; 4]],
) -> Result<Option<Atom>, Error> {
    let mut at = atom.clone();
    for kind in path {
        match inside(file, &at, kind)?.into_iter().next() {
            Some(next) => at = next,
            None => return Ok(None),
        }
    }
    Ok(Some(at))
}

/// Checks that `file` has one audio track, of AAC, kept in the file itself, and no video, and reads
/// its timing.
///
/// # Errors
///
/// [`Error::Undecodable`] if it does not, or is broken, and [`Error::Io`].
pub(super) fn read(file: &mut (impl Read + Seek)) -> Result<Timing, Error> {
    let end = file.seek(SeekFrom::End(0))?;
    let movie = boxes(file, 0..end, Some(b"moov"))?
        .pop()
        .filter(|a| &a.kind == b"moov")
        .ok_or_else(|| broken("it has no index"))?;
    let mut audio = None;
    for track in inside(file, &movie, b"trak")? {
        // Whatever the track is, nothing in it may send Windows to another file.
        check_references(file, &track)?;
        let handler = find(file, &track, &[b"mdia", b"hdlr"])?
            .ok_or_else(|| broken("a track has no kind"))?;
        match contents(file, &handler, 12)?.get(8..12) {
            Some(b"vide") => {
                return Err(Error::Undecodable("the file has a video track".to_owned()));
            }
            Some(b"soun") if audio.is_none() => audio = Some(track),
            Some(b"soun") => {
                return Err(Error::Undecodable(
                    "the file has several audio tracks".to_owned(),
                ));
            }
            _ => {}
        }
    }
    let track = audio.ok_or_else(|| broken("it has no audio track"))?;
    timing(file, &movie, &track)
}

/// Checks that every data reference of `track` is to the file it is in.
fn check_references(file: &mut (impl Read + Seek), track: &Atom) -> Result<(), Error> {
    let Some(references) = find(file, track, &[b"mdia", b"minf", b"dinf", b"dref"])? else {
        return Ok(());
    };
    for reference in boxes(file, after(&references, 8), None)? {
        // The lowest flag means "in this file", and then there is no address.
        let flags = u32_at(&contents(file, &reference, 4)?, 0);
        if flags.is_none_or(|f| f & 1 == 0) {
            return Err(Error::Undecodable(
                "the file refers to audio in another file".to_owned(),
            ));
        }
    }
    Ok(())
}

/// What is inside `atom` after its first `skip` bytes.
fn after(atom: &Atom, skip: u64) -> Range<u64> {
    (atom.body.start + skip).min(atom.body.end)..atom.body.end
}

/// Checks that `track` is AAC, and reads how long it is and what of it to drop: from the gapless
/// comment, or from the edit list without one.
fn timing(file: &mut (impl Read + Seek), movie: &Atom, track: &Atom) -> Result<Timing, Error> {
    let descriptions = find(file, track, &[b"mdia", b"minf", b"stbl", b"stsd"])?
        .ok_or_else(|| broken("the audio track has no format"))?;
    let formats = boxes(file, after(&descriptions, 8), None)?;
    if formats.len() != 1 || formats.iter().any(|f| &f.kind != b"mp4a") {
        return Err(Error::Undecodable(
            "the audio in the file is not AAC".to_owned(),
        ));
    }
    let header = find(file, track, &[b"mdia", b"mdhd"])?
        .ok_or_else(|| broken("the audio track has no length"))?;
    let (rate, duration) =
        scale(&contents(file, &header, 32)?).ok_or_else(|| broken("the audio track's length"))?;
    if let Some(timing) = gapless(file, movie, rate)? {
        return Ok(timing);
    }
    let whole = Timing {
        rate,
        frames: (duration > 0).then_some(duration),
        ..Timing::default()
    };
    let Some(edits) = find(file, track, &[b"edts", b"elst"])? else {
        return Ok(whole);
    };
    let movie_rate = match inside(file, movie, b"mvhd")?.first() {
        Some(header) => scale(&contents(file, header, 32)?).map(|(rate, _)| rate),
        None => None,
    };
    let edit = only_edit(&contents(file, &edits, 8 + 2 * 20)?);
    Ok(match (edit, movie_rate) {
        (Some((length, skip)), Some(movie_rate)) => Timing {
            rate,
            skip,
            cut: length > 0,
            // The edit's length is in the movie's time scale, which is often coarser.
            frames: Some(length)
                .filter(|&l| l > 0)
                .map(|l| (u128::from(l) * u128::from(rate)).div_ceil(u128::from(movie_rate)))
                .and_then(|l| u64::try_from(l).ok()),
        },
        _ => whole,
    })
}

/// The time scale, in units per second and never 0, and the length of a `mvhd` or `mdhd` box.
fn scale(header: &[u8]) -> Option<(u32, u64)> {
    let (rate, length) = if header.first()? == &1 {
        let length = u64::from(u32_at(header, 24)?) << 32 | u64::from(u32_at(header, 28)?);
        (u32_at(header, 20)?, length)
    } else {
        (u32_at(header, 12)?, u32_at(header, 16)?.into())
    };
    // All ones means that the length is not known.
    let known = length != u64::MAX && length != u64::from(u32::MAX);
    (rate > 0).then_some((rate, if known { length } else { 0 }))
}

/// The length, in the movie's time scale, and the start, in the track's, of an edit list's one
/// edit; `None` if there are several, or it plays nothing.
fn only_edit(list: &[u8]) -> Option<(u64, u64)> {
    if u32_at(list, 4)? != 1 {
        return None;
    }
    let (length, start) = if list.first()? == &1 {
        let wide = |at| Some(u64::from(u32_at(list, at)?) << 32 | u64::from(u32_at(list, at + 4)?));
        (wide(8)?, wide(16)? as i64)
    } else {
        (u32_at(list, 8)?.into(), (u32_at(list, 12)? as i32).into())
    };
    Some((length, u64::try_from(start).ok()?))
}

/// The timing the gapless comment gives, if the file has one that can be read.
fn gapless(
    file: &mut (impl Read + Seek),
    movie: &Atom,
    rate: u32,
) -> Result<Option<Timing>, Error> {
    let Some(meta) = find(file, movie, &[b"udta", b"meta"])? else {
        return Ok(None);
    };
    // A version and flags come before its boxes.
    let Some(list) = boxes(file, after(&meta, 4), None)?
        .into_iter()
        .find(|a| &a.kind == b"ilst")
    else {
        return Ok(None);
    };
    for comment in inside(file, &list, b"----")? {
        let name = match find(file, &comment, &[b"name"])? {
            Some(name) => contents(file, &name, 64)?,
            None => continue,
        };
        if name.get(4..) != Some(GAPLESS) {
            continue;
        }
        let Some(data) = find(file, &comment, &[b"data"])? else {
            continue;
        };
        let text = contents(file, &data, 256)?;
        let fields: Vec<u64> = text
            .get(8..)
            .and_then(|t| std::str::from_utf8(t).ok())
            .unwrap_or_default()
            .split_ascii_whitespace()
            .map_while(|f| u64::from_str_radix(f, 16).ok())
            .collect();
        // Nothing, the delay, the padding and the length.
        if let [_, skip, _, frames, ..] = fields[..]
            && frames > 0
        {
            return Ok(Some(Timing {
                rate,
                skip,
                frames: Some(frames),
                cut: true,
            }));
        }
    }
    Ok(None)
}

/// A box of `kind` around `body`.
fn boxed(kind: &[u8; 4], body: &[&[u8]]) -> Vec<u8> {
    let length = 8 + body.iter().map(|b| b.len()).sum::<usize>();
    let mut out = Vec::with_capacity(length);
    out.extend_from_slice(&(length as u32).to_be_bytes());
    out.extend_from_slice(kind);
    body.iter().for_each(|b| out.extend_from_slice(b));
    out
}

/// Writes in `file`, an MPEG-4 file just made, that its audio is `frames` long after a delay of
/// `delay`, with `padding` after it, as the gapless comment. The file is also marked `M4A `, without
/// which AudioToolbox does not read the comment.
///
/// # Errors
///
/// [`Error::Platform`] if the file is not laid out as Windows writes it: with its index last, and
/// no comments in it. Otherwise [`Error::Io`].
pub(super) fn write_gapless(
    file: &mut (impl Read + Write + Seek),
    delay: u64,
    padding: u64,
    frames: u64,
) -> Result<(), Error> {
    let unexpected = |what: &str| Error::Platform(format!("the new AAC file has {what}"));
    if read_at(file, 4, 4)? != b"ftyp" {
        return Err(unexpected("no type at its start"));
    }
    let end = file.seek(SeekFrom::End(0))?;
    let movie = boxes(file, 0..end, Some(b"moov"))?
        .pop()
        .filter(|a| &a.kind == b"moov" && a.body.end == end)
        .ok_or_else(|| unexpected("no index at its end"))?;
    let mut body = Vec::new();
    for atom in boxes(file, movie.body.clone(), None)? {
        if &atom.kind != b"udta" {
            let length = atom.body.end - atom.start;
            body.extend(read_at(file, atom.start, length)?);
        } else if has_comments(file, &atom)? {
            return Err(unexpected("comments already"));
        }
    }
    let text = format!(
        " 00000000 {delay:08X} {padding:08X} {frames:016X}{}",
        " 00000000".repeat(8)
    );
    let handler = [&[0; 8][..], b"mdirappl", &[0; 9]].concat();
    let comment = boxed(
        b"----",
        &[
            &boxed(b"mean", &[&[0; 4], b"com.apple.iTunes"]),
            &boxed(b"name", &[&[0; 4], GAPLESS]),
            // Type 1 is text.
            &boxed(b"data", &[&[0, 0, 0, 1, 0, 0, 0, 0], text.as_bytes()]),
        ],
    );
    let meta = boxed(
        b"meta",
        &[
            &[0; 4],
            &boxed(b"hdlr", &[&handler]),
            &boxed(b"ilst", &[&comment]),
        ],
    );
    let index = boxed(b"moov", &[&body, &boxed(b"udta", &[&meta])]);
    // Nothing of the old index may be left after the new one.
    if (index.len() as u64) < end - movie.start || u32::try_from(index.len()).is_err() {
        return Err(unexpected("an index of another length"));
    }
    file.seek(SeekFrom::Start(movie.start))?;
    file.write_all(&index)?;
    file.seek(SeekFrom::Start(8))?;
    file.write_all(b"M4A ")?;
    file.flush()?;
    Ok(())
}

/// Whether the user data box `atom` holds any comment. Windows writes an empty list.
fn has_comments(file: &mut (impl Read + Seek), atom: &Atom) -> Result<bool, Error> {
    let Some(meta) = find(file, atom, &[b"meta"])? else {
        return Ok(false);
    };
    let lists = boxes(file, after(&meta, 4), None)?;
    Ok(lists
        .iter()
        .any(|a| &a.kind == b"ilst" && !a.body.is_empty()))
}

#[cfg(test)]
pub(super) mod tests {
    use std::io::Cursor;

    use super::*;

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    /// What to put in a test file.
    #[derive(Clone)]
    pub(in crate::codecs) struct Parts {
        pub(in crate::codecs) handlers: Vec<&'static [u8; 4]>,
        pub(in crate::codecs) codec: &'static [u8; 4],
        pub(in crate::codecs) reference_flags: u8,
        pub(in crate::codecs) duration: u32,
        pub(in crate::codecs) edits: Vec<(u32, i32)>,
    }

    impl Default for Parts {
        /// One AAC track of 5000 frames at 48 kHz.
        fn default() -> Self {
            Parts {
                handlers: vec![b"soun"],
                codec: b"mp4a",
                reference_flags: 1,
                duration: 5000,
                edits: Vec::new(),
            }
        }
    }

    /// A header box's contents: a time scale and a length after two dates.
    fn header(rate: u32, length: u32) -> Vec<u8> {
        [
            [0; 4],
            [0; 4],
            [0; 4],
            rate.to_be_bytes(),
            length.to_be_bytes(),
        ]
        .concat()
    }

    /// An MPEG-4 file with no audio data, and its index last.
    pub(in crate::codecs) fn file(parts: &Parts) -> Vec<u8> {
        let tracks: Vec<u8> = parts
            .handlers
            .iter()
            .flat_map(|handler| {
                let url = boxed(b"url ", &[&[0, 0, 0, parts.reference_flags]]);
                let count = [0, 0, 0, 0, 0, 0, 0, 1];
                let media = boxed(
                    b"mdia",
                    &[
                        &boxed(b"mdhd", &[&header(48_000, parts.duration)]),
                        &boxed(b"hdlr", &[&[0; 8], &handler[..], &[0; 13]]),
                        &boxed(
                            b"minf",
                            &[
                                &boxed(b"dinf", &[&boxed(b"dref", &[&count, &url])]),
                                &boxed(
                                    b"stbl",
                                    &[&boxed(b"stsd", &[&count, &boxed(parts.codec, &[&[0; 28]])])],
                                ),
                            ],
                        ),
                    ],
                );
                let mut list = vec![0, 0, 0, 0, 0, 0, 0, parts.edits.len() as u8];
                for (length, start) in &parts.edits {
                    list.extend(length.to_be_bytes());
                    list.extend(start.to_be_bytes());
                    list.extend([0, 1, 0, 0]);
                }
                let edits = boxed(b"edts", &[&boxed(b"elst", &[&list])]);
                boxed(b"trak", &[&edits, &media])
            })
            .collect();
        [
            boxed(b"ftyp", &[b"M4A \0\0\0\0"]),
            boxed(b"mdat", &[&[0; 100]]),
            boxed(
                b"moov",
                &[
                    &boxed(b"mvhd", &[&header(1000, 104)]),
                    &tracks,
                    // The empty list of comments Windows writes.
                    &boxed(
                        b"udta",
                        &[
                            &boxed(b"meta", &[&[0; 4], &boxed(b"ilst", &[])]),
                            &boxed(b"Xtra", &[]),
                        ],
                    ),
                ],
            ),
        ]
        .concat()
    }

    fn timing(bytes: Vec<u8>) -> Result<Timing, Error> {
        read(&mut Cursor::new(bytes))
    }

    #[test]
    fn test_read_takes_the_tracks_length() -> TestResult {
        let want = Timing {
            rate: 48_000,
            frames: Some(5000),
            ..Timing::default()
        };
        assert_eq!(timing(file(&Parts::default()))?, want);
        // A track that is neither sound nor video, such as chapter names, is no matter.
        let chapters = Parts {
            handlers: vec![b"text", b"soun"],
            ..Parts::default()
        };
        assert_eq!(timing(file(&chapters))?, want);
        Ok(())
    }

    #[test]
    fn test_read_follows_a_single_edit() -> TestResult {
        let edited = |edits: &[(u32, i32)]| {
            timing(file(&Parts {
                edits: edits.to_vec(),
                ..Parts::default()
            }))
        };
        // 100 ms of the movie, from frame 1024 of the track.
        let one = edited(&[(100, 1024)])?;
        assert_eq!((one.skip, one.frames, one.cut), (1024, Some(4800), true));
        // An empty edit, or several, are left alone.
        for edits in [&[(100, -1)][..], &[(50, 0), (50, 2048)]] {
            let whole = edited(edits)?;
            assert_eq!(
                (whole.skip, whole.frames, whole.cut),
                (0, Some(5000), false)
            );
        }
        Ok(())
    }

    #[test]
    fn test_read_refuses_other_contents() {
        let refused = |parts: Parts, why: &str| {
            let result = timing(file(&parts));
            assert!(
                matches!(&result, Err(Error::Undecodable(m)) if m.contains(why)),
                "{result:?}"
            );
        };
        let with = |handlers: &[&'static [u8; 4]]| Parts {
            handlers: handlers.to_vec(),
            ..Parts::default()
        };
        refused(with(&[b"soun", b"vide"]), "video");
        refused(with(&[b"vide"]), "video");
        refused(with(&[b"soun", b"soun"]), "several");
        refused(with(&[b"text"]), "no audio track");
        refused(with(&[]), "no audio track");
        refused(
            Parts {
                codec: b"ac-3",
                ..Parts::default()
            },
            "not AAC",
        );
        // Audio kept in another file, which its address could put on a network.
        refused(
            Parts {
                reference_flags: 0,
                ..Parts::default()
            },
            "another file",
        );
    }

    #[test]
    fn test_read_survives_cuts_and_changed_bytes() {
        let whole = file(&Parts {
            edits: vec![(100, 1024)],
            ..Parts::default()
        });
        for length in 0..whole.len() {
            assert!(timing(whole[..length].to_vec()).is_err(), "cut at {length}");
        }
        // Whatever one byte becomes, reading ends with an answer.
        for at in 0..whole.len() {
            for value in [0, 1, 0x7F, 0x80, 0xFF] {
                let mut changed = whole.clone();
                changed[at] = value;
                let _ = timing(changed);
            }
        }
    }

    #[test]
    fn test_write_gapless_is_read_back() -> TestResult {
        let mut made = file(&Parts {
            edits: vec![(100, 5)],
            ..Parts::default()
        });
        // As Windows marks it.
        made[8..12].copy_from_slice(b"mp42");
        let mut written = Cursor::new(made);
        write_gapless(&mut written, 2112, 100, 2788)?;
        let want = Timing {
            rate: 48_000,
            skip: 2112,
            frames: Some(2788),
            cut: true,
        };
        assert_eq!(read(&mut written)?, want);
        assert_eq!(written.get_ref().get(4..12), Some(&b"ftypM4A "[..]));
        // Only once: a file with comments, or with its index elsewhere, is left as it is.
        let before = written.get_ref().clone();
        assert!(write_gapless(&mut written, 0, 0, 1).is_err());
        assert_eq!(written.get_ref(), &before);
        let mut index_first = Cursor::new([file(&Parts::default()), vec![0; 8]].concat());
        assert!(write_gapless(&mut index_first, 0, 0, 1).is_err());
        Ok(())
    }
}
