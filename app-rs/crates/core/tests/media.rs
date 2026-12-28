//! docs/rewrite/fixtures/chat-media.json — every case (the same ones the JS
//! tests run): classifyImageSrc, chatImageView, lightboxStep, isFenceClosed,
//! htmlDocument, toolImageUrls, textKey (MEDIA-001…MEDIA-005, MEDIA-007).

use serde_json::{json, Value};
use std::path::PathBuf;
use studio_core::html::html_document;
use studio_core::media::*;

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../docs/rewrite/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

fn classify(src: &Value, opts: &Value) -> ImageSrc {
    let extra: Vec<String> =
        opts["extraRoots"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
    let o = ImageSrcOptions { root: opts["root"].as_str(), cwd: opts["cwd"].as_str(), extra_roots: &extra };
    classify_image_src(src.as_str(), &o)
}

fn run(f: &str, a: &[Value]) -> Value {
    match f {
        "classifyImageSrc" => serde_json::to_value(classify(&a[0], &a[1])).unwrap(),
        "chatImageView" => {
            let resolved = classify(&a[0], &a[3]);
            let load = if a[5].as_bool().unwrap() { Load::Failed(a[6].as_str().map(str::to_string)) } else { Load::Pending };
            let v = image_view(a[0].as_str(), a[1].as_str(), a[2].as_str(), &resolved, a[4].as_bool().unwrap(), &load);
            serde_json::to_value(v).unwrap()
        }
        "lightboxStep" => json!(lightbox_step(a[0].as_u64().unwrap() as usize, a[1].as_u64().unwrap() as usize, a[2].as_bool().unwrap())),
        "isFenceClosed" => json!(is_fence_closed(a[0].as_str().unwrap())),
        "htmlDocument" => json!(html_document(a[0].as_str().unwrap())),
        "toolImageUrls" => json!(tool_image_urls(a[0].as_array().unwrap())),
        "textKey" => json!(text_key(a[0].as_str().unwrap())),
        other => panic!("no subject {other}"),
    }
}

#[test]
fn chat_media_fixture() {
    let fx = fixture("chat-media.json");
    let cases = fx["cases"].as_array().unwrap();
    assert!(cases.len() >= 53);
    let mut failed = Vec::new();
    for c in cases {
        let (f, name) = (c["fn"].as_str().unwrap(), c["name"].as_str().unwrap());
        let got = run(f, c["args"].as_array().unwrap());
        if got != c["expected"] {
            failed.push(format!("{f} / {name}:\n  got      {got}\n  expected {}", c["expected"]));
        }
    }
    assert!(failed.is_empty(), "{} case(s) differ:\n{}", failed.len(), failed.join("\n"));
}

#[test]
fn loaded_image_has_no_placeholder() {
    let r = ImageSrc::Remote { url: "https://x/a.png".into() };
    assert_eq!(image_view(Some("https://x/a.png"), None, None, &r, false, &Load::Loaded).placeholder, None);
}
