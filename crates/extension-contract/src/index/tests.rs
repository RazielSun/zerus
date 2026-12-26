use crate::{
    verify_index, verify_index_history, CatalogCheckpoint, Error, ExtensionIndex, INDEX_PAGE_SIZE,
    MAX_EDITION_SPAN, MAX_INDEX_BYTES, MAX_INDEX_ITEMS, MAX_INDEX_PAGE_BYTES, MAX_INDEX_PUBLISHERS,
};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

fn key() -> SigningKey {
    let mut seed = [0; 32];
    getrandom::fill(&mut seed).unwrap();
    SigningKey::from_bytes(&seed)
}

fn public(key: &SigningKey) -> String {
    hex::encode(key.verifying_key().to_bytes())
}

fn root() -> Value {
    let empty = json!({"count":0, "pages":[]});
    json!({
        "schema":1, "kind":"zerus-extension-index", "sequence":1,
        "issuedAt":100, "expiresAt":200, "previous":"0".repeat(64),
        "publishers":[{
            "namespace":"orbit", "key":public(&key()), "sequence":4,
            "sha256":"c".repeat(64), "status":"active", "expiresAt":200,
        }],
        "offers":empty, "withdrawals":empty, "history":empty,
    })
}

fn signed(value: &Value, key: &SigningKey) -> String {
    let index = ExtensionIndex::parse(&value.to_string()).unwrap();
    let payload = index.signing_bytes(&public(key)).unwrap();
    let sig = hex::encode(key.sign(&payload).to_bytes());
    String::from_utf8(index.seal(&public(key), &sig).unwrap()).unwrap() + "\n"
}

fn checkpoint(sequence: u32, text: &str) -> CatalogCheckpoint {
    CatalogCheckpoint {
        sequence,
        sha256: Sha256::digest(text.as_bytes()).into(),
    }
}

