// Derived from https://github.com/bojand/infer to remove all unneeded features and improve performance
//
// MIT License
//
// Copyright (c) 2019 Bojan

use core::convert::TryInto;

type InferenceBuffer<'a> = &'a [u8; 64];

pub fn is_mp3(len: usize, buf: InferenceBuffer) -> bool {
    if len >= 3 && &buf[0..3] == b"ID3" {
        return true;
    }

    // MPEG-1 (0xFB/0xFA) and MPEG-2 (0xF3/0xF2) Layer III frame headers, with
    // or without CRC, rejecting forbidden bitrate (0xF) and reserved
    // sample-rate (0x3) indices.
    len >= 4
        && buf[0] == 0xFF
        && matches!(buf[1], 0xFB | 0xFA | 0xF3 | 0xF2)
        && (buf[2] & 0xF0) != 0xF0
        && (buf[2] & 0x0C) != 0x0C
}

pub fn is_m4a(_len: usize, buf: InferenceBuffer) -> bool {
    (buf[4] == 0x66
        && buf[5] == 0x74
        && buf[6] == 0x79
        && buf[7] == 0x70
        && buf[8] == 0x4D
        && buf[9] == 0x34
        && buf[10] == 0x41)
        || (buf[0] == 0x4D && buf[1] == 0x34 && buf[2] == 0x41 && buf[3] == 0x20)
}

pub fn is_ogg(_len: usize, buf: InferenceBuffer) -> bool {
    buf[0] == 0x4F && buf[1] == 0x67 && buf[2] == 0x67 && buf[3] == 0x53
}

pub fn is_flac(_len: usize, buf: InferenceBuffer) -> bool {
    buf.len() > 3 && buf[0] == 0x66 && buf[1] == 0x4C && buf[2] == 0x61 && buf[3] == 0x43
}

pub fn is_wav(_len: usize, buf: InferenceBuffer) -> bool {
    buf[0] == 0x52
        && buf[1] == 0x49
        && buf[2] == 0x46
        && buf[3] == 0x46
        && buf[8] == 0x57
        && buf[9] == 0x41
        && buf[10] == 0x56
        && buf[11] == 0x45
}

pub fn is_aac(_len: usize, buf: InferenceBuffer) -> bool {
    buf[0] == 0xFF && (buf[1] == 0xF1 || buf[1] == 0xF9)
}

pub fn is_jpeg(_len: usize, buf: InferenceBuffer) -> bool {
    buf[0] == 0xFF && buf[1] == 0xD8 && buf[2] == 0xFF
}

pub fn is_jpeg2000(_len: usize, buf: InferenceBuffer) -> bool {
    buf[0] == 0x0
        && buf[1] == 0x0
        && buf[2] == 0x0
        && buf[3] == 0xC
        && buf[4] == 0x6A
        && buf[5] == 0x50
        && buf[6] == 0x20
        && buf[7] == 0x20
        && buf[8] == 0xD
        && buf[9] == 0xA
        && buf[10] == 0x87
        && buf[11] == 0xA
        && buf[12] == 0x0
}

pub fn is_png(_len: usize, buf: InferenceBuffer) -> bool {
    buf[0] == 0x89 && buf[1] == 0x50 && buf[2] == 0x4E && buf[3] == 0x47
}

pub fn is_gif(_len: usize, buf: InferenceBuffer) -> bool {
    buf[0] == 0x47 && buf[1] == 0x49 && buf[2] == 0x46
}

pub fn is_webp(_len: usize, buf: InferenceBuffer) -> bool {
    buf[8] == 0x57 && buf[9] == 0x45 && buf[10] == 0x42 && buf[11] == 0x50
}

pub fn is_bmp(_len: usize, buf: InferenceBuffer) -> bool {
    buf[0] == 0x42 && buf[1] == 0x4D
}

