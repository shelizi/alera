//! Read-only desktop listing primitives shared by Classic and GPUI.
//! These do not define visibility policy or authorize filesystem operations.

use std::fs;
use std::path::Path;

/// Directory first, Unicode lowercase name second, original name last.
/// Preserve stable ties while computing the lowercase key once per row.
pub fn sort_desktop_directory_entries<T>(entries: &mut [T], key: impl Fn(&T) -> (&str, bool)) {
    if entries.len() < 128 {
        entries.sort_by_cached_key(|entry| {
            let (name, is_directory) = key(entry);
            (!is_directory, name.to_lowercase(), name.to_owned())
        });
        return;
    }

    // Borrow the original name and already-lowercase ASCII names rather
    // than allocating two owned strings per entry. The original position
    // explicitly breaks exact ties, so the indirect sort is stable.
    let mut keys: Vec<_> = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let (name, is_directory) = key(entry);
            let lower = if name
                .bytes()
                .all(|byte| byte.is_ascii() && !byte.is_ascii_uppercase())
            {
                std::borrow::Cow::Borrowed(name)
            } else {
                std::borrow::Cow::Owned(name.to_lowercase())
            };
            (!is_directory, lower, name, index)
        })
        .collect();
    keys.sort_unstable();

    // Convert the sorted borrowed keys into a destination permutation
    // before mutating entries. No row cloning or unsafe moves are needed.
    let mut destination = vec![0; keys.len()];
    for (position, (_, _, _, original)) in keys.into_iter().enumerate() {
        destination[original] = position;
    }
    for index in 0..destination.len() {
        while destination[index] != index {
            let target = destination[index];
            entries.swap(index, target);
            destination.swap(index, target);
        }
    }
}

