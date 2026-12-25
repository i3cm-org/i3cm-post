//! The book of outgoing letters: from handing in to the proof of sending.

use super::*;

const DOCUMENT: &str = "dms:Document";
const TASK: &str = "tasks:Task";

/// `ready`, with `ben`, `dora` and `nobody` in the profile `member`, the module `dunning` as
/// submitter with a reminder of its own, and the document `pdf` that both read.
fn office() -> Kernel {
    let k = Kernel::ready();
    {
        let mut s = k.state.borrow_mut();
        s.put("desk", "base:Room", "root", json!({ "name": "desk" }));
        s.put("pdf", DOCUMENT, "desk", json!({ "title": "Letter" }));
        s.put("other", DOCUMENT, "desk", json!({ "title": "Other" }));
        s.put("empty", DOCUMENT, "desk", json!({ "title": "Empty" }));
        s.put("reminder", "dunning:Reminder", "desk", json!({}));
        s.contents.insert("pdf".into(), "aa".into());
        s.contents.insert("other".into(), "bb".into());
        for a in ["dunning", "club"] {
            s.put(a, "base:AgentAccount", "root", json!({ "login": a }));
        }
    }
    for a in ["ben", "dora"] {
        k.assign(a, "post:member");
    }
    for a in ["dunning", "club"] {
        k.assign(a, "post:submitter");
    }
    // what these accounts read beside the post
    k.group("staff", &["ben", "dora", "dunning", "club", "office"]);
    let read = Right {
        arts: vec!["read".into()],
        types: [DOCUMENT, "dunning:Reminder"].map(String::from).to_vec(),
        room: Some("desk".into()),
    };
    let parties = Right {
        arts: vec!["read".into()],
        types: ["base:Person", "base:Company"].map(String::from).to_vec(),
        room: Some("root".into()),
    };
    let mut k = k;
    k.profiles.insert("test:staff".into(), vec![read, parties]);
    k.assign("staff", "test:staff");
    k
}

fn one() -> Value {
    json!({ "documents": ["pdf"], "recipient": "city", "addressText": " Town Hall \n\n1 Main  Street ",
        "subject": "Objection" })
}

fn with(extra: Value) -> Value {
    let mut v = one();
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v
}

fn hand_in(k: &Kernel, account: &str, letter: Value) -> Result<Value, String> {
    k.call(account, "submit", letter)
        .map(|r| r["letters"][0].clone())
}

fn line(k: &Kernel, account: &str, letter: Value) -> String {
    hand_in(k, account, letter).unwrap()["id"]
        .as_str()
        .unwrap()
        .into()
}

fn reminder(key: &str) -> Value {
    with(json!({ "concerns": ["reminder"], "submissionKey": key }))
}

fn on(k: &Kernel, account: &str, op: &str, line: &str, extra: Value) -> Result<Value, String> {
    let mut params = extra;
    params["outgoing"] = json!(line);
    k.call(account, op, params)
}

fn state(k: &Kernel, line: &str) -> String {
    k.obj(line).attrs["state"].as_str().unwrap().into()
}

fn copy_of(k: &Kernel, line: &str) -> String {
    k.refs(line, "enclosures").remove(0)
}

fn room(k: &Kernel, line: &str) -> String {
    let c = k.refs(line, "correspondence").remove(0);
    k.refs(&c, "room").remove(0)
}

fn day(k: &Kernel, d: &str) {
    k.state.borrow_mut().today = d.into();
}

fn tend(k: &Kernel) -> Value {
    k.order_of("post:system", "tend", |h| dispatch(h, "tend", &json!({})))
        .unwrap()
}

#[test]
fn handing_in_makes_a_copy_a_line_and_a_task() {
    let k = office();
    let r = hand_in(&k, "ben", one()).unwrap();
    assert_eq!(
        (&r["created"], &r["state"]),
        (&json!(true), &json!("to_send"))
    );
    let id = r["id"].as_str().unwrap();
    let o = k.obj(id);
    assert_eq!(o.attrs["partyText"], "Building Authority");
    assert_eq!(o.attrs["addressText"], "Town Hall\n1 Main Street");
    assert_eq!(o.attrs["method"], "letter");
    assert!(!o.attrs.contains_key("number"));
    assert_eq!(o.rooms, ["post-out"]);
    assert_eq!(o.more[TASK]["role"], "post:postOffice");
    assert_eq!(k.refs(id, "sender"), ["ben"]);
    let c = copy_of(&k, id);
    assert_ne!(c, "pdf");
    assert_eq!(k.obj(&c).rooms, ["post-dispatch"]);
    assert_eq!(k.state.borrow().contents[&c], "aa");
    assert!(k.reads("office", &c));
    assert_eq!(k.obj("pdf").rooms, ["desk"]);
}