pub fn is_jxr(_len: usize, buf: InferenceBuffer) -> bool {
    buf[0] == 0x49 && buf[1] == 0x49 && buf[2] == 0xBC
}

pub fn is_ico(_len: usize, buf: InferenceBuffer) -> bool {
    buf[0] == 0x00 && buf[1] == 0x00 && buf[2] == 0x01 && buf[3] == 0x00
}

pub fn is_jxl(_len: usize, buf: InferenceBuffer) -> bool {
    (buf[0] == 0xFF && buf[1] == 0x0A)
        || (buf[0] == 0x0
            && buf[1] == 0x0
            && buf[2] == 0x0
            && buf[3] == 0x0C
            && buf[4] == 0x4A
            && buf[5] == 0x58
            && buf[6] == 0x4C
            && buf[7] == 0x20
            && buf[8] == 0x0D
            && buf[9] == 0x0A
            && buf[10] == 0x87
            && buf[11] == 0x0A)
}

pub fn is_avif(len: usize, buf: InferenceBuffer) -> bool {
    if buf.is_empty() {
        return false;
    }

    if !is_isobmff(len, buf) {
        return false;
    }

    if let Some((major, _minor, compatible)) = get_ftyp(len, buf) {
        if major == b"avif" || major == b"avis" {
            return true;
        }

        for b in compatible {
            if b == b"avif" || b == b"avis" {
                return true;
            }
        }
    }

    false
}

fn check_many(buf: &[u8], candidates: &[&[u8]]) -> bool {
    for candidate in candidates {
        if buf == *candidate {
            return true;
        }
    }

    false
}

pub fn is_heif(_len: usize, buf: InferenceBuffer) -> bool {
    if &buf[4..8] != b"ftyp" {
        return false;
    }

    check_many(&buf[8..12], &[b"heic", b"heix", b"heim", b"heis"])
}

pub fn is_tiff(_len: usize, buf: InferenceBuffer) -> bool {
    let magic = &buf[0..4];

    magic == &[0x49, 0x49, 0x2A, 0x00] || magic == &[0x4D, 0x4D, 0x00, 0x2A]
}

// IsISOBMFF checks whether the given buffer represents ISO Base Media File
// Format data
fn is_isobmff(len: usize, buf: InferenceBuffer) -> bool {
    if len < 16 {
        return false;
    }

    if &buf[4..8] != b"ftyp" {
        return false;
    }

    let ftyp_length = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    len >= ftyp_length
}

/// GetFtyp returns the major brand, minor version and compatible brands of the
/// ISO-BMFF data
fn get_ftyp(_len: usize, buf: &[u8; 64]) -> Option<(&[u8], &[u8], impl Iterator<Item = &[u8]>)> {
    if buf.len() < 16 {
        return None;
    }

    let ftyp_length = u32::from_be_bytes(buf[0..4].try_into().unwrap()) as usize;

    let major = &buf[8..12];
    let minor = &buf[12..16];
    let compatible = buf[16..]
        .chunks_exact(4)
        .take((ftyp_length / 4).saturating_sub(16 / 4));

    Some((major, minor, compatible))
}

pub fn is_m4v(_len: usize, buf: InferenceBuffer) -> bool {
    buf[4] == 0x66
        && buf[5] == 0x74
        && buf[6] == 0x79
        && buf[7] == 0x70
        && buf[8] == 0x4D
        && buf[9] == 0x34
        && buf[10] == 0x56
}

const EBML_MAGIC: &[u8; 4] = &[0x1A, 0x45, 0xDF, 0xA3];
const EBML_DOCTYPE_ID: u32 = 0x4282;

fn read_ebml_vint(data: &[u8], keep_marker: bool, max_width: usize) -> Option<(u64, usize)> {
    let &first = data.first()?;
    if first == 0 {
        return None;
    }

    let width = first.leading_zeros() as usize + 1;
    if width > max_width || width > data.len() {
        return None;
    }

    let first_byte = if keep_marker {
        first
    } else {
        first & !(1u8 << (8 - width))
    };

    let mut value = u64::from(first_byte);
    for &byte in &data[1..width] {
        value = (value << 8) | u64::from(byte);
    }

    Some((value, width))
}