/// Reuse Windows enumeration metadata only for ordinary non-reparse files.
/// The caller must obtain fresh path metadata for all other entries.
/// The supplier is deliberately lazy: no enumeration stat on other platforms.
pub fn reusable_desktop_enumeration_metadata(
    path: &Path,
    metadata: impl FnOnce() -> Option<fs::Metadata>,
) -> Option<fs::Metadata> {
    #[cfg(windows)]
    {
        if is_ordinary_windows_filename(path) {
            metadata().filter(reusable_windows_metadata)
        } else {
            None
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (path, metadata);
        None
    }
}

// Windows directory enumeration already carries file size, timestamps and
// attributes. Limit reuse to ordinary ASCII names; preserve the old path
// stat for device aliases, unusual Win32 names, Unicode, directories,
// symlinks and reparse points. This is listing metadata only: all actual
// reads/writes/mutations still resolve paths and obtain fresh metadata.
#[cfg(windows)]
pub fn is_ordinary_windows_filename(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    if name.is_empty()
        || name.ends_with('.')
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
    {
        return false;
    }
    let stem = name.split('.').next().unwrap_or_default();
    if ["CON", "PRN", "AUX", "NUL", "CLOCK"]
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
    {
        return false;
    }
    let bytes = stem.as_bytes();
    if bytes.len() == 4
        && (bytes[..3].eq_ignore_ascii_case(b"COM") || bytes[..3].eq_ignore_ascii_case(b"LPT"))
        && bytes[3].is_ascii_digit()
    {
        return false;
    }
    true
}

#[cfg(windows)]
fn reusable_windows_metadata(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    metadata.is_file() && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_sort_matches_previous_comparator_including_unicode_and_ties() {
        let mut rows = vec![
            ("z", false, 0),
            ("Alpha", false, 1),
            ("alpha", false, 2),
            ("中文", true, 3),
            ("A", true, 4),
            ("\u{00e9}", false, 5),
            ("\u{00c9}", false, 6),
            ("\u{0130}", false, 7),
            ("i\u{0307}", false, 8),
            ("alpha", false, 9),
            ("a", true, 10),
        ];
        let mut expected = rows.clone();
        expected.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
                .then_with(|| a.0.cmp(b.0))
        });
        sort_desktop_directory_entries(&mut rows, |row| (row.0, row.1));
        assert_eq!(rows, expected);
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct SortRow {
        name: String,
        directory: bool,
        serial: usize,
        metadata: [u64; 12],
    }

    fn sort_rows_before_borrowing(rows: &mut [SortRow]) {
        rows.sort_by_cached_key(|row| {
            (!row.directory, row.name.to_lowercase(), row.name.to_owned())
        });
    }

    fn sort_fixture(count: usize, shape: usize) -> Vec<SortRow> {
        let names = [
            "alpha",
            "ALPHA",
            "\u{00e9}",
            "\u{00c9}",
            "\u{0130}",
            "i\u{0307}",
            "\u{039f}\u{03a3}",
            "\u{03bf}\u{03c2}",
            "\u{03a3}x",
            "\u{4e2d}\u{6587}",
            "",
            "a\0b",
            "a",
            "a",
        ];
        let mut state = 0x1234_5678u64;
        (0..count)
            .map(|serial| {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                let id = (state >> 32) as usize % count.max(1);
                let name = match shape {
                    0 => format!("file-{id:08}.txt"),
                    1 => format!("File-{id:08}.TXT"),
                    2 => {
                        if id % 3 == 0 {
                            format!("File-{id:08}.txt")
                        } else {
                            format!("file-{id:08}.txt")
                        }
                    }
                    3 => format!("{}-{id:04}", names[id % names.len()]),
                    4 => names[id % names.len()].to_owned(),
                    5 => format!("file-{serial:08}.txt"),
                    _ => format!("file-{:08}.txt", count - serial),
                };
                SortRow {
                    name,
                    directory: shape != 5 && shape != 6 && id % 9 == 0,
                    serial,
                    metadata: [serial as u64; 12],
                }
            })
            .collect()
    }

    #[test]
    fn borrowed_sort_matches_cached_keys_for_wide_unicode_and_stable_ties() {
        for count in [0, 1, 2, 127, 128, 129, 1024, 4096] {
            for shape in 0..7 {
                let rows = sort_fixture(count, shape);
                let mut expected = rows.clone();
                sort_rows_before_borrowing(&mut expected);
                let mut actual = rows;
                let key_calls = std::cell::Cell::new(0);
                sort_desktop_directory_entries(&mut actual, |row| {
                    key_calls.set(key_calls.get() + 1);
                    (&row.name, row.directory)
                });
                assert_eq!(actual, expected, "count={count} shape={shape}");
                if count >= 128 {
                    assert_eq!(key_calls.get(), count);
                }
                sort_desktop_directory_entries(&mut actual, |row| (&row.name, row.directory));
                assert_eq!(actual, expected, "idempotence count={count} shape={shape}");
            }
        }
    }

    #[test]
    #[ignore = "shared desktop sort performance benchmark"]
    fn benchmark_borrowed_desktop_sort_keys() {
        use std::hint::black_box;
        use std::time::{Duration, Instant};
        for count in [128, 4000, 40000] {
            for (shape, label) in [
                (0, "lowercase"),
                (1, "uppercase"),
                (2, "mixed"),
                (3, "unicode"),
                (4, "ties"),
                (5, "sorted"),
                (6, "reverse"),
            ] {
                let fixture = sort_fixture(count, shape);
                let mut expected = fixture.clone();
                sort_rows_before_borrowing(&mut expected);
                let measure = |optimized| {
                    let mut rows = fixture.clone();
                    let start = Instant::now();
                    if optimized {
                        sort_desktop_directory_entries(black_box(&mut rows), |row| {
                            (&row.name, row.directory)
                        });
                    } else {
                        sort_rows_before_borrowing(black_box(&mut rows));
                    }
                    let elapsed = start.elapsed();
                    assert_eq!(rows, expected);
                    elapsed
                };
                measure(false);
                measure(true);
                let mut before = Vec::new();
                let mut after = Vec::new();
                for round in 0..11 {
                    for optimized in if round % 2 == 0 {
                        [false, true]
                    } else {
                        [true, false]
                    } {
                        let elapsed = measure(optimized);
                        if optimized {
                            after.push(elapsed);
                        } else {
                            before.push(elapsed);
                        }
                    }
                }
                fn median_ms(values: &mut [Duration]) -> f64 {
                    values.sort();
                    values[values.len() / 2].as_secs_f64() * 1000.0
                }
                let before = median_ms(&mut before);
                let after = median_ms(&mut after);
                println!("desktop sort rows={count} shape={label} before_ms={before:.4} after_ms={after:.4} speedup={:.3}x", before/after);
            }
        }
    }
    #[cfg(windows)]
    #[test]
    fn metadata_reuse_rejects_special_names_and_nonregular_entries() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("ordinary.txt");
        fs::write(&file, "hello").unwrap();
        let metadata =
            reusable_desktop_enumeration_metadata(&file, || fs::symlink_metadata(&file).ok())
                .unwrap();
        assert_eq!(metadata.len(), 5);
        for name in [
            "NUL.txt",
            "COM1.rs",
            "LPT9",
            "file.",
            "file name",
            "CONIN$",
            "\u{00e9}.txt",
        ] {
            assert!(
                reusable_desktop_enumeration_metadata(Path::new(name), || panic!(
                    "special names must not invoke supplier"
                ))
                .is_none(),
                "{name}"
            );
        }
        let directory = root.path().join("folder");
        fs::create_dir(&directory).unwrap();
        assert!(
            reusable_desktop_enumeration_metadata(&directory, || fs::symlink_metadata(&directory)
                .ok())
            .is_none()
        );
        assert!(reusable_desktop_enumeration_metadata(&file, || None).is_none());
    }

    #[cfg(not(windows))]
    #[test]
    fn other_platforms_keep_path_metadata_policy() {
        assert!(
            reusable_desktop_enumeration_metadata(Path::new("ordinary.txt"), || panic!(
                "supplier must remain lazy"
            ))
            .is_none()
        );
    }
}
