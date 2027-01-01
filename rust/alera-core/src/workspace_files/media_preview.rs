//! Optional, bounded FFmpeg inspection of a pinned workspace file.
//! The decoder receives only an already-open, seekable stdin handle. Never
//! pass workspace paths, URLs, filters or executable names supplied by clients.
use super::*;
use image::{DynamicImage, ImageFormat, ImageReader, Limits};
use serde_json::Value;
use std::io::Cursor;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

pub const MAX_MEDIA_SOURCE_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_MEDIA_DURATION_MS: u64 = 365 * 24 * 60 * 60 * 1000;
const PROBE_BYTES: usize = 32 * 1024;
const FRAME_BYTES: usize = 768 * 1024;
const TOOL_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Clone, Debug)]
pub struct WorkspaceMediaTools {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
}

impl WorkspaceMediaTools {
    /// Only Host-local installation locations, never a workspace's cwd/PATH.
    /// An explicit override must be an absolute directory of real binaries.
    pub fn discover() -> Option<Self> {
        if let Some(directory) = std::env::var_os("ALERA_MEDIA_TOOLS_DIR") {
            return Self::from_directory(Path::new(&directory));
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(tools) = exe
                .parent()
                .and_then(|parent| Self::from_directory(&parent.join("media-tools")))
            {
                return Some(tools);
            }
        }
        #[cfg(windows)]
        {
            // Resolve the actual Scoop installation, not its process-launching
            // shim. Killing a shim would not necessarily terminate the decoder.
            let scoop = std::env::var_os("SCOOP").map(PathBuf::from).or_else(|| {
                std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("scoop"))
            });
            if let Some(tools) =
                scoop.and_then(|p| Self::from_directory(&p.join("apps/ffmpeg/current/bin")))
            {
                return Some(tools);
            }
        }
        #[cfg(unix)]
        for directory in ["/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"] {
            if let Some(tools) = Self::from_directory(Path::new(directory)) {
                return Some(tools);
            }
        }
        None
    }

    pub fn from_directory(directory: &Path) -> Option<Self> {
        if !directory.is_absolute() {
            return None;
        }
        let exe = |name: &str| -> Option<PathBuf> {
            let candidate = directory.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            let canonical = dunce::canonicalize(candidate).ok()?;
            if !canonical.is_absolute() || !canonical.is_file() {
                return None;
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if canonical.metadata().ok()?.permissions().mode() & 0o111 == 0 {
                    return None;
                }
            }
            Some(canonical)
        };
        Some(Self {
            ffmpeg: exe("ffmpeg")?,
            ffprobe: exe("ffprobe")?,
        })
    }
}

#[derive(Clone, Copy, Debug)]
struct MediaFormat {
    mime: &'static str,
    demuxer: &'static str,
    video: bool,
}

impl MediaFormat {
    fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        let (mime, demuxer, video) = match extension.as_str() {
            "mp4" => ("video/mp4", "mov", true),
            "webm" => ("video/webm", "matroska", true),
            "m4a" => ("audio/mp4", "mov", false),
            "mp3" => ("audio/mpeg", "mp3", false),
            "wav" => ("audio/wav", "wav", false),
            "ogg" => ("audio/ogg", "ogg", false),
            "flac" => ("audio/flac", "flac", false),
            _ => return None,
        };
        Some(Self {
            mime,
            demuxer,
            video,
        })
    }

    fn matches_header(self, bytes: &[u8]) -> bool {
        match self.demuxer {
            "mov" => bytes.get(4..8) == Some(b"ftyp"),
            "matroska" => bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]),
            "mp3" => {
                bytes.starts_with(b"ID3")
                    || (bytes.len() >= 4
                        && bytes[0] == 255
                        && bytes[1] & 0xe0 == 0xe0
                        && bytes[1] & 0x18 != 0x08
                        && bytes[1] & 0x06 != 0)
            }
            "wav" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE"),
            "ogg" => bytes.starts_with(b"OggS"),
            "flac" => bytes.starts_with(b"fLaC"),
            _ => false,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct WorkspaceMediaFrame {
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

#[derive(Debug)]
pub struct WorkspaceMediaInfo {
    pub mime_type: &'static str,
    pub modified_at_ms: Option<u64>,
    pub duration_ms: Option<u64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
    pub frame: Option<WorkspaceMediaFrame>,
}

fn invalid(message: &str) -> WorkspaceFileError {
    WorkspaceFileError::new(WorkspaceFileErrorKind::Unsupported, message)
}

fn changed() -> WorkspaceFileError {
    WorkspaceFileError::new(
        WorkspaceFileErrorKind::Conflict,
        "Media changed since directory listing",
    )
}

fn modified_ms(metadata: &fs::Metadata) -> Option<u64> {
    metadata
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| u64::try_from(duration.as_millis()).ok())
}