fn ebml_doctype<'a>(len: usize, buf: InferenceBuffer<'a>) -> Option<&'a [u8]> {
    let data = &buf[..len.min(buf.len())];
    if data.len() < EBML_MAGIC.len() || &data[..EBML_MAGIC.len()] != EBML_MAGIC {
        return None;
    }

    let (header_size, size_len) = read_ebml_vint(&data[4..], false, 8)?;
    let unknown_header_size = header_size == (1u64 << (7 * size_len)) - 1;
    let body_start = 4 + size_len;
    let body_end = if unknown_header_size {
        data.len()
    } else {
        let header_size = usize::try_from(header_size).unwrap_or(usize::MAX);
        body_start.saturating_add(header_size).min(data.len())
    };

    let mut pos = body_start;
    while pos < body_end {
        let (id, id_len) = read_ebml_vint(&data[pos..body_end], true, 4)?;
        pos += id_len;

        let (elem_size, elem_size_len) = read_ebml_vint(&data[pos..body_end], false, 8)?;
        pos += elem_size_len;

        if elem_size == (1u64 << (7 * elem_size_len)) - 1 {
            return None;
        }

        let elem_size = usize::try_from(elem_size).ok()?;
        let elem_end = pos.checked_add(elem_size)?;
        if elem_end > body_end {
            return None;
        }

        if id == u64::from(EBML_DOCTYPE_ID) {
            let mut doctype = &data[pos..elem_end];
            while let Some(stripped) = doctype.strip_suffix(&[0]) {
                doctype = stripped;
            }
            return Some(doctype);
        }

        pos = elem_end;
    }

    None
}

pub fn is_mkv(len: usize, buf: InferenceBuffer) -> bool {
    ebml_doctype(len, buf) == Some(b"matroska")
}

pub fn is_webm(len: usize, buf: InferenceBuffer) -> bool {
    ebml_doctype(len, buf) == Some(b"webm")
}

pub fn is_mov(len: usize, buf: InferenceBuffer) -> bool {
    if len < 8 {
        return false;
    }

    if &buf[4..8] == b"ftyp" {
        return len >= 12 && &buf[8..12] == b"qt  ";
    }

    let atom_size = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]);
    let valid_atom_size = atom_size == 0 || atom_size == 1 || atom_size >= 8;

    if valid_atom_size && check_many(&buf[4..8], &[b"moov", b"mdat"]) {
        return true;
    }

    if buf[0] == 0 && valid_atom_size && check_many(&buf[4..8], &[b"free", b"wide"]) {
        return true;
    }

    len >= 16 && (atom_size == 0 || atom_size == 8) && &buf[12..16] == b"mdat"
}

pub fn is_avi(_len: usize, buf: InferenceBuffer) -> bool {
    buf[0] == 0x52
        && buf[1] == 0x49
        && buf[2] == 0x46
        && buf[3] == 0x46
        && buf[8] == 0x41
        && buf[9] == 0x56
        && buf[10] == 0x49
}

pub fn is_mpeg(_len: usize, buf: InferenceBuffer) -> bool {
    buf[0] == 0x0 && buf[1] == 0x0 && buf[2] == 0x1 && buf[3] >= 0xb0 && buf[3] <= 0xbf
}