#[test]
fn whoever_lacks_the_profile_hands_in_nothing() {
    let k = office();
    assert_eq!(error_id(hand_in(&k, "nobody", one())), "post.not_permitted");
}

#[test]
fn a_letter_needs_a_readable_document_with_content() {
    let k = office();
    let give = |d: Value| hand_in(&k, "ben", with(json!({ "documents": d })));
    assert_eq!(error_id(give(json!(["empty"]))), "post.no_content");
    assert_eq!(error_id(give(json!([]))), "post.bad_params");
    assert_eq!(error_id(give(json!(["city"]))), "post.wrong_type");
    k.state
        .borrow_mut()
        .put("secret", DOCUMENT, "post-letters", json!({ "title": "x" }));
    k.state
        .borrow_mut()
        .contents
        .insert("secret".into(), "cc".into());
    assert_eq!(error_id(give(json!(["secret"]))), "object.not_found");
    assert!(k.all(OUTGOING).is_empty());
}

#[test]
fn sending_gives_no_right_to_read_the_correspondence() {
    let k = office();
    let id = line(&k, "ben", one());
    on(&k, "office", "recordSent", &id, json!({})).unwrap();
    assert!(!k.reads("ben", &copy_of(&k, &id)));
    assert!(k.reads("rita", &copy_of(&k, &id)));
}

#[test]
fn a_module_names_a_key_and_what_the_letter_belongs_to() {
    let k = office();
    for missing in ["concerns", "submissionKey"] {
        let mut v = reminder("r-1");
        v.as_object_mut().unwrap().remove(missing);
        assert_eq!(error_id(hand_in(&k, "dunning", v)), "post.bad_params");
    }
    let id = line(&k, "dunning", reminder("r-1"));
    assert_eq!(k.refs(&id, "about"), ["reminder"]);
    assert!(k.refs(&id, "sender").is_empty());
    assert!(k.reads("dunning", &id));
    assert!(!k.reads("dunning", &copy_of(&k, &id)));
}

#[test]
fn a_new_task_leaves_what_the_letter_is_about() {
    let k = office();
    // the module's account reads the reminder as well
    k.group("insiders", &["post:system"]);
    k.assign("insiders", "test:staff");
    let id = line(&k, "dunning", reminder("r-1"));
    on(&k, "office", "markPrinted", &id, json!({})).unwrap();
    on(&k, "office", "recordSent", &id, json!({})).unwrap();
    assert_eq!(k.refs(&id, "about"), ["reminder"]);
}

#[test]
fn a_person_names_no_concern() {
    let k = office();
    let r = hand_in(&k, "ben", with(json!({ "concerns": ["reminder"] })));
    assert_eq!(error_id(r), "post.bad_params");
}

#[test]
fn the_same_key_makes_no_second_letter() {
    let k = office();
    let a = line(&k, "dunning", reminder("r-1"));
    let again = hand_in(&k, "dunning", reminder("r-1")).unwrap();
    assert_eq!(
        (&again["id"], &again["created"]),
        (&json!(a), &json!(false))
    );
    // another module has keys of its own
    assert_ne!(line(&k, "club", reminder("r-1")), a);
    for other in [
        json!({ "documents": ["other"] }),
        json!({ "recipient": "smith" }),
        json!({ "addressText": "elsewhere" }),
    ] {
        let mut v = reminder("r-1");
        for (n, x) in other.as_object().unwrap() {
            v[n] = x.clone();
        }
        assert_eq!(error_id(hand_in(&k, "dunning", v)), "post.key_used");
    }
    assert_eq!(k.all(OUTGOING).len(), 2);
}

#[test]
fn a_list_goes_in_whole_or_not_at_all() {
    let k = office();
    let two = json!({ "letters": [reminder("a"), reminder("b")] });
    let r = k.call("dunning", "submit", two).unwrap();
    assert_eq!(r["letters"].as_array().unwrap().len(), 2);
    let mut bad = reminder("d");
    bad["documents"] = json!(["empty"]);
    let mixed = json!({ "letters": [reminder("c"), bad] });
    assert_eq!(
        error_id(k.call("dunning", "submit", mixed)),
        "post.no_content"
    );
    assert_eq!(k.all(OUTGOING).len(), 2);
    let many: Vec<Value> = (0..21).map(|i| reminder(&i.to_string())).collect();
    let r = k.call("dunning", "submit", json!({ "letters": many }));
    assert_eq!(error_id(r), "post.bad_params");
}

#[test]
fn a_task_that_concerns_something_the_module_cannot_read_is_taken_off() {
    let k = office();
    let id = line(&k, "ben", one());
    k.state
        .borrow_mut()
        .link("tasks:Task.concerns", &id, "reminder");
    assert!(!k.reads("post:system", "reminder"));
    on(&k, "office", "recordSent", &id, json!({})).unwrap();
    assert!(k.refs(&id, "concerns").is_empty());
    assert!(!k.obj(&id).more.contains_key(TASK));
}