fn base_command(exe: &Path, format: MediaFormat) -> Command {
    let mut command = Command::new(exe);
    // Ignore FFREPORT, proxy variables, user config and workspace cwd.
    command.env_clear();
    crate::executable_search::protect_command(&mut command);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
        if let Some(system_root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", system_root);
        }
    }
    if let Some(parent) = exe.parent() {
        command.current_dir(parent);
    }
    command.args([
        "-hide_banner",
        "-v",
        "error",
        "-max_alloc",
        "67108864",
        "-probesize",
        "4194304",
        "-analyzeduration",
        "2000000",
        "-max_streams",
        "16",
        "-max_probe_packets",
        "512",
        "-protocol_whitelist",
        "fd",
        "-format_whitelist",
        format.demuxer,
        "-f",
        format.demuxer,
    ]);
    if format.demuxer == "mov" {
        command.args(["-enable_drefs", "0", "-use_absolute_path", "0"]);
    }
    command
}

fn input(command: &mut Command) {
    command.args(["-fd", "0", "-i", "fd:"]);
}

/// The only stdin is a cloned read-only file descriptor. Capture a bounded
/// stdout, discard stderr (which can contain media-supplied strings), and
/// always terminate/reap a stalled child. FFmpeg is a trusted installed tool,
/// not a general-purpose sandbox for hostile decoder binaries.
fn capture(
    mut command: Command,
    file: &mut fs::File,
    max_output: usize,
    deadline: Instant,
) -> Result<Vec<u8>, WorkspaceFileError> {
    if Instant::now() >= deadline {
        return Err(invalid("Media inspection timed out"));
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|_| invalid("Media seek failed"))?;
    let stdin = file
        .try_clone()
        .map_err(|_| invalid("Media handle unavailable"))?;
    let mut child = command
        .stdin(Stdio::from(stdin))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| invalid("Host media decoder unavailable"))?;
    let stdout = child.stdout.take().expect("piped decoder output");
    let reader = match thread::Builder::new()
        .name("alera-media-output".into())
        .spawn(move || {
            let mut bytes = Vec::new();
            stdout.take(max_output as u64 + 1).read_to_end(&mut bytes)?;
            Ok::<_, std::io::Error>(bytes)
        }) {
        Ok(reader) => reader,
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(invalid("Media output reader unavailable"));
        }
    };
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let bytes = reader
        .join()
        .map_err(|_| invalid("Media output reader failed"))?
        .map_err(|_| invalid("Media output read failed"))?;
    if !status.is_some_and(|status| status.success()) || bytes.len() > max_output {
        return Err(invalid(
            "Media decoder failed or exceeded inspection limits",
        ));
    }
    Ok(bytes)
}

fn bounded_int(value: Option<&Value>, maximum: u32) -> Option<u32> {
    let value = value?;
    let number = value
        .as_u64()
        .or_else(|| value.as_str()?.parse::<u64>().ok())?;
    let number = u32::try_from(number).ok()?;
    (number > 0 && number <= maximum).then_some(number)
}

