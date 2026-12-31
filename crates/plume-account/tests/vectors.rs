//! The vectors of `services/account/test/vectors.json`, made by the reference in JavaScript.

use plume_account::{
    batch,
    merge::{Clock, Doc, Fields, Rec, merge},
    order, text,
};
use serde_json::Value;

fn vectors() -> Value {
    serde_json::from_str(include_str!("../../../services/account/test/vectors.json")).unwrap()
}

fn fields(v: &Value) -> Fields {
    v.as_object().unwrap().iter().map(|(k, r)| (k.clone(), (r[0].as_u64().unwrap(), r[1].clone()))).collect()
}

fn doc(v: Vec<Rec>) -> Doc {
    let mut d = Doc::default();
    v.into_iter().for_each(|r| {
        d.take(r);
    });
    d
}

fn b64(s: &str) -> Vec<u8> {
    plume_account::client::unb64(s).unwrap()
}

#[test]
fn a_batch_of_the_page_is_read_and_ours_says_the_same() {
    let v = vectors();
    let given: Vec<Rec> = v["batch"]["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| Rec { k: r["k"].as_str().unwrap().into(), n: r["n"].as_str().unwrap().into(), f: fields(&r["f"]) })
        .collect();
    let want = doc(given.clone());
    assert_eq!(doc(batch::unpack(&b64(v["batch"]["packed"].as_str().unwrap())).unwrap()), want);
    assert_eq!(doc(batch::records(v["batch"]["text"].as_str().unwrap()).unwrap()), want);
    let ours = batch::pack(&given);
    assert_eq!(ours.len(), 1);
    assert_eq!(doc(batch::unpack(&ours[0]).unwrap()), want);
    // the very same text: the page reads what this writes
    assert_eq!(serde_json::from_str::<Value>(&batch::text(&given)).unwrap(), serde_json::from_str::<Value>(v["batch"]["text"].as_str().unwrap()).unwrap());
}

#[test]
fn what_is_not_a_batch_is_refused() {
    for b in vectors()["bad"].as_array().unwrap() {
        assert!(batch::records(b.as_str().unwrap()).is_none(), "{b}");
    }
    assert_eq!(batch::unpack(&[2, 1, 1]), Err(batch::Bad::Later));
    assert_eq!(batch::unpack(&[]), Err(batch::Bad::Broken));
    assert_eq!(batch::unpack(&[1, 0xff, 0xff]), Err(batch::Bad::Broken));
    // 30 MB of blanks in 30 KB
    let mut bomb = vec![1u8];
    bomb.extend(miniz_oxide::deflate::compress_to_vec(&vec![b' '; 30 << 20], 6));
    assert_eq!(batch::unpack(&bomb), Err(batch::Bad::Broken));
}

#[test]
fn merges_clock_names_and_orders() {
    let v = vectors();
    for m in v["merges"].as_array().unwrap() {
        let (a, b, out) = (fields(&m["a"]), fields(&m["b"]), fields(&m["out"]));
        let (mut x, mut y) = (a.clone(), b.clone());
        merge(&mut x, b);
        merge(&mut y, a);
        assert_eq!((&x, &y), (&out, &out), "{}", m["what"]);
        assert!(!merge(&mut x, out), "twice changes nothing");
    }
    for c in v["clock"].as_array().unwrap() {
        assert_eq!(Clock(c["last"].as_u64().unwrap()).next(c["now"].as_u64().unwrap()), c["next"].as_u64().unwrap());
    }
    for f in v["folds"].as_array().unwrap() {
        assert_eq!(text::fold(f[0].as_str().unwrap()), f[1].as_str().unwrap());
    }
    let t = &v["tags"];
    assert_eq!(text::by_tags(t[0].as_str().unwrap(), t[1].as_str().unwrap(), t[2].as_str().unwrap()), t[3].as_str().unwrap());
    for b in v["betweens"].as_array().unwrap() {
        assert_eq!(order::between(b[0].as_str().unwrap(), b[1].as_str()), b[2].as_str().unwrap());
    }
    for r in v["runs"].as_array().unwrap() {
        let ours = order::run(r[0].as_str().unwrap(), r[1].as_str(), r[2].as_u64().unwrap() as usize, [7, 200]);
        assert_eq!(serde_json::json!(ours), r[3]);
    }
}