#[test]
fn recording_gives_the_number_and_moves_and_freezes_the_letter() {
    let k = office();
    let id = line(&k, "ben", one());
    on(&k, "office", "markPrinted", &id, json!({})).unwrap();
    assert_eq!(k.refs(&id, "assignees"), ["office"]);
    let r = on(&k, "office", "recordSent", &id, json!({})).unwrap();
    assert_eq!(r["number"], "A-2026-0001");
    let o = k.obj(&id);
    assert_eq!(o.attrs["sentOn"], "2026-12-24");
    assert!(o.more.is_empty());
    let c = copy_of(&k, &id);
    assert_eq!(k.obj(&c).rooms, [room(&k, &id)]);
    assert!(k.state.borrow().frozen.contains(&c));
    assert!(!k.reads("office", &c));
    assert!(k.reads("office", &id));
    assert!(k.reads("rita", &id));
    // once only
    let again = on(&k, "office", "recordSent", &id, json!({}));
    assert_eq!(error_id(again), "post.wrong_state");
}

#[test]
fn only_the_office_records_and_the_day_is_not_in_the_future() {
    let k = office();
    let id = line(&k, "ben", one());
    let r = on(&k, "ben", "recordSent", &id, json!({}));
    assert_eq!(error_id(r), "post.not_permitted");
    let r = on(
        &k,
        "office",
        "recordSent",
        &id,
        json!({ "sentOn": "2026-12-25" }),
    );
    assert_eq!(error_id(r), "post.bad_params");
}

#[test]
fn a_letter_dms_works_on_is_frozen_later() {
    let k = office();
    let id = line(&k, "ben", one());
    let c = copy_of(&k, &id);
    k.state.borrow_mut().busy.insert(c.clone());
    on(&k, "office", "recordSent", &id, json!({})).unwrap();
    assert!(!k.state.borrow().frozen.contains(&c));
    assert_eq!(tend(&k)["frozen"], 0);
    k.state.borrow_mut().busy.clear();
    assert_eq!(tend(&k)["frozen"], 1);
    assert!(k.state.borrow().frozen.contains(&c));
    assert_eq!(tend(&k)["frozen"], 0);
}

#[test]
fn a_second_print_asks_first() {
    let k = office();
    let id = line(&k, "ben", one());
    on(&k, "office", "markPrinted", &id, json!({})).unwrap();
    let r = on(&k, "office", "markPrinted", &id, json!({}));
    assert_eq!(error_id(r), "post.already_printed");
    on(&k, "office", "markPrinted", &id, json!({ "again": true })).unwrap();
    assert_eq!(k.refs(&id, "printedBy"), ["office"]);
}

#[test]
fn an_unprinted_letter_is_withdrawn_without_a_trace() {
    let k = office();
    let id = line(&k, "dunning", reminder("r-1"));
    let c = copy_of(&k, &id);
    let r = on(&k, "club", "withdraw", &id, json!({}));
    assert_eq!(error_id(r), "post.not_permitted");
    let r = on(&k, "dunning", "withdraw", &id, json!({})).unwrap();
    assert_eq!(r["state"], "withdrawn");
    assert!(!k.state.borrow().objects.contains_key(&id));
    assert!(!k.state.borrow().objects.contains_key(&c));
    assert!(k.state.borrow().objects.contains_key("pdf"));
    // the key is free again
    assert_ne!(line(&k, "dunning", reminder("r-1")), id);
}

#[test]
fn a_printed_letter_is_stopped_first() {
    let k = office();
    let stopped = || {
        let id = line(&k, "ben", one());
        on(&k, "office", "markPrinted", &id, json!({})).unwrap();
        let r = on(&k, "ben", "withdraw", &id, json!({ "reason": "paid" })).unwrap();
        assert_eq!(r["state"], "stop");
        assert_eq!(k.obj(&id).more[TASK]["role"], "post:postOffice");
        id
    };
    let id = stopped();
    on(&k, "office", "sortOut", &id, json!({})).unwrap();
    assert!(k.all(OUTGOING).is_empty());
    // it had gone already
    let id = stopped();
    on(&k, "office", "recordSent", &id, json!({})).unwrap();
    assert_eq!(state(&k, &id), "sent");
    let r = on(&k, "ben", "withdraw", &id, json!({}));
    assert_eq!(error_id(r), "post.wrong_state");
}