fn codec(value: &Value) -> Option<String> {
    let name = value.get("codec_name")?.as_str()?;
    (!name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-'))
    .then(|| name.to_owned())
}

fn duration_ms(value: Option<&Value>) -> Option<u64> {
    let value = value?;
    let seconds = value
        .as_f64()
        .or_else(|| value.as_str()?.parse::<f64>().ok())?;
    let millis = seconds * 1000.0;
    (millis.is_finite() && millis >= 0.0 && millis <= MAX_MEDIA_DURATION_MS as f64)
        .then(|| millis.round() as u64)
}

fn parse_probe(
    bytes: &[u8],
    format: MediaFormat,
    stamp: Option<u64>,
) -> Result<(WorkspaceMediaInfo, Option<u32>), WorkspaceFileError> {
    let json: Value =
        serde_json::from_slice(bytes).map_err(|_| invalid("Invalid media metadata"))?;
    let streams = json
        .get("streams")
        .and_then(Value::as_array)
        .filter(|streams| !streams.is_empty() && streams.len() <= 16)
        .ok_or_else(|| invalid("Media stream count exceeds limits"))?;
    let video = streams.iter().find(|stream| {
        stream.get("codec_type").and_then(Value::as_str) == Some("video")
            && stream
                .pointer("/disposition/attached_pic")
                .and_then(Value::as_u64)
                != Some(1)
    });
    let audio = streams
        .iter()
        .find(|stream| stream.get("codec_type").and_then(Value::as_str) == Some("audio"));
    let (width, height, video_codec, video_index) = if format.video {
        let stream = video.ok_or_else(|| invalid("Video stream unavailable"))?;
        let width = bounded_int(stream.get("width"), 16384)
            .ok_or_else(|| invalid("Invalid video dimensions"))?;
        let height = bounded_int(stream.get("height"), 16384)
            .ok_or_else(|| invalid("Invalid video dimensions"))?;
        if u64::from(width) * u64::from(height) > 40_000_000 {
            return Err(invalid("Video dimensions exceed preview limits"));
        }
        let index = stream
            .get("index")
            .and_then(Value::as_u64)
            .filter(|index| *index < 16)
            .ok_or_else(|| invalid("Invalid video stream index"))? as u32;
        (Some(width), Some(height), codec(stream), Some(index))
    } else {
        if audio.is_none() {
            return Err(invalid("Audio stream unavailable"));
        }
        (None, None, None, None)
    };
    Ok((
        WorkspaceMediaInfo {
            mime_type: format.mime,
            modified_at_ms: stamp,
            duration_ms: duration_ms(json.pointer("/format/duration")),
            width,
            height,
            video_codec,
            audio_codec: audio.and_then(codec),
            sample_rate: audio.and_then(|stream| bounded_int(stream.get("sample_rate"), 768000)),
            channels: audio.and_then(|stream| bounded_int(stream.get("channels"), 64)),
            frame: None,
        },
        video_index,
    ))
}

fn checked_frame(bytes: Vec<u8>, edge: u32) -> Result<WorkspaceMediaFrame, WorkspaceFileError> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png);
    let mut limits = Limits::default();
    limits.max_image_width = Some(edge);
    limits.max_image_height = Some(edge);
    limits.max_alloc = Some(4 * 1024 * 1024);
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|_| invalid("Invalid video preview frame"))?;
    let mut image = DynamicImage::ImageRgba8(image.to_rgba8());
    let budget = if edge == 192 { 160 * 1024 } else { 384 * 1024 };
    loop {
        let width = image.width();
        let height = image.height();
        if width == 0 || height == 0 || width > edge || height > edge {
            return Err(invalid("Invalid video preview dimensions"));
        }
        let mut output = Cursor::new(Vec::new());
        image
            .write_to(&mut output, ImageFormat::Png)
            .map_err(|_| invalid("Video preview encode failed"))?;
        let bytes = output.into_inner();
        if bytes.len() <= budget {
            return Ok(WorkspaceMediaFrame {
                width,
                height,
                bytes,
            });
        }
        let next = width.max(height) / 2;
        if next == 0 {
            return Err(invalid("Video preview exceeds output limit"));
        }
        image = image.thumbnail(next, next);
    }
}

