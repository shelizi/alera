//! Text encodings of editable files, matching Classic's workspace file layer
//! (`rust/src/api/workspace_files/text_encoding.rs`).
use chardetng::EncodingDetector;
use encoding_rs::{BIG5, EUC_JP, EUC_KR, GBK, SHIFT_JIS, WINDOWS_1252};
use std::borrow::Cow;
use std::io;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEncoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Big5,
    Gbk,
    ShiftJis,
    EucJp,
    EucKr,
    Windows1252,
}

impl TextEncoding {
    pub const ALL: [Self; 10] = [
        Self::Utf8, Self::Utf8Bom, Self::Utf16Le, Self::Utf16Be, Self::Big5,
        Self::Gbk, Self::ShiftJis, Self::EucJp, Self::EucKr, Self::Windows1252,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Big5 => "Big5",
            Self::Gbk => "GBK",
            Self::ShiftJis => "Shift-JIS",
            Self::EucJp => "EUC-JP",
            Self::EucKr => "EUC-KR",
            Self::Windows1252 => "Windows-1252",
        }
    }
}

const UTF8_BOM: &[u8] = b"\xef\xbb\xbf";
const UTF16_LE_BOM: &[u8] = b"\xff\xfe";
const UTF16_BE_BOM: &[u8] = b"\xfe\xff";

pub fn decode(bytes: &[u8], requested_encoding: Option<TextEncoding>) -> io::Result<(String, TextEncoding)> {
    let encoding = match requested_encoding {
        Some(encoding) => encoding,
        None => detect(bytes)?,
    };
    let content = decode_with_encoding(bytes, encoding)?;
    Ok((content, encoding))
}

pub fn encode(text: &str, encoding: TextEncoding) -> io::Result<Vec<u8>> {
    match encoding {
        TextEncoding::Utf8 => Ok(text.as_bytes().to_vec()),
        TextEncoding::Utf8Bom => {
            let mut bytes = Vec::with_capacity(UTF8_BOM.len() + text.len());
            bytes.extend_from_slice(UTF8_BOM);
            bytes.extend_from_slice(text.as_bytes());
            Ok(bytes)
        }
        TextEncoding::Utf16Le => Ok(encode_utf16(text, true)),
        TextEncoding::Utf16Be => Ok(encode_utf16(text, false)),
        _ => encode_legacy(text, encoding),
    }
}

fn detect(
    bytes: &[u8],
) -> io::Result<TextEncoding> {
    if bytes.starts_with(UTF8_BOM) {
        return Ok(TextEncoding::Utf8Bom);
    }
    if bytes.starts_with(UTF16_LE_BOM) {
        return Ok(TextEncoding::Utf16Le);
    }
    if bytes.starts_with(UTF16_BE_BOM) {
        return Ok(TextEncoding::Utf16Be);
    }
    if bytes.contains(&0) {
        return Err(unsupported_encoding("binary-looking text content"));
    }
    if std::str::from_utf8(bytes).is_ok() {
        return Ok(TextEncoding::Utf8);
    }

    let mut detector = EncodingDetector::new();
    detector.feed(bytes, true);
    let detected = detector.guess(None, true);
    encoding_from_encoding_rs(detected).ok_or_else(|| {
        unsupported_encoding(format!(
            "unsupported detected encoding: {}",
            detected.name()
        ))
    })
}

fn decode_with_encoding(
    bytes: &[u8],
    encoding: TextEncoding,
) -> io::Result<String> {
    match encoding {
        TextEncoding::Utf8 => decode_utf8(strip_prefix(bytes, UTF8_BOM)),
        TextEncoding::Utf8Bom => decode_utf8(strip_prefix(bytes, UTF8_BOM)),
        TextEncoding::Utf16Le => decode_utf16(strip_prefix(bytes, UTF16_LE_BOM), true),
        TextEncoding::Utf16Be => decode_utf16(strip_prefix(bytes, UTF16_BE_BOM), false),
        _ => decode_legacy(bytes, encoding),
    }
}

fn decode_utf8(bytes: &[u8]) -> io::Result<String> {
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| unsupported_encoding("invalid UTF-8 content"))
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> io::Result<String> {
    if bytes.len() % 2 != 0 {
        return Err(unsupported_encoding("invalid UTF-16 byte length"));
    }
    let units = bytes.chunks_exact(2).map(|pair| {
        let pair = [pair[0], pair[1]];
        if little_endian {
            u16::from_le_bytes(pair)
        } else {
            u16::from_be_bytes(pair)
        }
    });
    String::from_utf16(&units.collect::<Vec<_>>())
        .map_err(|_| unsupported_encoding("invalid UTF-16 content"))
}