#[test]
fn a_letter_given_back_goes_to_its_sender() {
    let k = office();
    let id = line(&k, "ben", one());
    on(
        &k,
        "office",
        "rejectLetter",
        &id,
        json!({ "reason": "no address" }),
    )
    .unwrap();
    assert_eq!(state(&k, &id), "rejected");
    assert_eq!(k.refs(&id, "assignees"), ["ben"]);
    assert_eq!(k.obj(&id).more[TASK]["role"], Value::Null);
    on(&k, "ben", "withdraw", &id, json!({})).unwrap();
    assert!(k.all(OUTGOING).is_empty());
    // a module has no task: it asks with the filter `rejected`
    let id = line(&k, "dunning", reminder("r-1"));
    on(&k, "office", "rejectLetter", &id, json!({ "reason": "x" })).unwrap();
    assert!(k.obj(&id).more.is_empty());
}

#[test]
fn everyone_finds_their_own_letters_and_no_others() {
    let k = office();
    let first = line(&k, "ben", one());
    let second = line(
        &k,
        "ben",
        with(json!({ "sender": "dora", "subject": "For Dora" })),
    );
    let mine = |who: &str, params: Value| k.call(who, "myLetters", params);
    let ids = |v: &Value| -> Vec<String> {
        let l = v["letters"].as_array().unwrap();
        l.iter()
            .map(|x| x["id"].as_str().unwrap().to_string())
            .collect()
    };
    let reason = json!({ "reason": "no address" });
    on(&k, "office", "rejectLetter", &first, reason).unwrap();
    let of_ben = mine("ben", json!({})).unwrap();
    assert_eq!(ids(&of_ben), std::slice::from_ref(&first));
    assert_eq!(of_ben["letters"][0]["state"], "rejected");
    assert_eq!(of_ben["letters"][0]["rejectedReason"], "no address");
    let handed_in = mine("ben", json!({ "handedIn": true })).unwrap();
    assert_eq!(ids(&handed_in), [second.clone(), first.clone()]);
    let next = mine("ben", json!({ "handedIn": true, "offset": 1 })).unwrap();
    assert_eq!((ids(&next), &next["total"]), (vec![first], &json!(2)));
    assert_eq!(
        ids(&mine("dora", json!({})).unwrap()),
        std::slice::from_ref(&second)
    );
    for i in 0..50 {
        line(&k, "dora", with(json!({ "subject": format!("No. {i}") })));
    }
    let page = mine("dora", json!({})).unwrap();
    assert_eq!((ids(&page).len(), &page["total"]), (50, &json!(51)));
    let rest = mine("dora", json!({ "offset": 50 })).unwrap();
    assert_eq!(ids(&rest), [second]);
    let none = mine("nobody", json!({})).unwrap();
    assert_eq!(none, json!({ "letters": [], "total": 0 }));
    let e = mine("ben", json!({ "offset": -1 })).unwrap_err();
    assert!(e.contains("post.bad_params"), "{e}");
}

#[test]
fn a_confidential_letter_never_lies_where_the_office_reads() {
    let k = office();
    let id = line(
        &k,
        "ben",
        with(json!({ "confidential": true, "topic": "Staff" })),
    );
    let c = copy_of(&k, &id);
    assert_eq!(k.obj(&c).rooms, [room(&k, &id)]);
    assert_eq!(k.obj(&id).attrs["subject"], "confidential");
    assert!(k.reads("ben", &c) && k.reads("ben", &id));
    assert!(!k.reads("office", &c));
    // never the default members
    assert!(!k.reads("rita", &c));
    assert_eq!(k.refs(&id, "assignees"), ["ben"]);
    let r = on(&k, "office", "recordSent", &id, json!({}));
    assert_eq!(error_id(r), "post.wrong_state");
    let r = on(&k, "office", "markPrinted", &id, json!({}));
    assert_eq!(error_id(r), "post.not_permitted");
    on(&k, "ben", "markPrinted", &id, json!({})).unwrap();
    assert_eq!(k.obj(&id).more[TASK]["role"], "post:postOffice");
    assert!(k.refs(&id, "assignees").is_empty());
    on(&k, "office", "recordSent", &id, json!({})).unwrap();
    assert!(k.state.borrow().frozen.contains(&c));
    assert!(!k.reads("office", &c));
}

#[test]
fn a_confidential_letter_goes_only_where_it_is_meant_to() {
    let k = office();
    let secret = |who: &str, topic: &str| {
        let v = json!({ "confidential": true, "topic": topic });
        hand_in(&k, who, with(v))
    };
    assert_eq!(error_id(secret("ben", "")), "post.bad_params");
    // the office opened this one and reads it, and so does ben
    let open = json!({ "withCompany": "city", "topic": "Plans", "members": ["office", "ben"] });
    k.call("office", "openCorrespondence", open).unwrap();
    assert_eq!(error_id(secret("ben", "Plans")), "post.topic_taken");
    assert_eq!(secret("ben", "Staff").unwrap()["opened"], true);
    assert_eq!(secret("ben", "Staff").unwrap()["opened"], false);
    // dora does not read it, and learns no more than that
    assert_eq!(error_id(secret("dora", "Staff")), "post.topic_taken");
    // a module names the person who prints it; a group cannot
    let by_module = |sender: Value, key: &str| {
        let mut v = reminder(key);
        v["confidential"] = json!(true);
        v["topic"] = json!(key);
        v["sender"] = sender;
        hand_in(&k, "dunning", v)
    };
    assert_eq!(error_id(by_module(Value::Null, "a")), "post.bad_params");
    assert_eq!(error_id(by_module(json!("staff"), "b")), "post.bad_params");
    assert!(by_module(json!("dora"), "c").is_ok());
}