#[test]
fn signing_binds_exact_inner_bytes_and_external_key() {
    let signer = key();
    let trusted = public(&signer);
    let text = serde_json::to_string_pretty(&root()).unwrap();
    let index = ExtensionIndex::parse(&format!(" \n{text}\t")).unwrap();
    let payload =
        format!("zerus-extension-index/v1\n{{\"publicKey\":\"{trusted}\",\"index\":{text}}}");
    assert_eq!(index.json(), text);
    assert_eq!(index.signing_bytes(&trusted).unwrap(), payload.as_bytes());
    assert!(index.signing_bytes(&"0".repeat(64)).is_err());

    let sig = hex::encode(signer.sign(payload.as_bytes()).to_bytes());
    assert!(index.seal(&trusted, &"0".repeat(128)).is_err());
    let bytes = index.seal(&trusted, &sig).unwrap();
    let file = std::str::from_utf8(&bytes).unwrap();
    let expected = format!(
        r#"{{"schema":1,"kind":"zerus-signed-extension-index","index":{text},"signature":"{sig}"}}"#
    );
    assert_eq!(file, expected);
    assert_eq!(
        verify_index(file, &trusted, 100, None).unwrap().json(),
        text
    );
    assert!(verify_index(file, &public(&key()), 100, None).is_err());
    for altered in [
        file.replacen("\n ", "\n", 1),
        file.replacen("active", "frozen", 1),
        file.replacen("signed-extension-index", "signed-catalog", 1),
        file.replacen('{', r#"{"schema":1,"#, 1),
        file.replacen('{', r#"{"publicKey":"ignored","#, 1),
    ] {
        assert!(verify_index(&altered, &trusted, 100, None).is_err());
    }
}

#[test]
fn index_key_must_be_separate_from_every_publisher_even_for_history() {
    let signer = key();
    let trusted = public(&signer);
    for status in ["active", "frozen", "retired"] {
        let mut value = root();
        let mut second = value["publishers"][0].clone();
        second["namespace"] = json!("quartz");
        second["key"] = json!(trusted);
        second["status"] = json!(status);
        value["publishers"].as_array_mut().unwrap().push(second);
        let index = ExtensionIndex::parse(&value.to_string()).unwrap();
        assert_eq!(index.signing_bytes(&trusted), Err(Error::Invalid));

        // Independently sign the exact payload to exercise admission even
        // though the native signing path already refuses this combination.
        let payload =
            format!("zerus-extension-index/v1\n{{\"publicKey\":\"{trusted}\",\"index\":{value}}}");
        let sig = hex::encode(signer.sign(payload.as_bytes()).to_bytes());
        assert_eq!(index.seal(&trusted, &sig), Err(Error::Invalid));
        let file = json!({
            "schema":1,"kind":"zerus-signed-extension-index","index":value,"signature":sig,
        })
        .to_string();
        assert!(verify_index(&file, &trusted, 100, None).is_err());
        assert!(verify_index_history(&file, &trusted, checkpoint(1, &file)).is_err());
    }
}

#[test]
fn signing_reserves_space_for_the_envelope_and_final_newline() {
    let signer = key();
    let value = root();
    let remaining = MAX_INDEX_BYTES - signed(&value, &signer).len();
    let padded = |n: usize| {
        let text = value
            .to_string()
            .replacen('{', &format!("{{{}", " ".repeat(n)), 1);
        ExtensionIndex::parse(&text)
            .unwrap()
            .signing_bytes(&public(&signer))
    };
    assert!(padded(remaining).is_ok());
    assert_eq!(padded(remaining + 1), Err(Error::Limit));
    assert_eq!(padded(remaining + 2), Err(Error::Limit));
}

#[test]
fn enrollment_current_window_and_exact_file_chain() {
    let signer = key();
    let trusted = public(&signer);
    let mut value = root();
    let first = signed(&value, &signer);
    let pin = checkpoint(1, &first);
    let index = verify_index(&first, &trusted, 100, None).unwrap();
    assert_eq!(
        (index.sequence(), index.issued_at(), index.expires_at()),
        (1, 100, 200)
    );
    assert_eq!(index.previous(), "0".repeat(64));
    assert!(verify_index(&first, &trusted, 99, None).is_err());
    assert!(verify_index(&first, &trusted, 199, Some(pin)).is_ok());
    assert!(verify_index(&first, &trusted, 200, Some(pin)).is_err());
    assert!(verify_index(first.trim_end(), &trusted, 199, Some(pin)).is_err());
    assert!(verify_index(&first, &trusted, 100, Some(checkpoint(0, &first))).is_err());

    value["sequence"] = json!(2);
    value["previous"] = json!(hex::encode(pin.sha256));
    let next = signed(&value, &signer);
    assert!(verify_index(&next, &trusted, 100, Some(pin)).is_ok());
    assert!(verify_index(&next, &trusted, 100, None).is_err());
    assert!(verify_index(&next, &trusted, 100, Some(checkpoint(1, first.trim_end()))).is_err());
    assert!(verify_index(&first, &trusted, 100, Some(checkpoint(2, &next))).is_err());
    value["sequence"] = json!(3);
    assert!(verify_index(&signed(&value, &signer), &trusted, 100, Some(pin)).is_err());
}

#[test]
fn producer_can_only_recover_the_exact_historical_checkpoint() {
    let signer = key();
    let trusted = public(&signer);
    let mut value = root();
    let first = signed(&value, &signer);
    let pin = checkpoint(1, &first);
    assert!(!verify_index_history(&first, &trusted, pin)
        .unwrap()
        .is_current(200));
    assert!(verify_index_history(&first, &trusted, checkpoint(0, &first)).is_err());
    assert!(verify_index_history(&first, &trusted, checkpoint(2, &first)).is_err());
    assert!(verify_index_history(first.trim_end(), &trusted, pin).is_err());
    assert!(verify_index_history(&first, &public(&key()), pin).is_err());
    let altered = first.replace("active", "frozen");
    assert!(verify_index_history(&altered, &trusted, checkpoint(1, &altered)).is_err());
    value["sequence"] = json!(2);
    value["previous"] = json!(hex::encode(pin.sha256));
    let next = signed(&value, &signer);
    assert!(verify_index_history(&next, &trusted, pin).is_err());
    assert!(verify_index_history(&next, &trusted, checkpoint(2, &next)).is_ok());
}

#[test]
fn roots_require_strict_objects_sorted_publishers_and_bounded_lifetimes() {
    let base = root();
    let publisher = &base["publishers"][0];
    let mut earlier = publisher.clone();
    earlier["namespace"] = json!("astro");
    let mut value = base.clone();
    value["publishers"] = json!([earlier, publisher]);
    ExtensionIndex::parse(&value.to_string()).unwrap();
    for (field, invalid) in [
        ("extra", Value::Null),
        ("kind", json!("zerus-extension-catalog")),
        ("schema", json!(2)),
        ("sequence", json!(0)),
        ("sequence", json!(2)),
        ("issuedAt", json!(0)),
        ("expiresAt", json!(100)),
        ("previous", json!("1".repeat(64))),
        ("publishers", json!([])),
        ("publishers", json!([publisher, earlier])),
        ("publishers", json!([publisher, publisher])),
        (
            "publishers",
            json!([[
                "orbit",
                publisher["key"],
                4,
                publisher["sha256"],
                200,
                "active"
            ]]),
        ),
        ("offers", json!([0, []])),
        ("offers", json!({"count":0,"pages":[],"extra":null})),
    ] {
        let mut bad = base.clone();
        bad[field] = invalid;
        assert!(ExtensionIndex::parse(&bad.to_string()).is_err(), "{bad}");
    }
    for (field, invalid) in [
        ("namespace", json!("review")),
        ("namespace", json!("zerus")),
        ("namespace", json!("studio")),
        ("namespace", json!("bad-")),
        ("key", json!("0".repeat(64))),
        ("sequence", json!(0)),
        ("sha256", json!("A".repeat(64))),
        ("status", json!("ended")),
        ("expiresAt", json!(199)),
        ("unknown", Value::Null),
    ] {
        let mut bad = base.clone();
        bad["publishers"][0][field] = invalid;
        assert!(ExtensionIndex::parse(&bad.to_string()).is_err(), "{bad}");
    }
    let text = base.to_string();
    for field in ["issuedAt", "status", "count"] {
        let name = format!(r#""{field}":"#);
        let duplicate = text.replacen(&name, &format!("{name}0,{name}"), 1);
        assert!(ExtensionIndex::parse(&duplicate).is_err());
    }
    let mut value = base;
    value["expiresAt"] = json!(100 + MAX_EDITION_SPAN);
    value["publishers"][0]["expiresAt"] = json!(101 + MAX_EDITION_SPAN);
    ExtensionIndex::parse(&value.to_string()).unwrap();
    value["expiresAt"] = json!(101 + MAX_EDITION_SPAN);
    assert!(ExtensionIndex::parse(&value.to_string()).is_err());
}

#[test]
fn bounded_page_lists_have_exact_size_and_no_repeated_hashes() {
    let hash = "a".repeat(64);
    let mut value = root();
    for invalid in [
        json!({"count":0,"pages":[hash]}),
        json!({"count":1,"pages":[]}),
        json!({"count":1,"pages":["A".repeat(64)]}),
        json!({"count":17,"pages":[hash]}),
        json!({"count":17,"pages":[hash,hash]}),
        json!({"count":16,"pages":[hash,"b".repeat(64)]}),
    ] {
        value["history"] = invalid;
        assert!(ExtensionIndex::parse(&value.to_string()).is_err());
    }
    let pages: Vec<_> = (0..MAX_INDEX_ITEMS / INDEX_PAGE_SIZE)
        .map(|p| format!("{p:064x}"))
        .collect();
    for section in ["offers", "withdrawals", "history"] {
        value[section] = json!({"count":MAX_INDEX_ITEMS,"pages":pages});
    }
    let mut publisher = value["publishers"][0].clone();
    for n in 1..MAX_INDEX_PUBLISHERS {
        publisher["namespace"] = json!(format!("unit-{n:02}"));
        value["publishers"]
            .as_array_mut()
            .unwrap()
            .push(publisher.clone());
    }
    let index = ExtensionIndex::parse(&value.to_string()).unwrap();
    assert_eq!(index.page_sha256("history", 512).unwrap(), pages[511]);
    let mut too_many = value.clone();
    too_many["publishers"]
        .as_array_mut()
        .unwrap()
        .push(publisher);
    assert_eq!(
        ExtensionIndex::parse(&too_many.to_string()).unwrap_err(),
        Error::Limit
    );
    value["withdrawals"]["count"] = json!(MAX_INDEX_ITEMS + 1);
    assert_eq!(
        ExtensionIndex::parse(&value.to_string()).unwrap_err(),
        Error::Limit
    );
    assert_eq!(
        ExtensionIndex::parse(&" ".repeat(MAX_INDEX_BYTES + 1)).unwrap_err(),
        Error::Limit
    );
}

fn notice() -> Value {
    json!({"id":"orbit.events", "version":"1.0.0", "digest":"e".repeat(64)})
}

fn offer(n: usize) -> Value {
    json!({
        "id":format!("orbit.events.item-{n}"), "version":"2.1.0","digest":format!("{n:064x}"),
        "name":"События", "description":"It's \"Café\" & Cafe\u{301} — 日本語",
    })
}

fn page(section: &str, items: Value) -> String {
    json!({"schema":1,"kind":section,"items":items}).to_string() + "\n"
}

fn check_page(section: &str, data: &[u8], count: usize) -> Result<(), Error> {
    let mut value = root();
    value[section] = json!({"count":count, "pages":[crate::digest(data)]});
    ExtensionIndex::parse(&value.to_string())?.verify_page(section, 1, data)
}

#[test]
fn page_lookup_binds_section_index_line_ending_count_and_limits() {
    let mut value = root();
    let first = page("offers", json!((0..16).map(offer).collect::<Vec<_>>()));
    let last = page("offers", json!([offer(16)]));
    let pages = [
        crate::digest(first.as_bytes()),
        crate::digest(last.as_bytes()),
    ];
    value["offers"] = json!({"count":17, "pages": pages});
    let index = ExtensionIndex::parse(&value.to_string()).unwrap();
    assert_eq!(index.page_sha256("offers", 1).unwrap(), pages[0]);
    assert_eq!(index.page_sha256("offers", 2).unwrap(), pages[1]);
    for (section, number) in [
        ("other", 1),
        ("offers", 0),
        ("offers", 3),
        ("offers", u32::MAX),
        ("history", 1),
    ] {
        assert!(index.page_sha256(section, number).is_err());
    }
    index.verify_page("offers", 1, first.as_bytes()).unwrap();
    index.verify_page("offers", 2, last.as_bytes()).unwrap();
    assert!(index.verify_page("offers", 1, last.as_bytes()).is_err());
    assert!(index
        .verify_page("offers", 2, last.trim_end().as_bytes())
        .is_err());
    assert!(check_page("withdrawals", last.as_bytes(), 1).is_err());
    assert!(check_page("offers", first.as_bytes(), 15).is_err());
    assert!(check_page("offers", last.as_bytes(), 2).is_err());
    assert!(check_page("offers", &[255], 1).is_err());
    let oversized = vec![b' '; MAX_INDEX_PAGE_BYTES + 1];
    assert_eq!(check_page("offers", &oversized, 1), Err(Error::Limit));
}

#[test]
fn previously_accepted_inactive_offers_are_auditable_and_history_is_publisher_scoped() {
    let offers = page("offers", json!([offer(1)]));
    let withdrawals = page("withdrawals", json!([notice()]));
    for status in ["frozen", "retired"] {
        let mut value = root();
        value["publishers"][0]["status"] = json!(status);
        value["publishers"][0]["expiresAt"] = json!(50);
        value["offers"] = json!({"count":1,"pages":[crate::digest(offers.as_bytes())]});
        ExtensionIndex::parse(&value.to_string())
            .unwrap()
            .verify_page("offers", 1, offers.as_bytes())
            .unwrap();
    }
    check_page("withdrawals", withdrawals.as_bytes(), 1).unwrap();
    assert!(check_page("history", page("history", json!([notice()])).as_bytes(), 1).is_err());
    let mut row = notice();
    for n in [0, 1, 4, 5] {
        row["sequence"] = json!(n);
        let history = page("history", json!([row]));
        assert_eq!(
            check_page("history", history.as_bytes(), 1).is_ok(),
            (1..=4).contains(&n)
        );
        let extra = page("withdrawals", json!([row]));
        assert!(check_page("withdrawals", extra.as_bytes(), 1).is_err());
    }
}

#[test]
fn a_matching_page_hash_does_not_authorize_bad_rows_or_syntax() {
    let valid = page("offers", json!([offer(1)]));
    for malformed in [
        valid.replacen('{', r#"{"next":0,"#, 1),
        valid.replacen('{', r#"{"schema":1,"#, 1),
        valid.replace(r#""schema":1"#, r#""schema":2"#),
        valid.replace(r#""name":"#, r#""name":"duplicate","name":"#),
        page(
            "offers",
            json!([["orbit.events", "1.0.0", "a".repeat(64), "Title", "Text"]]),
        ),
        page("offers", json!(vec![offer(1); 17])),
    ] {
        assert!(check_page("offers", malformed.as_bytes(), 1).is_err());
    }
    for (field, invalid) in [
        ("id", json!("other.events")),
        ("id", json!("orbit")),
        ("id", json!("orbit..events")),
        ("id", json!("orbit.Upper")),
        ("version", json!("1.00.0")),
        ("digest", json!("E".repeat(64))),
        ("sequence", Value::Null),
        ("name", json!("")),
        ("name", json!("ё".repeat(65))),
        ("description", json!("日".repeat(321))),
        ("description", Value::Null),
    ] {
        let mut row = offer(1);
        row[field] = invalid;
        let bad = page("offers", json!([row]));
        assert!(check_page("offers", bad.as_bytes(), 1).is_err(), "{bad}");
    }
    for text in [
        " leading",
        "trailing ",
        "a\tb",
        "a\nb",
        "a\u{202e}b",
        "a\u{2028}b",
        "# title",
        "<tag>",
        "[link]",
        "https://example.org",
        "A &lt; B",
        "__bold__",
        "~~old~~",
    ] {
        let mut row = offer(1);
        row["description"] = json!(text);
        let bad = page("offers", json!([row]));
        assert!(check_page("offers", bad.as_bytes(), 1).is_err(), "{bad}");
    }
    let mut row = offer(1);
    row["name"] = json!("ё".repeat(64));
    row["description"] = json!("日".repeat(320));
    check_page("offers", page("offers", json!([row])).as_bytes(), 1).unwrap();
}
