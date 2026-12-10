use std::path::Path;

pub(super) fn path_has_binary_preview_mime(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|value| value.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some(
            "png"
                | "jpg"
                | "jpeg"
                | "gif"
                | "webp"
                | "pdf"
                | "mp3"
                | "m4a"
                | "wav"
                | "ogg"
                | "flac"
                | "mp4"
                | "webm"
        )
    )
}

pub(super) fn mime_type_for_path(path: &Path, is_text: bool) -> &'static str {
    match path
        .extension()
        .and_then(|value| value.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        Some("json") => "application/json",
        Some("pdf") => "application/pdf",
        Some("mp3") => "audio/mpeg",
        Some("m4a") => "audio/mp4",
        Some("wav") => "audio/wav",
        Some("ogg") => "audio/ogg",
        Some("flac") => "audio/flac",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        _ if is_text => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_formats_are_binary_even_if_the_sample_looks_like_text() {
        for (name, mime) in [
            ("clip.MP4", "video/mp4"),
            ("clip.webm", "video/webm"),
            ("track.mp3", "audio/mpeg"),
            ("track.m4a", "audio/mp4"),
            ("track.wav", "audio/wav"),
            ("track.ogg", "audio/ogg"),
            ("track.flac", "audio/flac"),
        ] {
            let path = Path::new(name);
            assert!(path_has_binary_preview_mime(path));
            assert_eq!(mime_type_for_path(path, true), mime);
            assert_eq!(mime_type_for_path(path, false), mime);
        }
        let ordinary = Path::new("clip.mp4.txt");
        assert!(!path_has_binary_preview_mime(ordinary));
        assert_eq!(
            mime_type_for_path(ordinary, true),
            "text/plain; charset=utf-8"
        );
    }
}