#[test]
fn nobody_prepares_a_correspondence_to_read_along() {
    let k = office();
    let v = |members: Value| {
        with(
            json!({ "confidential": true, "topic": "Dismissal", "sender": "dora", "members": members }),
        )
    };
    let id = line(&k, "ben", v(json!(["ben"])));
    on(&k, "ben", "withdraw", &id, json!({})).unwrap();
    assert_eq!(
        error_id(hand_in(&k, "dora", v(json!([])))),
        "post.topic_taken"
    );
    // whoever names ben means it
    assert!(hand_in(&k, "dora", v(json!(["ben"]))).is_ok());
}

#[test]
fn only_the_office_names_who_reads_the_main_correspondence() {
    let k = office();
    let name = |who: &str, v: Value| hand_in(&k, who, with(v));
    let alone = json!({ "members": ["ben"] });
    assert_eq!(error_id(name("ben", alone.clone())), "post.bad_params");
    assert!(name("ben", json!({ "members": ["ben"], "topic": "Plans" })).is_ok());
    assert!(name("office", alone).is_ok());
}

#[test]
fn an_archive_is_no_letter_and_a_call_has_its_limit() {
    let k = office();
    k.state
        .borrow_mut()
        .contents
        .insert("empty".into(), "zip".into());
    let r = hand_in(&k, "ben", with(json!({ "documents": ["empty"] })));
    assert_eq!(error_id(r), "post.not_printable");
    let many: Vec<Value> = (0..3)
        .map(|i| {
            let mut v = reminder(&i.to_string());
            v["documents"] = json!(vec!["pdf"; 14]);
            v
        })
        .collect();
    let r = k.call("dunning", "submit", json!({ "letters": many }));
    assert_eq!(error_id(r), "post.bad_params");
}

#[test]
fn a_corrected_address_does_not_lose_the_key() {
    let k = office();
    let id = line(&k, "dunning", reminder("r-1"));
    for a in ["2 Main Street", "3 Main Street"] {
        let fix = json!({ "addressText": a });
        on(&k, "office", "correctLetter", &id, fix).unwrap();
    }
    let again = hand_in(&k, "dunning", reminder("r-1")).unwrap();
    assert_eq!(
        (&again["id"], &again["created"]),
        (&json!(id), &json!(false))
    );
}

#[test]
fn a_module_writes_neither_proofs_nor_who_sent_a_letter() {
    let k = office();
    let id = line(&k, "ben", with(json!({ "method": "messenger" })));
    on(&k, "office", "recordSent", &id, json!({})).unwrap();
    let proof = k.refs(&id, "proofs").remove(0);
    for op in [
        json!({ "op": "update", "id": proof, "types": { PROOF: { "waivedReason": "x" } } }),
        json!({ "op": "link", "reference": "post:Proof.document", "from": proof, "to": "pdf" }),
        json!({ "op": "link", "reference": "post:Outgoing.sentBy", "from": id, "to": "club" }),
        json!({ "op": "unlink", "id": id, "end": "sentBy", "target": "office" }),
    ] {
        assert_eq!(
            error_id(k.plain("club", json!([op]))),
            "post.line_reserved",
            "{op}"
        );
    }
}

#[test]
fn a_registered_letter_asks_for_its_proof() {
    let k = office();
    let id = line(&k, "ben", with(json!({ "method": "registered_drop" })));
    let sent = json!({ "trackingNumber": "RR 1" });
    on(&k, "office", "recordSent", &id, sent).unwrap();
    let proof = k.refs(&id, "proofs").remove(0);
    assert_eq!(k.obj(&proof).attrs["askOn"], "2027-01-03");
    assert_eq!(tend(&k)["asked"], 0);
    day(&k, "2027-01-03");
    assert_eq!(tend(&k)["asked"], 1);
    assert_eq!(k.obj(&id).more[TASK]["role"], "post:postOffice");
    assert_eq!(tend(&k)["asked"], 0);
    on(
        &k,
        "office",
        "fileProof",
        &id,
        json!({ "document": "other" }),
    )
    .unwrap();
    assert!(k.obj(&id).more.is_empty());
    let c = k.refs(&proof, "document").remove(0);
    assert_eq!(k.obj(&c).rooms, [room(&k, &id)]);
    assert!(k.state.borrow().frozen.contains(&c));
    assert_eq!(k.obj(&proof).attrs["receivedOn"], "2027-01-03");
    let r = on(&k, "office", "fileProof", &id, json!({ "document": "pdf" }));
    assert_eq!(error_id(r), "post.no_proof_expected");
}