fn encode_utf16(text: &str, little_endian: bool) -> Vec<u8> {
    let bom = if little_endian {
        UTF16_LE_BOM
    } else {
        UTF16_BE_BOM
    };
    let mut bytes = Vec::with_capacity(bom.len() + text.len() * 2);
    bytes.extend_from_slice(bom);
    for unit in text.encode_utf16() {
        let encoded = if little_endian {
            unit.to_le_bytes()
        } else {
            unit.to_be_bytes()
        };
        bytes.extend_from_slice(&encoded);
    }
    bytes
}

fn decode_legacy(
    bytes: &[u8],
    encoding: TextEncoding,
) -> io::Result<String> {
    let codec = encoding_rs_for(encoding)
        .ok_or_else(|| unsupported_encoding("unsupported legacy text encoding"))?;
    let (decoded, had_errors) = codec.decode_without_bom_handling(bytes);
    if had_errors {
        return Err(unsupported_encoding(format!(
            "invalid {} content",
            codec.name()
        )));
    }
    Ok(decoded.into_owned())
}

fn encode_legacy(
    text: &str,
    encoding: TextEncoding,
) -> io::Result<Vec<u8>> {
    let codec = encoding_rs_for(encoding)
        .ok_or_else(|| unsupported_encoding("unsupported legacy text encoding"))?;
    let (encoded, _, had_errors) = codec.encode(text);
    if had_errors {
        return Err(unsupported_encoding(format!(
            "text cannot be represented as {}",
            codec.name()
        )));
    }
    Ok(match encoded {
        Cow::Borrowed(bytes) => bytes.to_vec(),
        Cow::Owned(bytes) => bytes,
    })
}

fn encoding_rs_for(encoding: TextEncoding) -> Option<&'static encoding_rs::Encoding> {
    match encoding {
        TextEncoding::Big5 => Some(BIG5),
        TextEncoding::Gbk => Some(GBK),
        TextEncoding::ShiftJis => Some(SHIFT_JIS),
        TextEncoding::EucJp => Some(EUC_JP),
        TextEncoding::EucKr => Some(EUC_KR),
        TextEncoding::Windows1252 => Some(WINDOWS_1252),
        TextEncoding::Utf8
        | TextEncoding::Utf8Bom
        | TextEncoding::Utf16Le
        | TextEncoding::Utf16Be => None,
    }
}

fn encoding_from_encoding_rs(
    codec: &'static encoding_rs::Encoding,
) -> Option<TextEncoding> {
    if std::ptr::eq(codec, BIG5) {
        Some(TextEncoding::Big5)
    } else if std::ptr::eq(codec, GBK) {
        Some(TextEncoding::Gbk)
    } else if std::ptr::eq(codec, SHIFT_JIS) {
        Some(TextEncoding::ShiftJis)
    } else if std::ptr::eq(codec, EUC_JP) {
        Some(TextEncoding::EucJp)
    } else if std::ptr::eq(codec, EUC_KR) {
        Some(TextEncoding::EucKr)
    } else if std::ptr::eq(codec, WINDOWS_1252) {
        Some(TextEncoding::Windows1252)
    } else {
        None
    }
}

fn strip_prefix<'a>(bytes: &'a [u8], prefix: &[u8]) -> &'a [u8] {
    bytes.strip_prefix(prefix).unwrap_or(bytes)
}

fn unsupported_encoding(context: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, context.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodings_round_trip_and_keep_their_byte_order_mark() {
        for encoding in TextEncoding::ALL {
            let text = if encoding == TextEncoding::Windows1252 { "caf\u{e9}" } else { "ABC" };
            let bytes = encode(text, encoding).unwrap();
            assert_eq!(decode(&bytes, Some(encoding)).unwrap(), (text.to_owned(), encoding));
        }
        let bom = b"\xef\xbb\xbfhello";
        assert_eq!(decode(bom, None).unwrap(), ("hello".into(), TextEncoding::Utf8Bom));
        assert_eq!(encode("hello", TextEncoding::Utf8Bom).unwrap(), bom);
        let big5 = encode("\u{7e41}\u{9ad4}\u{4e2d}\u{6587}\u{6e2c}\u{8a66}", TextEncoding::Big5).unwrap();
        assert_eq!(decode(&big5, None).unwrap().1, TextEncoding::Big5);
        assert!(encode("\u{1f642}", TextEncoding::Big5).is_err());
        assert!(decode(b"a\0b\0c", None).is_err());
    }
}