/// Probe one exact listed file and optionally decode its first video frame.
/// Both child invocations share one wall-clock deadline, and the file never
/// gets reopened by name by the decoder. A frame failure may leave useful
/// verified metadata. The stamp check is not a full content hash.
pub fn preview_workspace_media(
    tools: &WorkspaceMediaTools,
    root: &WorkspaceFileRoot,
    path: &str,
    expected_size: u64,
    expected_modified: Option<u64>,
    edge: u32,
) -> Result<WorkspaceMediaInfo, WorkspaceFileError> {
    if !matches!(edge, 0 | 192 | 384)
        || expected_size == 0
        || expected_size > MAX_MEDIA_SOURCE_BYTES
    {
        return Err(invalid("Media preview limits exceeded"));
    }
    let deadline = Instant::now() + TOOL_TIMEOUT;
    let (mut file, relative) = open_workspace_file_without_symlinks(root, path)?;
    let format =
        MediaFormat::from_path(&relative).ok_or_else(|| invalid("Unsupported media format"))?;
    if !format.video && edge != 0 {
        return Err(invalid("Audio previews request metadata only"));
    }
    let before = file
        .metadata()
        .map_err(|e| WorkspaceFileError::from_io(e, path))?;
    let stamp = modified_ms(&before);
    if !before.is_file()
        || before.len() != expected_size
        || expected_modified.is_some_and(|expected| Some(expected) != stamp)
    {
        return Err(changed());
    }
    let mut header = [0u8; 12];
    let count = file
        .read(&mut header)
        .map_err(|_| invalid("Media header unavailable"))?;
    if !format.matches_header(&header[..count]) {
        return Err(invalid("Media content does not match its extension"));
    }
    let mut probe = base_command(&tools.ffprobe, format);
    input(&mut probe);
    probe.args(["-show_entries",
        "format=duration:stream=index,codec_type,codec_name,width,height,sample_rate,channels:stream_disposition=attached_pic",
        "-of", "json"]);
    let bytes = capture(probe, &mut file, PROBE_BYTES, deadline)?;
    let (mut info, video_index) = parse_probe(&bytes, format, stamp)?;
    if let Some(index) = video_index.filter(|_| edge != 0) {
        let mut decoder = base_command(&tools.ffmpeg, format);
        decoder.args([
            "-nostdin",
            "-threads",
            "1",
            "-max_pixels",
            "40000000",
            "-noautorotate",
        ]);
        input(&mut decoder);
        let mapping = format!("0:{index}");
        let scale = format!("scale=w='min(iw,{edge})':h='min(ih,{edge})':force_original_aspect_ratio=decrease,setsar=1");
        decoder.args([
            "-map",
            &mapping,
            "-an",
            "-sn",
            "-dn",
            "-frames:v",
            "1",
            "-filter_threads",
            "1",
            "-vf",
            &scale,
            "-threads",
            "1",
            "-c:v",
            "png",
            "-pix_fmt",
            "rgba",
            "-f",
            "image2pipe",
            "pipe:1",
        ]);
        if let Ok(bytes) = capture(decoder, &mut file, FRAME_BYTES, deadline) {
            info.frame = checked_frame(bytes, edge).ok();
        }
    }
    let after = file
        .metadata()
        .map_err(|e| WorkspaceFileError::from_io(e, path))?;
    if before.len() != after.len() || before.modified().ok() != after.modified().ok() {
        return Err(changed());
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_validates_stream_metadata_and_ignores_attached_pictures() {
        let format = MediaFormat::from_path(Path::new("clip.MP4")).unwrap();
        let json = br#"{"streams":[{"index":0,"codec_type":"video","width":99999,"height":1,"disposition":{"attached_pic":1}},{"index":1,"codec_type":"video","codec_name":"h264","width":1920,"height":1080},{"index":2,"codec_type":"audio","codec_name":"aac","sample_rate":"48000","channels":2}],"format":{"duration":"3.125"}}"#;
        let (info, index) = parse_probe(json, format, Some(9)).unwrap();
        assert_eq!(index, Some(1));
        assert_eq!(
            (info.width, info.height, info.duration_ms),
            (Some(1920), Some(1080), Some(3125))
        );
        assert_eq!(info.video_codec.as_deref(), Some("h264"));
        assert_eq!(info.audio_codec.as_deref(), Some("aac"));
        assert_eq!((info.sample_rate, info.channels), (Some(48000), Some(2)));
        assert_eq!(info.modified_at_ms, Some(9));
        assert!(parse_probe(
            br#"{"streams":[{"index":0,"codec_type":"video","width":16000,"height":16000}]}"#,
            format,
            None
        )
        .is_err());
        assert!(parse_probe(
            br#"{"streams":[{"index":17,"codec_type":"video","width":100,"height":100}]}"#,
            format,
            None
        )
        .is_err());
        assert_eq!(duration_ms(Some(&Value::String("NaN".into()))), None);
        assert_eq!(
            codec(&serde_json::json!({"codec_name":"unexpected\ntext"})),
            None
        );
    }

    #[test]
    fn media_signatures_reject_unrelated_data() {
        for (name, bytes) in [
            ("clip.mp4", &b"\0\0\0\x20ftypisom"[..]),
            ("clip.webm", &[0x1a, 0x45, 0xdf, 0xa3][..]),
            ("track.wav", &b"RIFF\0\0\0\0WAVE"[..]),
            ("track.mp3", &b"ID3\x04"[..]),
            ("track.flac", &b"fLaC"[..]),
            ("track.ogg", &b"OggS"[..]),
        ] {
            let format = MediaFormat::from_path(Path::new(name)).unwrap();
            assert!(format.matches_header(bytes));
            assert!(!format.matches_header(b"file:///etc/passwd"));
        }
        assert!(MediaFormat::from_path(Path::new("playlist.m3u8")).is_none());
        assert!(WorkspaceMediaTools::from_directory(Path::new(".")).is_none());
    }

    #[test]
    fn real_ffmpeg_media_preview_smoke() {
        // Optional integration test; run with a trusted FFmpeg build supporting
        // the fd protocol. It creates only synthetic local media.
        let Some(directory) = std::env::var_os("ALERA_TEST_MEDIA_TOOLS_DIR") else {
            return;
        };
        let tools = WorkspaceMediaTools::from_directory(Path::new(&directory)).unwrap();
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("fixture.mp4");
        let status = Command::new(&tools.ffmpeg)
            .args([
                "-hide_banner",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x180:rate=10",
                "-t",
                "2",
                "-c:v",
                "libx264",
                "-threads",
                "1",
                "-an",
                "-y",
            ])
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success());
        let root = open_workspace_file_root(&temp.path().to_string_lossy()).unwrap();
        let metadata = fs::metadata(&path).unwrap();
        let result = preview_workspace_media(
            &tools,
            &root,
            "fixture.mp4",
            metadata.len(),
            modified_ms(&metadata),
            192,
        )
        .unwrap();
        assert_eq!(
            (result.width, result.height, result.duration_ms),
            (Some(320), Some(180), Some(2000))
        );
        assert_eq!(result.video_codec.as_deref(), Some("h264"));
        let frame = result.frame.expect("actual decoded video frame");
        assert_eq!((frame.width, frame.height), (192, 108));
        assert!(frame.bytes.len() <= 160 * 1024);
        assert_eq!(frame.bytes[25], 6);
        assert!(preview_workspace_media(
            &tools,
            &root,
            "fixture.mp4",
            metadata.len() + 1,
            None,
            192
        )
        .is_err());
        assert!(preview_workspace_media(
            &tools,
            &root,
            "fixture.mp4",
            metadata.len(),
            Some(0),
            192
        )
        .is_err());
        assert!(preview_workspace_media(
            &tools,
            &root,
            "../fixture.mp4",
            metadata.len(),
            None,
            192
        )
        .is_err());
        let audio = temp.path().join("sound.wav");
        assert!(Command::new(&tools.ffmpeg)
            .args([
                "-hide_banner",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000",
                "-t",
                "1",
                "-c:a",
                "pcm_s16le",
                "-y",
            ])
            .arg(&audio)
            .status()
            .unwrap()
            .success());
        let size = fs::metadata(&audio).unwrap().len();
        let result = preview_workspace_media(&tools, &root, "sound.wav", size, None, 0).unwrap();
        assert_eq!(
            (result.duration_ms, result.sample_rate, result.channels),
            (Some(1000), Some(48000), Some(1))
        );
        assert_eq!(result.audio_codec.as_deref(), Some("pcm_s16le"));
        assert!(result.frame.is_none());
        assert!(preview_workspace_media(&tools, &root, "sound.wav", size, None, 192).is_err());
    }
}