#[test]
fn a_proof_may_be_waived_and_a_plain_letter_has_none() {
    let k = office();
    let id = line(&k, "ben", with(json!({ "method": "messenger" })));
    on(&k, "office", "recordSent", &id, json!({})).unwrap();
    let why = json!({ "waivedReason": "lost" });
    on(&k, "office", "fileProof", &id, why).unwrap();
    day(&k, "2027-02-01");
    assert_eq!(tend(&k)["asked"], 0);
    let id = line(&k, "ben", one());
    let r = on(
        &k,
        "office",
        "recordSent",
        &id,
        json!({ "trackingNumber": "1" }),
    );
    assert_eq!(error_id(r), "post.bad_params");
    on(&k, "office", "recordSent", &id, json!({})).unwrap();
    assert!(k.refs(&id, "proofs").is_empty());
}

#[test]
fn the_day_of_sending_is_corrected_on_the_same_day() {
    let k = office();
    let id = line(&k, "ben", with(json!({ "method": "messenger" })));
    let fix = |v: Value| on(&k, "office", "correctLetter", &id, v);
    fix(json!({ "addressText": "2 Main Street" })).unwrap();
    assert_eq!(
        error_id(fix(json!({ "sentOn": "2026-12-23" }))),
        "post.wrong_state"
    );
    on(&k, "office", "recordSent", &id, json!({})).unwrap();
    fix(json!({ "sentOn": "2026-12-23" })).unwrap();
    assert_eq!(k.obj(&id).attrs["sentOn"], "2026-12-23");
    let proof = k.refs(&id, "proofs").remove(0);
    assert_eq!(k.obj(&proof).attrs["askOn"], "2027-01-02");
    assert_eq!(
        error_id(fix(json!({ "sentOn": "2026-11-20" }))),
        "post.bad_params"
    );
    assert_eq!(
        error_id(fix(json!({ "addressText": "x" }))),
        "post.wrong_state"
    );
    day(&k, "2026-12-25");
    assert_eq!(
        error_id(fix(json!({ "sentOn": "2026-12-22" }))),
        "post.too_late"
    );
}

#[test]
fn a_voided_letter_keeps_its_number_and_frees_its_key() {
    let k = office();
    let mut v = reminder("r-1");
    v["method"] = json!("messenger");
    let id = line(&k, "dunning", v);
    on(&k, "office", "recordSent", &id, json!({})).unwrap();
    on(
        &k,
        "office",
        "voidSent",
        &id,
        json!({ "reason": "still here" }),
    )
    .unwrap();
    assert_eq!(state(&k, &id), "voided");
    assert_eq!(k.obj(&id).attrs["number"], "A-2026-0001");
    assert_eq!(k.obj(&id).attrs["sentOn"], Value::Null);
    let late = line(&k, "ben", one());
    on(&k, "office", "recordSent", &late, json!({})).unwrap();
    day(&k, "2027-02-01");
    assert_eq!(tend(&k)["asked"], 0);
    assert_ne!(line(&k, "dunning", reminder("r-1")), id);
    let r = on(&k, "office", "voidSent", &late, json!({ "reason": "x" }));
    assert_eq!(error_id(r), "post.too_late");
}

#[test]
fn nobody_writes_a_line_past_the_operations() {
    let k = office();
    let id = line(&k, "dunning", reminder("r-1"));
    let c = copy_of(&k, &id);
    let update =
        json!([{ "op": "update", "id": id, "types": { OUTGOING: { "sentOn": "2026-12-01" } } }]);
    for who in ["dunning", "admin"] {
        assert_eq!(error_id(k.plain(who, update.clone())), "post.line_reserved");
    }
    let unlink = json!([{ "op": "unlink", "id": id, "end": "enclosures", "target": c }]);
    assert_eq!(error_id(k.plain("dunning", unlink)), "post.line_reserved");
    // what the letter concerns is up to whoever handed it in
    let concerns = json!([{ "op": "unlink", "id": id, "end": "about", "target": "reminder" }]);
    assert_eq!(
        error_id(k.plain("club", concerns.clone())),
        "post.line_reserved"
    );
    k.plain("dunning", concerns).unwrap();
    let create = json!([{ "op": "create", "ref": "x", "room": "post-dispatch",
        "types": { OUTGOING: { "partyText": "x", "addressText": "x", "subject": "x", "method": "letter", "state": "to_send" } } }]);
    assert_eq!(
        error_id(k.plain("dunning", create)),
        "post.only_by_operation"
    );
}

