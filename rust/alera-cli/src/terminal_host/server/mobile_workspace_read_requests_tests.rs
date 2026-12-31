use super::*;

#[tokio::test]
async fn image_preview_rpc_returns_scoped_reduced_png_and_rejects_unsafe_paths() {
    use super::mobile_workspace_test_fixture::register_main_workspace;
    use super::read_mobile_workspace_image_preview;
    use alera_core::runtime::RuntimeStore;
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine as _;
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("workspace");
    std::fs::create_dir(&root).unwrap();
    let path = root.join("photo.png");
    {
        let file = std::fs::File::create(&path).unwrap();
        let mut encoder = png::Encoder::new(file, 400, 200);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&vec![128; 400 * 200 * 3]).unwrap();
    }
    let size = std::fs::metadata(&path).unwrap().len();
    let store = RuntimeStore::open_for_test(&directory.path().join("runtime"))
        .await
        .unwrap();
    register_main_workspace(&store, &root).await;
    let request = json!({"workspaceId": "ws", "relativePath": "photo.png",
        "sizeBytes": size, "maxEdge": 192});
    let result = read_mobile_workspace_image_preview(&store, &request)
        .await
        .unwrap();
    assert_eq!(result["workspaceId"], "ws");
    assert_eq!(result["relativePath"], "photo.png");
    assert_eq!(result["sizeBytes"], size);
    assert_eq!(result["width"], 400);
    assert_eq!(result["height"], 200);
    assert_eq!(result["previewWidth"], 192);
    assert_eq!(result["previewHeight"], 96);
    assert_eq!(result["previewMimeType"], "image/png");
    let bytes = STANDARD
        .decode(result["bytesBase64"].as_str().unwrap())
        .unwrap();
    assert!(bytes.len() <= 160 * 1024);
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    for (key, value) in [
        ("workspaceId", json!("missing")),
        ("relativePath", json!("../photo.png")),
        ("relativePath", json!(path.to_string_lossy())),
        ("cwd", json!(root.to_string_lossy())),
        ("sizeBytes", json!(size + 1)),
        ("modifiedAtMs", json!(0)),
        ("maxEdge", json!(1024)),
    ] {
        let mut bad = request.clone();
        bad[key] = value;
        assert!(
            read_mobile_workspace_image_preview(&store, &bad)
                .await
                .is_err(),
            "{key}"
        );
    }
}
