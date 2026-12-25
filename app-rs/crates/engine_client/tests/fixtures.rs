//! Shared JSON fixtures from docs/rewrite/fixtures (same cases the JS tests use).

use engine_client::sandbox::repo_root;
use engine_client::thread::{build_thread, model_label, recap_of};
use engine_client::wire::{decode_message, from_hex, to_hex, FrameReader, Wire};
use serde_json::Value;

fn fixture(name: &str) -> Value {
    let p = repo_root().join("docs/rewrite/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()
}

/// Fixture value → Wire, honouring the special forms {"$undefined":true} and {"$buffer":"<hex>"}.
fn to_wire(v: &Value) -> Wire {
    if let Some(o) = v.as_object() {
        if o.get("$undefined") == Some(&Value::Bool(true)) {
            return Wire::Undefined;
        }
        if let Some(h) = o.get("$buffer").and_then(Value::as_str) {
            return Wire::Buffer(from_hex(h));
        }
    }
    if let Value::Array(a) = v {
        return Wire::Array(a.iter().map(to_wire).collect());
    }
    Wire::from_json(v)
}

#[test]
fn wire_values_encode_and_decode() {
    let f = fixture("wire-values.json");
    let cases = f["cases"].as_array().unwrap();
    assert!(cases.len() >= 20);
    for c in cases {
        let name = c["name"].as_str().unwrap();
        let w = to_wire(&c["value"]);
        let hex = c["hex"].as_str().unwrap();
        assert_eq!(to_hex(&w.to_bytes()), hex, "encode: {name}");
        let mut pos = 0;
        let back = Wire::decode(&from_hex(hex), &mut pos).unwrap();
        assert_eq!(pos, hex.len() / 2, "decode consumed all: {name}");
        assert_eq!(back, w, "decode: {name}");
    }
}

#[test]
fn wire_frame_example() {
    let f = fixture("wire-values.json");
    let hex = f["frameExample"]["hex"].as_str().unwrap();
    let header = Wire::Array(vec![Wire::Int(100), Wire::Int(0), Wire::String("sessionManager".into()), Wire::String("list".into())]);
    let bytes = engine_client::wire::frame(&engine_client::wire::encode_message(&header, &Wire::Undefined));
    assert_eq!(to_hex(&bytes), hex);

    // Byte-at-a-time and coalesced feeding both reassemble the frame.
    let raw = from_hex(hex);
    let mut r = FrameReader::default();
    for b in &raw {
        r.push(std::slice::from_ref(b));
    }
    let body = r.next_frame().expect("frame");
    let (h, d) = decode_message(&body).unwrap();
    assert_eq!(h, header);
    assert_eq!(d, Wire::Undefined);
    let mut r = FrameReader::default();
    r.push(&[raw.clone(), raw].concat());
    assert!(r.next_frame().is_some() && r.next_frame().is_some() && r.next_frame().is_none());
}

#[test]
fn negative_int_decodes_as_i32() {
    let mut pos = 0;
    assert_eq!(Wire::decode(&from_hex("06ffffffff0f"), &mut pos).unwrap(), Wire::Int(-1));
}

#[test]
fn build_thread_fixture() {
    let f = fixture("build-thread.json");
    let mut ran = 0;
    for c in f["cases"].as_array().unwrap() {
        let name = c["name"].as_str().unwrap();
        let args = c["args"].as_array().unwrap();
        let expected = &c["expected"];
        let got = match c["fn"].as_str().unwrap() {
            "buildThread" => serde_json::to_value(build_thread(args[0].as_array().unwrap())).unwrap(),
            "recapOf" => serde_json::to_value(recap_of(args[0].as_array().unwrap())).unwrap(),
            "modelLabel" => serde_json::to_value(model_label(args[0].as_str())).unwrap(),
            other => panic!("unknown fn {other}"),
        };
        assert_eq!(&got, expected, "{name}");
        ran += 1;
    }
    assert_eq!(ran, 8);
}