fn sent(k: &Kernel, account: &str, letter: Value) -> String {
    let closed = letter["confidential"] == true;
    let id = line(k, account, letter);
    if closed {
        on(k, account, "markPrinted", &id, json!({})).unwrap();
    }
    on(k, "office", "recordSent", &id, json!({})).unwrap();
    id
}

fn came_back(k: &Kernel, sent: &str) -> String {
    let r = k.call("office", "noteLetter", json!({ "returnOf": sent }));
    r.unwrap()["id"].as_str().unwrap().into()
}

#[test]
fn a_letter_that_came_back_goes_to_its_sender() {
    let k = office();
    // `ben` reads the correspondence
    let id = sent(
        &k,
        "ben",
        with(json!({ "confidential": true, "topic": "Staff" })),
    );
    k.state
        .borrow_mut()
        .objects
        .get_mut(&id)
        .unwrap()
        .attrs
        .insert("sentOn".into(), json!("2026-12-23"));
    let r = came_back(&k, &id);
    let o = k.obj(&id);
    assert_eq!(o.attrs["state"], "returned");
    assert_eq!(o.attrs["returnedOn"], "2026-12-24");
    let back = k.obj(&r);
    assert_eq!(back.attrs["state"], "unconfirmed");
    assert_eq!(back.attrs["partyText"], "Building Authority");
    assert_eq!(k.refs(&r, "returnOf"), std::slice::from_ref(&id));
    assert!(back.rooms.contains(&room(&k, &id)));
    assert_eq!(k.refs(&r, "assignees"), ["ben"]);
    assert_eq!(back.more[TASK].get("role"), None);
    // it comes back only once
    let again = k.call("office", "noteLetter", json!({ "returnOf": id }));
    assert_eq!(error_id(again), "post.wrong_state");
    // the day follows the line
    let day = json!({ "incoming": r, "receivedOn": "2026-12-23" });
    k.call("office", "correctLine", day).unwrap();
    assert_eq!(k.obj(&id).attrs["returnedOn"], "2026-12-23");
    let early = json!({ "incoming": r, "receivedOn": "2026-12-22" });
    let early = k.call("office", "correctLine", early);
    assert_eq!(error_id(early), "post.before_sent");
    // the post office would read the note
    let note = json!({ "incoming": r, "note": "new address asked for" });
    let note = k.call("ben", "confirmReceipt", note);
    assert_eq!(error_id(note), "post.note_not_confidential");
    k.call("ben", "confirmReceipt", json!({ "incoming": r }))
        .unwrap();
    assert!(!k.obj(&r).more.contains_key(TASK));
    assert_eq!(state(&k, &id), "returned");
}

#[test]
fn a_returned_letter_nobody_sent_in_person_goes_to_the_correspondents() {
    let k = office();
    let id = sent(&k, "dunning", reminder("r-1"));
    let r = came_back(&k, &id);
    assert_eq!(k.obj(&r).more[TASK]["role"], "post:correspondent");
    assert!(k.refs(&r, "assignees").is_empty());
    // a sender who does not read the correspondence
    let id = sent(&k, "ben", one());
    let r = came_back(&k, &id);
    assert_eq!(k.obj(&r).more[TASK]["role"], "post:correspondent");
}

#[test]
fn undoing_the_filing_makes_a_returned_letter_sent_again() {
    let k = office();
    let id = sent(&k, "ben", one());
    let r = came_back(&k, &id);
    let undo = json!({ "incoming": r, "reason": "another letter" });
    k.call("office", "undoFiling", undo).unwrap();
    assert_eq!(state(&k, &id), "sent");
    assert!(
        k.obj(&id)
            .attrs
            .get("returnedOn")
            .is_none_or(Value::is_null)
    );
    assert!(k.refs(&r, "returnOf").is_empty());
    assert_eq!(k.obj(&r).more[TASK]["role"], "post:postOffice");
    // filed anew
    let file = json!({ "incoming": r, "returnOf": id });
    k.call("office", "fileLetter", file).unwrap();
    assert_eq!(state(&k, &id), "returned");
}

#[test]
fn only_a_sent_letter_comes_back_and_only_by_operation() {
    let k = office();
    let id = line(&k, "ben", one());
    let note = |extra: Value| {
        let mut p = json!({ "returnOf": id });
        for (key, x) in extra.as_object().unwrap() {
            p[key] = x.clone();
        }
        error_id(k.call("office", "noteLetter", p))
    };
    assert_eq!(note(json!({})), "post.wrong_state");
    assert_eq!(note(json!({ "from": "City" })), "post.bad_params");
    assert_eq!(note(json!({ "topic": "Staff" })), "post.bad_params");
    let wrong = k.call("office", "noteLetter", json!({ "returnOf": "city" }));
    assert_eq!(error_id(wrong), "post.wrong_type");
    let other = k.call("ben", "noteLetter", json!({ "returnOf": id }));
    assert_eq!(error_id(other), "post.not_permitted");
}

