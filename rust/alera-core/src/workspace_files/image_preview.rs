//! Bounded raster previews from the pinned, no-follow workspace root.
use super::*;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use std::io::Cursor;
use std::time::UNIX_EPOCH;

pub const MAX_PREVIEW_SOURCE_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_PREVIEW_PIXELS: u64 = 40_000_000;
pub const MAX_PREVIEW_EDGE: u32 = 16384;
pub const MAX_PREVIEW_OUTPUT_BYTES: usize = 384 * 1024;

#[derive(Debug)]
pub struct WorkspaceImagePreview {
    pub width: u32,
    pub height: u32,
    pub preview_width: u32,
    pub preview_height: u32,
    pub mime_type: &'static str,
    pub bytes: Vec<u8>,
    pub modified_at_ms: Option<u64>,
}

fn invalid(message: &str) -> WorkspaceFileError {
    WorkspaceFileError::new(WorkspaceFileErrorKind::Unsupported, message)
}

fn modified_ms(metadata: &fs::Metadata) -> Option<u64> {
    metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()
        .and_then(|duration| u64::try_from(duration.as_millis()).ok())
}

/// Read one exact regular file through the existing sandbox. Validate the
/// listing stamp, limit decode dimensions before allocation, and encode only
/// a downscaled single frame. Never emit source metadata or original bytes.
pub fn preview_workspace_image(
    root: &WorkspaceFileRoot,
    path: &str,
    expected_size: u64,
    expected_modified: Option<u64>,
    edge: u32,
) -> Result<WorkspaceImagePreview, WorkspaceFileError> {
    if !matches!(edge, 192 | 768) || expected_size == 0 ||
        expected_size > MAX_PREVIEW_SOURCE_BYTES {
        return Err(invalid("Image preview limits exceeded"));
    }
    let (mut file, relative) = open_workspace_file_without_symlinks(root, path)?;
    let before = file.metadata().map_err(|e| WorkspaceFileError::from_io(e, path))?;
    let stamp = modified_ms(&before);
    if !before.is_file() || before.len() != expected_size ||
        expected_modified.is_some_and(|expected| Some(expected) != stamp) {
        return Err(invalid("Image changed since directory listing"));
    }
    let (format, mime) = match relative.extension().and_then(|s| s.to_str())
        .unwrap_or_default().to_ascii_lowercase().as_str() {
        "png" => (ImageFormat::Png, "image/png"),
        "jpg" | "jpeg" => (ImageFormat::Jpeg, "image/jpeg"),
        "gif" => (ImageFormat::Gif, "image/gif"),
        "webp" => (ImageFormat::WebP, "image/webp"),
        _ => return Err(invalid("Unsupported raster image format")),
    };
    let mut source = Vec::with_capacity(expected_size as usize);
    (&mut file).take(expected_size + 1).read_to_end(&mut source)
        .map_err(|e| WorkspaceFileError::from_io(e, path))?;
    let after = file.metadata().map_err(|e| WorkspaceFileError::from_io(e, path))?;
    if source.len() as u64 != expected_size || before.len() != after.len() ||
        before.modified().ok() != after.modified().ok() {
        return Err(invalid("Image changed during read"));
    }
    if image::guess_format(&source).ok() != Some(format) {
        return Err(invalid("Image content does not match its extension"));
    }
    let mut reader = ImageReader::with_format(Cursor::new(source), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_PREVIEW_EDGE);
    limits.max_image_height = Some(MAX_PREVIEW_EDGE);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let decoder = reader.into_decoder().map_err(|_| invalid("Image header rejected"))?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PREVIEW_PIXELS ||
        decoder.total_bytes() > 160 * 1024 * 1024 {
        return Err(invalid("Image dimensions exceed preview limits"));
    }
    let decoded = DynamicImage::from_decoder(decoder)
        .map_err(|_| invalid("Image decode failed"))?;
    let mut resized = if width.max(height) > edge { decoded.thumbnail(edge, edge) } else { decoded };
    // Keep nested base64/encrypted relay envelopes below 1 MiB.
    // Preserve alpha; reduce the resolution of unusually incompressible PNGs.
    let budget = if edge == 192 { 160 * 1024 } else { MAX_PREVIEW_OUTPUT_BYTES };
    let (preview_width, preview_height, bytes) = loop {
        let rgba = resized.to_rgba8();
        let (w, h) = rgba.dimensions();
        let mut output = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(rgba).write_to(&mut output, ImageFormat::Png)
            .map_err(|_| invalid("Image preview encode failed"))?;
        let bytes = output.into_inner();
        if !bytes.is_empty() && bytes.len() <= budget {
            break (w, h, bytes);
        }
        let next_edge = w.max(h) / 2;
        if next_edge < 1 {
            return Err(invalid("Image preview output exceeds limit"));
        }
        resized = resized.thumbnail(next_edge, next_edge);
    };
    Ok(WorkspaceImagePreview {
        width, height, preview_width, preview_height, mime_type: mime, bytes,
        modified_at_ms: stamp,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn previews_large_raster_without_original_bytes_and_checks_listing_stamp() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.png");
        let mut image = image::RgbImage::new(1600, 800);
        let mut state = 9u32;
        for pixel in image.pixels_mut() {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            *pixel = image::Rgb([(state >> 24) as u8, (state >> 16) as u8, (state >> 8) as u8]);
        }
        image.save(&path).unwrap();
        let metadata = fs::metadata(&path).unwrap();
        assert!(metadata.len() > 256 * 1024);
        let root = open_workspace_file_root(&dir.path().to_string_lossy()).unwrap();
        let preview = preview_workspace_image(&root, "photo.png", metadata.len(), modified_ms(&metadata), 192).unwrap();
        assert_eq!((preview.width, preview.height), (1600, 800));
        assert_eq!((preview.preview_width, preview.preview_height), (192, 96));
        assert!(preview.bytes.len() < 160 * 1024);
        assert_eq!(image::load_from_memory(&preview.bytes).unwrap().width(), 192);
        assert!(preview_workspace_image(&root, "photo.png", metadata.len()+1, None, 192).is_err());
        assert!(preview_workspace_image(&root, "photo.png", metadata.len(), Some(0), 192).is_err());
        assert!(preview_workspace_image(&root, "../photo.png", metadata.len(), None, 192).is_err());
        assert!(preview_workspace_image(&root, "photo.png", metadata.len(), None, 1000).is_err());
    }

    #[test]
    fn all_supported_raster_formats_produce_bounded_pngs() {
        let dir = tempfile::tempdir().unwrap();
        let root = open_workspace_file_root(&dir.path().to_string_lossy()).unwrap();
        let mut pixels = image::RgbaImage::new(1024, 1024);
        let mut state = 71u32;
        for pixel in pixels.pixels_mut() {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            *pixel = image::Rgba([(state >> 24) as u8, (state >> 16) as u8,
                (state >> 8) as u8, state as u8]);
        }
        let rgba = DynamicImage::ImageRgba8(pixels);
        for (name, format, mime) in [
            ("a.png", ImageFormat::Png, "image/png"),
            ("a.jpg", ImageFormat::Jpeg, "image/jpeg"),
            ("a.gif", ImageFormat::Gif, "image/gif"),
            ("a.webp", ImageFormat::WebP, "image/webp"),
        ] {
            let path = dir.path().join(name);
            if format == ImageFormat::Jpeg {
                rgba.to_rgb8().save_with_format(&path, format).unwrap();
            } else {
                rgba.save_with_format(&path, format).unwrap();
            }
            let size = fs::metadata(&path).unwrap().len();
            let thumb = preview_workspace_image(&root, name, size, None, 192).unwrap();
            assert_eq!(thumb.mime_type, mime);
            assert_eq!((thumb.width, thumb.height), (1024, 1024));
            assert_eq!((thumb.preview_width, thumb.preview_height), (192, 192));
            assert!(thumb.bytes.len() <= 160 * 1024);
            let preview = preview_workspace_image(&root, name, size, None, 768).unwrap();
            assert!(preview.bytes.len() <= MAX_PREVIEW_OUTPUT_BYTES);
            assert!(preview.preview_width <= 768 && preview.preview_height <= 768);
            let decoded = image::load_from_memory(&preview.bytes).unwrap();
            assert_eq!(decoded.width(), preview.preview_width);
            assert_eq!(decoded.height(), preview.preview_height);
            assert_eq!(preview.bytes[25], 6, "RGBA PNG");
        }
    }

    #[test]
    fn rejects_corrupt_mismatched_and_over_limit_images() {
        let dir = tempfile::tempdir().unwrap();
        let root = open_workspace_file_root(&dir.path().to_string_lossy()).unwrap();
        fs::write(dir.path().join("bad.png"), b"not an image").unwrap();
        assert!(preview_workspace_image(&root, "bad.png", 12, None, 192).is_err());
        let path = dir.path().join("wide.png");
        image::RgbImage::new(MAX_PREVIEW_EDGE + 1, 1).save(&path).unwrap();
        assert!(preview_workspace_image(&root, "wide.png", fs::metadata(&path).unwrap().len(), None, 192).is_err());
        assert!(preview_workspace_image(&root, "wide.png", MAX_PREVIEW_SOURCE_BYTES+1, None, 192).is_err());
        image::RgbImage::new(10, 10).save_with_format(dir.path().join("wrong.jpg"), ImageFormat::Png).unwrap();
        let size = fs::metadata(dir.path().join("wrong.jpg")).unwrap().len();
        assert!(preview_workspace_image(&root, "wrong.jpg", size, None, 192).is_err());
    }
}