pub fn is_mp4(_len: usize, buf: InferenceBuffer) -> bool {
    if &buf[4..8] != b"ftyp" {
        return false;
    }

    check_many(
        &buf[8..12],
        &[
            b"avc1", b"dash", b"iso2", b"iso3", b"iso4", b"iso5", b"iso6", b"isom", b"mmp4",
            b"mp41", b"mp42", b"mp4v", b"mp71", b"MSNV", b"NDAS", b"NDSC", b"NSDC", b"NDSH",
            b"NDSM", b"NDSP", b"NDSS", b"NDXC", b"NDXH", b"NDXM", b"NDXP", b"NDXS", b"F4V ",
            b"F4P ",
        ],
    )
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum MatcherType {
    Audio,
    Image,
    Video,
}

pub type Matcher = fn(len: usize, buf: InferenceBuffer) -> bool;

// This is needed until function pointers can be used in `const fn`.
// See trick and discussion at https://github.com/rust-lang/rust/issues/63997#issuecomment-616666309
#[repr(transparent)]
#[derive(Copy, Clone)]
pub struct WrapMatcher(pub Matcher);

#[derive(Copy, Clone)]
pub struct Type {
    pub mime_type: &'static str,
    matcher: WrapMatcher,
}

impl Type {
    pub(crate) const fn new_static(mime_type: &'static str, matcher: WrapMatcher) -> Self {
        Self { mime_type, matcher }
    }
}

macro_rules! matcher_map {
    ($(($mime_type:literal, $matcher:expr)),*) => {
        pub const MATCHER_MAP: &[Type] = &[
            $(Type::new_static($mime_type, WrapMatcher($matcher)),)*
        ];
    };
}

matcher_map!(
    // Image
    ("image/jpeg", is_jpeg),
    ("image/jp2", is_jpeg2000),
    ("image/png", is_png),
    ("image/gif", is_gif),
    ("image/webp", is_webp),
    ("image/bmp", is_bmp),
    ("image/vnd.microsoft.icon", is_ico),
    ("image/avif", is_avif),
    ("image/jxl", is_jxl),
    ("image/heif", is_heif),
    ("image/tiff", is_tiff),
    // Video
    ("video/mp4", is_mp4),
    ("video/x-m4v", is_m4v),
    ("video/x-matroska", is_mkv),
    ("video/webm", is_webm),
    ("video/quicktime", is_mov),
    ("video/x-msvideo", is_avi),
    ("video/mpeg", is_mpeg),
    // Audio
    ("audio/mpeg", is_mp3),
    ("audio/m4a", is_m4a),
    ("audio/ogg", is_ogg),
    ("audio/flac", is_flac),
    ("audio/wav", is_wav),
    ("audio/aac", is_aac)
);

pub fn infer_type(len: usize, buf: InferenceBuffer) -> Option<Type> {
    if len == 0 {
        return None;
    }

    MATCHER_MAP
        .iter()
        .find(|kind| (kind.matcher.0)(len, buf))
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_buf(bytes: &[u8]) -> (usize, [u8; 64]) {
        let mut buf = [0u8; 64];
        let len = bytes.len().min(buf.len());
        buf[..len].copy_from_slice(&bytes[..len]);
        (len, buf)
    }

    fn infer_mime(bytes: &[u8]) -> Option<&'static str> {
        let (len, buf) = make_buf(bytes);
        infer_type(len, &buf).map(|t| t.mime_type)
    }

    #[test]
    fn mov_ftyp_and_legacy_atoms() {
        // Real ffmpeg QuickTime .mov header (ftypqt  + wide + mdat).
        let ffmpeg_mov = [
            0x00, 0x00, 0x00, 0x14, b'f', b't', b'y', b'p', b'q', b't', b' ', b' ', 0x00, 0x00,
            0x02, 0x00, b'q', b't', b' ', b' ', 0x00, 0x00, 0x00, 0x08, b'w', b'i', b'd', b'e',
            0x00, 0x00, 0x1D, 0xDB, b'm', b'd', b'a', b't',
        ];
        assert_eq!(infer_mime(&ffmpeg_mov), Some("video/quicktime"));

        // Minimal 12-byte ftypqt header.
        assert_eq!(
            infer_mime(b"\x00\x00\x00\x14ftypqt  "),
            Some("video/quicktime")
        );

        // Legacy QuickTime containers starting with moov, mdat, free, or wide.
        assert_eq!(
            infer_mime(b"\x00\x00\x04\x00moov\x00\x00\x00\x08"),
            Some("video/quicktime")
        );
        assert_eq!(
            infer_mime(b"\x80\x00\x00\x00mdat\x00\x00\x00\x00"),
            Some("video/quicktime")
        );
        assert_eq!(
            infer_mime(b"\x00\x00\x00\x01mdat\x00\x00\x00\x00\x00\x00\x00\x20"),
            Some("video/quicktime")
        );
        assert_eq!(
            infer_mime(b"\x00\x00\x00\x08free\x00\x00\x00\x08moov"),
            Some("video/quicktime")
        );
        assert_eq!(
            infer_mime(b"\x00\x00\x00\x08wide\x00\x00\x01\x00mdat"),
            Some("video/quicktime")
        );
        // 8-byte skip atom followed by mdat at offset 12..16.
        assert_eq!(
            infer_mime(b"\x00\x00\x00\x08skip\x00\x00\x01\x00mdat"),
            Some("video/quicktime")
        );
    }

    #[test]
    fn mov_rejects_false_positives_and_other_ftyp_brands() {
        // Plain text containing "free", "wide", or "mdat" at atom offsets.
        assert_eq!(infer_mime(b"The free software movement"), None);
        assert_eq!(infer_mime(b"Too wide for this window"), None);
        assert_eq!(infer_mime(b"hello world mdat payload"), None);

        // Invalid atom size (< 8 and not 0/1).
        assert_eq!(infer_mime(b"\x00\x00\x00\x04moov\x00\x00\x00\x00"), None);

        // Unknown ftyp brand must not match mov even if bytes 12..16 are "mdat".
        assert_eq!(infer_mime(b"\x00\x00\x00\x14ftyp3gp4mdat"), None);

        // MP4, M4V, and M4A remain unaffected.
        assert_eq!(
            infer_mime(b"\x00\x00\x00\x20ftypisom\x00\x00\x02\x00isomiso2"),
            Some("video/mp4")
        );
        assert_eq!(
            infer_mime(b"\x00\x00\x00\x20ftypM4V \x00\x00\x00\x00M4V "),
            Some("video/x-m4v")
        );
        assert_eq!(
            infer_mime(b"\x00\x00\x00\x20ftypM4A \x00\x00\x00\x00M4A "),
            Some("audio/m4a")
        );
    }

    #[test]
    fn mkv_and_webm_ebml_doctype_detection() {
        // Real ffmpeg .mkv header (DocType "matroska" at offset 24).
        let ffmpeg_mkv = [
            0x1A, 0x45, 0xDF, 0xA3, 0xA3, 0x42, 0x86, 0x81, 0x01, 0x42, 0xF7, 0x81, 0x01, 0x42,
            0xF2, 0x81, 0x04, 0x42, 0xF3, 0x81, 0x08, 0x42, 0x82, 0x88, b'm', b'a', b't', b'r',
            b'o', b's', b'k', b'a', 0x42, 0x87, 0x81, 0x04, 0x42, 0x85, 0x81, 0x02, 0x18, 0x53,
            0x80, 0x67,
        ];
        assert_eq!(infer_mime(&ffmpeg_mkv), Some("video/x-matroska"));

        // Real ffmpeg .webm header (DocType "webm" at offset 24).
        let ffmpeg_webm = [
            0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x86, 0x81, 0x01, 0x42, 0xF7, 0x81, 0x01, 0x42,
            0xF2, 0x81, 0x04, 0x42, 0xF3, 0x81, 0x08, 0x42, 0x82, 0x84, b'w', b'e', b'b', b'm',
            0x42, 0x87, 0x81, 0x02, 0x42, 0x85, 0x81, 0x02, 0x18, 0x53, 0x80, 0x67,
        ];
        assert_eq!(infer_mime(&ffmpeg_webm), Some("video/webm"));

        // Minimal EBML header with DocType immediately at offset 8.
        let minimal_mkv = [
            0x1A, 0x45, 0xDF, 0xA3, 0x93, 0x42, 0x82, 0x88, b'm', b'a', b't', b'r', b'o', b's',
            b'k', b'a',
        ];
        assert_eq!(infer_mime(&minimal_mkv), Some("video/x-matroska"));

        // mkvmerge-style 8-byte VINT EBML header size (DocType at offset 31).
        let mkvmerge_8byte_vint = [
            0x1A, 0x45, 0xDF, 0xA3, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x23, 0x42, 0x86,
            0x81, 0x01, 0x42, 0xF7, 0x81, 0x01, 0x42, 0xF2, 0x81, 0x04, 0x42, 0xF3, 0x81, 0x08,
            0x42, 0x82, 0x88, b'm', b'a', b't', b'r', b'o', b's', b'k', b'a',
        ];
        assert_eq!(infer_mime(&mkvmerge_8byte_vint), Some("video/x-matroska"));

        // Unknown-size EBML header (0xFF) with NUL-padded DocType per RFC 8794.
        let unknown_size_nul_padded = [
            0x1A, 0x45, 0xDF, 0xA3, 0xFF, 0x42, 0x82, 0x89, b'm', b'a', b't', b'r', b'o', b's',
            b'k', b'a', 0x00,
        ];
        assert_eq!(
            infer_mime(&unknown_size_nul_padded),
            Some("video/x-matroska")
        );

        // Void element containing fake DocType bytes before real "webm" DocType.
        let void_then_webm = [
            0x1A, 0x45, 0xDF, 0xA3, 0x94, 0xEC, 0x8B, 0x42, 0x82, 0x88, b'm', b'a', b't', b'r',
            b'o', b's', b'k', b'a', 0x42, 0x82, 0x84, b'w', b'e', b'b', b'm',
        ];
        assert_eq!(infer_mime(&void_then_webm), Some("video/webm"));

        // Segment bytes containing "matroska" after a "webm" EBML header must stay WebM.
        let webm_with_matroska_in_segment = [
            0x1A, 0x45, 0xDF, 0xA3, 0x87, 0x42, 0x82, 0x84, b'w', b'e', b'b', b'm', 0x18, 0x53,
            0x80, 0x67, b'm', b'a', b't', b'r', b'o', b's', b'k', b'a',
        ];
        assert_eq!(
            infer_mime(&webm_with_matroska_in_segment),
            Some("video/webm")
        );
    }

    #[test]
    fn ebml_rejects_unknown_malformed_and_truncated_headers() {
        // Non-Matroska/WebM EBML DocType.
        let custom_ebml = [
            0x1A, 0x45, 0xDF, 0xA3, 0x88, 0x42, 0x82, 0x85, b'o', b't', b'h', b'e', b'r',
        ];
        assert_eq!(infer_mime(&custom_ebml), None);

        // EBML header without a DocType element.
        let no_doctype = [0x1A, 0x45, 0xDF, 0xA3, 0x84, 0x42, 0x86, 0x81, 0x01];
        assert_eq!(infer_mime(&no_doctype), None);

        // Malformed VINTs and oversized/truncated child elements must never panic.
        let bad_cases: &[&[u8]] = &[
            &[0x1A, 0x45, 0xDF, 0xA3],
            &[0x1A, 0x45, 0xDF, 0xA3, 0x00],
            &[0x1A, 0x45, 0xDF, 0xA3, 0x01, 0x00],
            &[0x1A, 0x45, 0xDF, 0xA3, 0x80],
            &[0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x08, 0x00, 0x00, 0x00, 0x00],
            &[
                0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x82, 0xFF, b'w', b'e', b'b', b'm',
            ],
            &[
                0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x82, 0x88, b'm', b'a', b't',
            ],
            &[
                0x1A, 0x45, 0xDF, 0xA3, 0x9F, 0x42, 0x82, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
                0xFE,
            ],
        ];
        for case in bad_cases {
            assert_eq!(infer_mime(case), None);
        }
    }

    #[test]
    fn mp3_id3_and_mpeg_layer3_frame_headers() {
        // ID3v2-tagged MP3.
        assert_eq!(
            infer_mime(b"ID3\x04\x00\x00\x00\x00\x00\x22"),
            Some("audio/mpeg")
        );

        // MPEG-1 Layer III without CRC (0xFF 0xFB): 44.1 kHz, 48 kHz, 32 kHz.
        assert_eq!(infer_mime(&[0xFF, 0xFB, 0x50, 0xC4]), Some("audio/mpeg"));
        assert_eq!(infer_mime(&[0xFF, 0xFB, 0x54, 0xC4]), Some("audio/mpeg"));
        assert_eq!(infer_mime(&[0xFF, 0xFB, 0x38, 0xC4]), Some("audio/mpeg"));

        // MPEG-1 Layer III with CRC (0xFF 0xFA).
        assert_eq!(infer_mime(&[0xFF, 0xFA, 0x90, 0x00]), Some("audio/mpeg"));

        // MPEG-2 Layer III without CRC (0xFF 0xF3): 22.05 kHz, 24 kHz, 16 kHz.
        assert_eq!(infer_mime(&[0xFF, 0xF3, 0x40, 0xC4]), Some("audio/mpeg"));
        assert_eq!(infer_mime(&[0xFF, 0xF3, 0x44, 0xC4]), Some("audio/mpeg"));
        assert_eq!(infer_mime(&[0xFF, 0xF3, 0x38, 0xC4]), Some("audio/mpeg"));

        // MPEG-2 Layer III with CRC (0xFF 0xF2).
        assert_eq!(infer_mime(&[0xFF, 0xF2, 0x40, 0xC4]), Some("audio/mpeg"));

        // Free-format bitrate (0x0) with valid sample rate.
        assert_eq!(infer_mime(&[0xFF, 0xFB, 0x00, 0x00]), Some("audio/mpeg"));
    }

    #[test]
    fn mp3_rejects_invalid_headers_and_preserves_aac() {
        // Forbidden bitrate index (0xF).
        assert_eq!(infer_mime(&[0xFF, 0xFB, 0xF0, 0x00]), None);
        assert_eq!(infer_mime(&[0xFF, 0xFA, 0xF4, 0x00]), None);
        assert_eq!(infer_mime(&[0xFF, 0xF3, 0xF8, 0x00]), None);
        assert_eq!(infer_mime(&[0xFF, 0xF2, 0xFF, 0x00]), None);

        // Reserved sample-rate index (0x3 -> 0x0C).
        assert_eq!(infer_mime(&[0xFF, 0xFB, 0x9C, 0x00]), None);
        assert_eq!(infer_mime(&[0xFF, 0xFA, 0x0C, 0x00]), None);
        assert_eq!(infer_mime(&[0xFF, 0xF3, 0x4C, 0x00]), None);
        assert_eq!(infer_mime(&[0xFF, 0xF2, 0x5C, 0x00]), None);

        // Non-Layer-III 0xFF 0xF* sync garbage.
        for second in [0xF0, 0xF4, 0xF5, 0xF6, 0xF7, 0xF8, 0xFC, 0xFD, 0xFE, 0xFF] {
            assert_eq!(infer_mime(&[0xFF, second, 0x50, 0x00]), None);
        }

        // AAC ADTS must still resolve to audio/aac.
        assert_eq!(infer_mime(&[0xFF, 0xF1, 0x50, 0x80]), Some("audio/aac"));
        assert_eq!(infer_mime(&[0xFF, 0xF9, 0x50, 0x80]), Some("audio/aac"));
    }

    #[test]
    fn truncated_empty_and_oversized_len_buffers_never_panic() {
        let zero = [0u8; 64];
        for len in [0usize, 1, 2, 3, 4, 7, 11, 64, 100] {
            assert!(infer_type(len, &zero).is_none());
        }

        // Populated buffers with truncated `len` must not read past `len`.
        let (_, mov_buf) = make_buf(b"\x00\x00\x00\x14ftypqt  \x00\x00\x02\x00qt  ");
        for len in [0usize, 1, 4, 7, 11] {
            assert!(!is_mov(len, &mov_buf));
        }
        assert!(is_mov(12, &mov_buf));
        assert!(is_mov(100, &mov_buf));

        let (_, mkv_buf) = make_buf(&[
            0x1A, 0x45, 0xDF, 0xA3, 0x93, 0x42, 0x82, 0x88, b'm', b'a', b't', b'r', b'o', b's',
            b'k', b'a',
        ]);
        for len in [0usize, 1, 4, 7, 11, 15] {
            assert!(!is_mkv(len, &mkv_buf));
            assert!(!is_webm(len, &mkv_buf));
        }
        assert!(is_mkv(16, &mkv_buf));
        assert!(is_mkv(100, &mkv_buf));

        let (_, mp3_buf) = make_buf(&[0xFF, 0xFB, 0x50, 0xC4]);
        for len in [0usize, 1, 2, 3] {
            assert!(!is_mp3(len, &mp3_buf));
        }
        assert!(is_mp3(4, &mp3_buf));
        assert!(is_mp3(100, &mp3_buf));

        let (_, id3_buf) = make_buf(b"ID3\x04\x00");
        assert!(!is_mp3(0, &id3_buf));
        assert!(!is_mp3(1, &id3_buf));
        assert!(!is_mp3(2, &id3_buf));
        assert!(is_mp3(3, &id3_buf));
    }

    #[test]
    fn existing_formats_do_not_regress() {
        assert_eq!(infer_mime(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(
            infer_mime(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]),
            Some("image/png")
        );
        assert_eq!(infer_mime(b"GIF89a"), Some("image/gif"));
        assert_eq!(infer_mime(b"RIFF\x24\x00\x00\x00WEBP"), Some("image/webp"));
        assert_eq!(infer_mime(b"BM\x36\x00\x00\x00"), Some("image/bmp"));
        assert_eq!(
            infer_mime(&[0x00, 0x00, 0x01, 0x00]),
            Some("image/vnd.microsoft.icon")
        );
        assert_eq!(
            infer_mime(b"\x00\x00\x00\x18ftypavif\x00\x00\x00\x00mif1avif"),
            Some("image/avif")
        );
        assert_eq!(infer_mime(&[0xFF, 0x0A, 0x00, 0x00]), Some("image/jxl"));
        assert_eq!(
            infer_mime(b"\x00\x00\x00\x18ftypheic\x00\x00\x00\x00mif1heic"),
            Some("image/heif")
        );
        assert_eq!(infer_mime(&[0x49, 0x49, 0x2A, 0x00]), Some("image/tiff"));

        assert_eq!(
            infer_mime(b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00mp42isom"),
            Some("video/mp4")
        );
        assert_eq!(
            infer_mime(b"RIFF\x24\x00\x00\x00AVI "),
            Some("video/x-msvideo")
        );
        assert_eq!(infer_mime(&[0x00, 0x00, 0x01, 0xBA]), Some("video/mpeg"));

        assert_eq!(infer_mime(b"OggS\x00\x02"), Some("audio/ogg"));
        assert_eq!(infer_mime(b"fLaC\x00\x00\x00\x22"), Some("audio/flac"));
        assert_eq!(infer_mime(b"RIFF\x24\x00\x00\x00WAVE"), Some("audio/wav"));
        assert_eq!(infer_mime(b"M4A \x00\x00\x00\x00"), Some("audio/m4a"));
    }
}