#[test]
fn a_scan_of_a_returned_letter_leaves_the_channel() {
    let k = office();
    let id = sent(&k, "ben", one());
    {
        let mut s = k.state.borrow_mut();
        s.put("scan-room", "base:Room", "post-scans", json!({}));
        s.put("scans", "dms:Channel", "scan-room", json!({}));
        s.link("base:Room.parent", "scan-room", "post-scans");
        s.link("dms:Channel.channelRoom", "scans", "scan-room");
        let more = &mut s.objects.get_mut("scans").unwrap().more;
        let from = json!({ "from": "2026-12-01" });
        more.insert("post:PostChannel".into(), from.as_object().unwrap().clone());
        let made = json!({ "title": "Scan", "_createdAt": "2026-12-24T07:00:00Z" });
        s.put("scan", DOCUMENT, "scan-room", made);
        s.link("dms:Document.channel", "scan", "scans");
    }
    k.order_of("post:system", "takeIn", |h| {
        dispatch(h, "takeIn", &json!({}))
    })
    .unwrap();
    let r = k.refs("scan", "incomingLetter").remove(0);
    let file = json!({ "incoming": r, "returnOf": id });
    k.call("office", "fileLetter", file).unwrap();
    assert_eq!(k.obj("scan").rooms, [room(&k, &id)]);
    assert_eq!(k.obj(&r).more[TASK]["role"], "post:correspondent");
    // a member who is not the sender ends it, with a note
    let done = json!({ "incoming": r, "note": "new address asked for" });
    k.call("rita", "confirmReceipt", done).unwrap();
    let filing = k.obj(&k.refs(&r, "filings")[0]);
    assert_eq!(filing.attrs["confirmedNote"], "new address asked for");
    // undone after it was confirmed
    let undo = json!({ "incoming": r, "reason": "another letter" });
    k.call("rita", "undoFiling", undo).unwrap();
    assert_eq!(k.obj("scan").rooms, ["scan-room"]);
    assert_eq!(state(&k, &id), "sent");
}

#[test]
fn a_closed_correspondence_takes_back_what_was_sent_from_it() {
    let k = office();
    let id = sent(&k, "ben", one());
    let c = k.refs(&id, "correspondence").remove(0);
    let closed = json!("2026-12-24");
    let mut s = k.state.borrow_mut();
    let attrs = &mut s.objects.get_mut(&c).unwrap().attrs;
    attrs.insert("closedOn".into(), closed);
    drop(s);
    // but not from before it was sent
    let early = json!({ "returnOf": id, "receivedOn": "2026-12-23" });
    let early = k.call("office", "noteLetter", early);
    assert_eq!(error_id(early), "post.before_sent");
    assert!(k.all("post:Incoming").is_empty());
    came_back(&k, &id);
    assert_eq!(state(&k, &id), "returned");
    // a returned letter is neither voided nor given another day
    let void = on(&k, "office", "voidSent", &id, json!({ "reason": "x" }));
    assert_eq!(error_id(void), "post.wrong_state");
}

#[test]
fn nobody_else_writes_what_came_back() {
    let k = office();
    let id = sent(&k, "ben", one());
    let r = came_back(&k, &id);
    let unlink = json!([{ "op": "unlink", "id": r, "end": "returnOf", "target": id }]);
    let day = json!([{ "op": "update", "id": id, "types": { OUTGOING: { "returnedOn": "2026-12-20" } } }]);
    for op in [unlink, day] {
        assert_eq!(error_id(k.plain("admin", op)), "post.line_reserved");
    }
}

#[test]
fn the_right_on_a_task_does_not_delete_the_letter() {
    let mut k = office();
    let tasks = Right {
        arts: vec!["read".into(), "delete".into()],
        types: vec![TASK.into()],
        room: Some("post-out".into()),
    };
    k.profiles.insert("test:tasks".into(), vec![tasks]);
    k.assign("club", "test:tasks");
    let id = line(&k, "ben", one());
    assert!(k.obj(&id).more.contains_key(TASK));
    k.state.borrow_mut().one_type_deletes = true;
    let gone = json!([{ "op": "delete", "id": id }]);
    refused(&k, "post.delete_reserved", |k| {
        k.plain("club", gone.clone())
    });
    // the module itself takes back what was not sent
    k.call("ben", "withdraw", json!({ "outgoing": id }))
        .unwrap();
    assert!(!k.state.borrow().objects.contains_key(&id));
}
