//! Windows clipboard formats GPUI does not write: formatted HTML for Word and
//! mail, and a bitmap beside PNG for programs that read only bitmaps.
#![cfg(windows)]

use crate::native_file_clipboard::{io_error, open_clipboard, GlobalClipboardMemory};
use std::io;
use windows::core::{w, PCWSTR};
use windows::Win32::System::DataExchange::{EmptyClipboard, RegisterClipboardFormatW};
use windows::Win32::System::Ole::{CF_DIB, CF_UNICODETEXT};

const MAX_PIXELS: u64 = 16 * 1024 * 1024;

/// CF_HTML offsets count bytes of the UTF-8 payload.
fn html_payload(fragment: &str) -> Vec<u8> {
    const BEFORE: &str = "<html><body><!--StartFragment-->";
    const AFTER: &str = "<!--EndFragment--></body></html>";
    let header = |start_html: usize, end_html: usize, start: usize, end: usize| format!(
        "Version:0.9\r\nStartHTML:{start_html:010}\r\nEndHTML:{end_html:010}\r\nStartFragment:{start:010}\r\nEndFragment:{end:010}\r\n"
    );
    let start_html = header(0, 0, 0, 0).len();
    let start = start_html + BEFORE.len();
    let end = start + fragment.len();
    let mut payload = header(start_html, end + AFTER.len(), start, end).into_bytes();
    for part in [BEFORE, fragment, AFTER, "\0"] {
        payload.extend_from_slice(part.as_bytes());
    }
    payload
}

fn registered(name: PCWSTR) -> io::Result<u32> {
    match unsafe { RegisterClipboardFormatW(name) } {
        0 => Err(io::Error::last_os_error()),
        format => Ok(format),
    }
}

/// Both formats or nothing: a half-written clipboard would paste differently
/// from one program to the next.
fn write_formats(formats: [(u32, Vec<u8>); 2]) -> io::Result<()> {
    let mut prepared = Vec::new();
    for (format, bytes) in formats {
        prepared.push((format, GlobalClipboardMemory::from_bytes(&bytes)?));
    }
    let _open = open_clipboard()?;
    unsafe { EmptyClipboard() }.map_err(io_error)?;
    for (format, memory) in prepared {
        if let Err(error) = memory.transfer(format) {
            let _ = unsafe { EmptyClipboard() };
            return Err(error);
        }
    }
    Ok(())
}

pub fn write_html(html: &str, plain: &str) -> io::Result<()> {
    let text = plain.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain([0])
        .flat_map(u16::to_le_bytes).collect::<Vec<_>>();
    write_formats([(registered(w!("HTML Format"))?, html_payload(html)), (CF_UNICODETEXT.0 as u32, text)])
}

/// A 32-bit bottom-up bitmap on white, since bitmap readers ignore alpha.
fn bitmap(image: &image::RgbaImage) -> Vec<u8> {
    let (width, height) = image.dimensions();
    let mut bytes = Vec::with_capacity(40 + image.as_raw().len());
    for value in [40, width, height, 1 | 32 << 16, 0, width * height * 4, 0, 0, 0, 0] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    for row in image.rows().rev() {
        for pixel in row {
            let [r, g, b, a] = pixel.0.map(u32::from);
            let blend = |color: u32| ((color * a + 255 * (255 - a)) / 255) as u8;
            bytes.extend_from_slice(&[blend(b), blend(g), blend(r), 255]);
        }
    }
    bytes
}

/// Any image format the application can show.
pub fn write_image(bytes: &[u8]) -> io::Result<()> {
    let decoded = image::load_from_memory(bytes).map_err(io_error)?.into_rgba8();
    if u64::from(decoded.width()) * u64::from(decoded.height()) > MAX_PIXELS {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Image is too large to copy"));
    }
    let mut png = Vec::new();
    decoded.write_to(&mut io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(io_error)?;
    write_formats([(CF_DIB.0 as u32, bitmap(&decoded)), (registered(w!("PNG"))?, png)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_offsets_point_at_the_fragment_in_bytes() {
        let payload = html_payload("<b>中文</b>");
        let text = std::str::from_utf8(&payload).unwrap();
        let offset = |name: &str| text.split_once(name).unwrap().1[..10].parse::<usize>().unwrap();
        assert_eq!(&text[offset("StartFragment:")..offset("EndFragment:")], "<b>中文</b>");
        assert!(text[offset("StartHTML:")..offset("EndHTML:")].ends_with("</html>"));
        assert_eq!(payload.last(), Some(&0));
    }

    #[test]
    fn bitmaps_are_bottom_up_on_white() {
        let image = image::RgbaImage::from_raw(1, 2, vec![255, 0, 0, 255, 0, 0, 0, 0]).unwrap();
        let bytes = bitmap(&image);
        assert_eq!(bytes[14..16], 32u16.to_le_bytes());
        assert_eq!(bytes[40..], [255, 255, 255, 255, 0, 0, 255, 255]);
    }
}
