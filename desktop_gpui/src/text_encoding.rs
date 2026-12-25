//! Text encodings the editor can open and save, matching Classic's set.
//!
//! Decoding is strict: bytes that do not fit the encoding are an error, never
//! replacement characters that a later save would write back.
use chardetng::EncodingDetector;
use encoding_rs::{Encoding, BIG5, EUC_JP, EUC_KR, GBK, SHIFT_JIS, WINDOWS_1252};
use serde::{Deserialize, Serialize};
use std::io;

const UTF8_BOM: &[u8] = b"\xef\xbb\xbf";
const UTF16_LE_BOM: &[u8] = b"\xff\xfe";
const UTF16_BE_BOM: &[u8] = b"\xfe\xff";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextEncoding {
    #[default]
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedText {
    pub text: String,
    pub encoding: TextEncoding,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

impl TextEncoding {
    pub const ALL: [Self; 10] = [
        Self::Utf8,
        Self::Utf8Bom,
        Self::Utf16Le,
        Self::Utf16Be,
        Self::Big5,
        Self::Gbk,
        Self::ShiftJis,
        Self::EucJp,
        Self::EucKr,
        Self::Windows1252,
    ];

    pub const fn label(self) -> &'static str {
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

    fn legacy_codec(self) -> Option<&'static Encoding> {
        Some(match self {
            Self::Big5 => BIG5,
            Self::Gbk => GBK,
            Self::ShiftJis => SHIFT_JIS,
            Self::EucJp => EUC_JP,
            Self::EucKr => EUC_KR,
            Self::Windows1252 => WINDOWS_1252,
            Self::Utf8 | Self::Utf8Bom | Self::Utf16Le | Self::Utf16Be => return None,
        })
    }

    fn detect(bytes: &[u8]) -> io::Result<Self> {
        if bytes.starts_with(UTF8_BOM) {
            return Ok(Self::Utf8Bom);
        }
        if bytes.starts_with(UTF16_LE_BOM) {
            return Ok(Self::Utf16Le);
        }
        if bytes.starts_with(UTF16_BE_BOM) {
            return Ok(Self::Utf16Be);
        }
        if bytes.contains(&0) {
            return Err(invalid("Binary file"));
        }
        if std::str::from_utf8(bytes).is_ok() {
            return Ok(Self::Utf8);
        }
        let mut detector = EncodingDetector::new();
        detector.feed(bytes, true);
        let guess = detector.guess(None, true);
        Self::ALL
            .into_iter()
            .find(|encoding| encoding.legacy_codec() == Some(guess))
            .ok_or_else(|| invalid(format!("Unsupported text encoding: {}", guess.name())))
    }

    /// Decode file bytes. `None` detects the encoding.
    pub fn decode(bytes: &[u8], requested: Option<Self>) -> io::Result<DecodedText> {
        let encoding = match requested {
            Some(encoding) => encoding,
            None => Self::detect(bytes)?,
        };
        let without = |bom: &[u8]| bytes.strip_prefix(bom).unwrap_or(bytes);
        let failed = || invalid(format!("File is not valid {} text", encoding.label()));
        let text = match encoding {
            Self::Utf8 | Self::Utf8Bom => std::str::from_utf8(without(UTF8_BOM))
                .map_err(|_| failed())?
                .to_owned(),
            Self::Utf16Le => decode_utf16(without(UTF16_LE_BOM), u16::from_le_bytes).ok_or_else(failed)?,
            Self::Utf16Be => decode_utf16(without(UTF16_BE_BOM), u16::from_be_bytes).ok_or_else(failed)?,
            legacy => {
                let codec = legacy.legacy_codec().ok_or_else(failed)?;
                let (text, had_errors) = codec.decode_without_bom_handling(bytes);
                if had_errors {
                    return Err(failed());
                }
                text.into_owned()
            }
        };
        if text.contains('\0') {
            return Err(invalid("Binary file"));
        }
        Ok(DecodedText { text, encoding })
    }

    /// Refuses text the encoding cannot hold instead of writing substitutes.
    pub fn encode(self, text: &str) -> io::Result<Vec<u8>> {
        let with_bom = |bom: &[u8], body: &mut dyn Iterator<Item = u8>| {
            let mut bytes = bom.to_vec();
            bytes.extend(body);
            bytes
        };
        Ok(match self {
            Self::Utf8 => text.as_bytes().to_vec(),
            Self::Utf8Bom => with_bom(UTF8_BOM, &mut text.bytes()),
            Self::Utf16Le => with_bom(UTF16_LE_BOM, &mut text.encode_utf16().flat_map(u16::to_le_bytes)),
            Self::Utf16Be => with_bom(UTF16_BE_BOM, &mut text.encode_utf16().flat_map(u16::to_be_bytes)),
            legacy => {
                let refused = || invalid(format!("Text contains characters {} cannot store", legacy.label()));
                let (bytes, _, had_errors) = legacy.legacy_codec().ok_or_else(refused)?.encode(text);
                if had_errors {
                    return Err(refused());
                }
                bytes.into_owned()
            }
        })
    }
}

fn decode_utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> Option<String> {
    if bytes.len() % 2 != 0 {
        return None;
    }
    let units = bytes.chunks_exact(2).map(|pair| unit([pair[0], pair[1]])).collect::<Vec<_>>();
    String::from_utf16(&units).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_encoding_round_trips_its_own_bytes() {
        for encoding in TextEncoding::ALL {
            let text = match encoding {
                TextEncoding::Big5 => "繁體中文\r\n",
                TextEncoding::Gbk => "简体中文\n",
                TextEncoding::ShiftJis | TextEncoding::EucJp => "日本語テキスト\n",
                TextEncoding::EucKr => "한국어\n",
                TextEncoding::Windows1252 => "café\n",
                _ => "甲🦀 a\r\n",
            };
            let bytes = encoding.encode(text).unwrap();
            let decoded = TextEncoding::decode(&bytes, Some(encoding)).unwrap();
            assert_eq!(decoded, DecodedText { text: text.into(), encoding });
            assert_eq!(encoding.encode(&decoded.text).unwrap(), bytes);
        }
    }

    #[test]
    fn detection_uses_bom_then_utf8_then_a_legacy_guess() {
        let detect = |bytes: &[u8]| TextEncoding::decode(bytes, None).map(|decoded| decoded.encoding);
        for encoding in [TextEncoding::Utf8, TextEncoding::Utf8Bom, TextEncoding::Utf16Le, TextEncoding::Utf16Be] {
            assert_eq!(detect(&encoding.encode("甲 text").unwrap()).unwrap(), encoding);
        }
        let long = "這是一份以繁體中文撰寫的說明文件，用來測試編碼偵測是否正確。";
        assert_eq!(detect(&TextEncoding::Big5.encode(long).unwrap()).unwrap(), TextEncoding::Big5);
        assert!(detect(b"a\0b").is_err());
        assert!(detect(&[0xff, 0xfe, b'A']).is_err());
    }

    #[test]
    fn lossy_conversions_are_refused() {
        assert!(TextEncoding::Big5.encode("🦀").is_err());
        assert!(TextEncoding::decode(&[0xff, 0xff], Some(TextEncoding::Utf8)).is_err());
    }
}
