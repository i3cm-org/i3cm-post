//! The book of incoming letters: from the scan to the correspondence and back.

use super::*;
use crate::incoming::days;

const DOCUMENT: &str = "dms:Document";
const TASK: &str = "tasks:Task";

/// `ready`, with a post channel `scans` that `office` reads, and `ben` and `dora` to file to.
fn office() -> Kernel {
    let k = Kernel::ready();
    {
        let mut s = k.state.borrow_mut();
        s.put(
            "scan-room",
            "base:Room",
            "post-scans",
            json!({ "name": "scans" }),
        );
        s.put(
            "scans",
            "dms:Channel",
            "scan-room",
            json!({ "name": "scans" }),
        );
        s.link("base:Room.parent", "scan-room", "post-scans");
        s.link("dms:Channel.channelRoom", "scans", "scan-room");
        let from = json!({ "from": "2026-12-01" });
        let more = &mut s.objects.get_mut("scans").unwrap().more;
        more.insert("post:PostChannel".into(), from.as_object().unwrap().clone());
    }
    k
}

fn scan(k: &Kernel, id: &str) {
    let mut s = k.state.borrow_mut();
    s.put(
        id,
        DOCUMENT,
        "scan-room",
        json!({ "title": format!("Scan {id}"), "_createdAt": "2026-12-24T07:00:00Z" }),
    );
    s.link("dms:Document.channel", id, "scans");
}

fn take_in(k: &Kernel) -> u64 {
    let r = k.order_of("post:system", "takeIn", |h| {
        dispatch(h, "takeIn", &json!({}))
    });
    r.unwrap()["lines"].as_u64().unwrap()
}

/// The line of a scan taken in.
fn line(k: &Kernel, document: &str) -> String {
    scan(k, document);
    assert_eq!(take_in(k), 1);
    k.refs(document, "incomingLetter").remove(0)
}

fn state(k: &Kernel, line: &str) -> String {
    k.obj(line).attrs["state"].as_str().unwrap().into()
}

/// The role of the task a line carries.
fn role(k: &Kernel, line: &str) -> Option<String> {
    let o = k.obj(line);
    Some(o.more.get(TASK)?["role"].as_str().unwrap().into())
}

fn file(k: &Kernel, line: &str) -> Result<Value, String> {
    let to = json!({ "incoming": line, "withCompany": "city", "members": ["ben", "dora"] });
    k.call("office", "fileLetter", to)
}

fn undo(k: &Kernel, account: &str, line: &str) -> Result<Value, String> {
    let params = json!({ "incoming": line, "reason": "not ours" });
    k.call(account, "undoFiling", params)
}

#[test]
fn a_scan_gets_one_line() {
    let k = office();
    scan(&k, "a");
    scan(&k, "b");
    assert_eq!(take_in(&k), 2);
    assert_eq!(take_in(&k), 0);
    let a = k.obj(&k.refs("a", "incomingLetter")[0]);
    assert_eq!(a.attrs["number"], "E-2026-0001");
    assert_eq!(a.attrs["receivedOn"], "2026-12-24");
    assert_eq!(a.attrs["subject"], "Scan a");
    assert_eq!(a.attrs["state"], "unfiled");
    assert_eq!(a.rooms, ["post-in"]);
    assert_eq!(a.more[TASK]["role"], "post:postOffice");
    assert_eq!(
        k.obj(&k.refs("b", "incomingLetter")[0]).attrs["number"],
        "E-2026-0002"
    );
}

#[test]
fn what_is_no_letter_gets_no_line() {
    let k = office();
    scan(&k, "first");
    scan(&k, "second");
    k.state
        .borrow_mut()
        .link("dms:Document.duplicateOf", "second", "first");
    // lies in the room but came another way
    k.state.borrow_mut().put(
        "other",
        DOCUMENT,
        "scan-room",
        json!({ "title": "x", "_createdAt": "2026-12-24" }),
    );
    assert_eq!(take_in(&k), 1);
    assert!(k.refs("second", "incomingLetter").is_empty());
    assert!(k.refs("other", "incomingLetter").is_empty());
}

#[test]
fn a_channel_counts_from_its_day_on() {
    let k = office();
    scan(&k, "old");
    let day = json!("2026-11-30T23:00:00Z");
    let mut s = k.state.borrow_mut();
    let old = s.objects.get_mut("old").unwrap();
    old.attrs.insert("_createdAt".into(), day);
    drop(s);
    scan(&k, "new");
    assert_eq!(take_in(&k), 1);
    assert!(k.refs("old", "incomingLetter").is_empty());
}

#[test]
fn many_scans_take_several_runs() {
    let k = office();
    for i in 0..MAX_LINES + 3 {
        scan(&k, &format!("doc-{i:03}"));
    }
    assert_eq!(take_in(&k), MAX_LINES as u64);
    assert_eq!(take_in(&k), 3);
    assert_eq!(take_in(&k), 0);
}

#[test]
fn filing_moves_the_letter_and_the_right_to_read_it() {
    let k = office();
    let id = line(&k, "a");
    let r = file(&k, &id).unwrap();
    assert_eq!(
        (&r["opened"], &r["unconfirmed"]),
        (&json!(true), &json!(false))
    );
    let room = k
        .refs(r["correspondence"].as_str().unwrap(), "room")
        .remove(0);
    assert_eq!(k.obj("a").rooms, std::slice::from_ref(&room));
    assert_eq!(k.obj(&id).rooms, ["post-in".to_string(), room]);
    assert_eq!(k.obj(&id).attrs["partyText"], "Building Authority");
    assert_eq!((state(&k, &id).as_str(), role(&k, &id)), ("filed", None));
    assert!(k.reads("ben", "a") && k.reads("ben", &id));
    // the post office keeps the line, not the letter
    assert!(k.reads("office", &id) && !k.reads("office", "a") && !k.reads("boss", "a"));
    // loose images follow, in as many calls as it takes
    assert_eq!(k.state.borrow().aligned, ["a"]);
    let filing = k.refs(&id, "filings").remove(0);
    assert_eq!(k.refs(&filing, "filedBy"), ["office"]);
    // nothing is taken in a second time
    assert_eq!(take_in(&k), 0);
}

#[test]
fn a_letter_is_filed_once() {
    let k = office();
    let id = line(&k, "a");
    file(&k, &id).unwrap();
    refused(&k, "post.wrong_state", |k| file(k, &id));
}

#[test]
fn two_people_file_the_same_letter() {
    let k = office();
    let id = line(&k, "a");
    let l = id.clone();
    let other: Meanwhile = Rc::new(move |s| {
        let o = s.objects.get_mut(&l).unwrap();
        o.attrs.insert("state".into(), json!("filed"));
    });
    k.state.borrow_mut().meanwhile.push((id.clone(), other));
    refused(&k, "post.wrong_state", |k| file(k, &id));
    assert!(k.all(CORRESPONDENCE).is_empty());
}

#[test]
fn a_closed_correspondence_takes_no_letters() {
    let k = office();
    let c = opened(&k, &["ben"]);
    let id = line(&k, "a");
    let to = json!({ "incoming": id, "correspondence": c });
    for (day, closed) in [("2026-12-24", true), ("2026-12-25", false)] {
        let mut s = k.state.borrow_mut();
        let o = s.objects.get_mut(&c).unwrap();
        o.attrs.insert("closedOn".into(), json!(day));
        drop(s);
        if closed {
            refused(&k, "post.closed", |k| {
                k.call("office", "fileLetter", to.clone())
            });
        } else {
            k.call("office", "fileLetter", to.clone()).unwrap();
        }
    }
}

#[test]
fn only_a_member_confirms() {
    let k = office();
    let c = opened(&k, &["ben", "readers"]);
    let mut s = k.state.borrow_mut();
    let o = s.objects.get_mut(&c).unwrap();
    o.attrs.insert("confirmReceipt".into(), json!(true));
    drop(s);
    let id = line(&k, "a");
    let to = json!({ "incoming": id, "correspondence": c });
    let r = k.call("office", "fileLetter", to).unwrap();
    assert_eq!(r["unconfirmed"], true);
    assert_eq!(role(&k, &id).as_deref(), Some("post:correspondent"));
    let confirm = |who: &str| k.call(who, "confirmReceipt", json!({ "incoming": id }));
    refused(&k, "post.not_permitted", |_| confirm("office"));
    refused(&k, "object.not_found", |_| confirm("nobody"));
    confirm("rita").unwrap();
    assert_eq!((state(&k, &id).as_str(), role(&k, &id)), ("filed", None));
    let filing = k.refs(&id, "filings").remove(0);
    assert_eq!(k.refs(&filing, "confirmedBy"), ["rita"]);
    refused(&k, "post.wrong_state", |_| confirm("ben"));
}

#[test]
fn undoing_brings_the_letter_back_and_keeps_the_trace() {
    let k = office();
    let id = line(&k, "a");
    file(&k, &id).unwrap();
    undo(&k, "dora", &id).unwrap();
    assert_eq!(k.obj("a").rooms, ["scan-room"]);
    assert_eq!(k.obj(&id).rooms, ["post-in"]);
    assert!(!k.reads("ben", "a") && !k.reads("ben", &id));
    assert_eq!(state(&k, &id), "unfiled");
    assert_eq!(role(&k, &id).as_deref(), Some("post:postOffice"));
    // filed again, both steps stay in the book, and no second line appears
    assert_eq!(take_in(&k), 0);
    file(&k, &id).unwrap();
    let filings = k.refs(&id, "filings");
    assert_eq!(filings.len(), 2);
    let undone = filings
        .iter()
        .filter(|f| k.obj(f).attrs.contains_key("undoneAt"));
    assert_eq!(undone.count(), 1);
}

#[test]
fn the_post_office_undoes_only_for_a_while() {
    let k = office();
    let id = line(&k, "a");
    file(&k, &id).unwrap();
    k.state.borrow_mut().today = "2027-01-24".into();
    refused(&k, "post.too_late", |k| undo(k, "office", &id));
    refused(&k, "post.not_permitted", |k| undo(k, "boss", &id));
    k.state.borrow_mut().today = "2027-01-23".into();
    undo(&k, "office", &id).unwrap();
    file(&k, &id).unwrap();
    k.state.borrow_mut().today = "2030-01-01".into();
    undo(&k, "ben", &id).unwrap();
}

#[test]
fn a_letter_without_a_scan_is_only_noted() {
    let k = office();
    let params =
        json!({ "from": " Court  House ", "note": "personal", "receivedOn": "2026-12-23" });
    let r = k.call("office", "noteLetter", params).unwrap();
    assert_eq!(r["number"], "E-2026-0001");
    let id = r["id"].as_str().unwrap();
    assert_eq!(k.obj(id).attrs["partyText"], "Court House");
    assert_eq!((state(&k, id).as_str(), role(&k, id)), ("noted", None));
    for (from, day) in [
        ("", "2026-12-23"),
        ("x", "2026-12-25"),
        ("x", "2026-02-30"),
        ("x", "soon"),
    ] {
        refused(&k, "post.bad_params", |k| {
            k.call(
                "office",
                "noteLetter",
                json!({ "from": from, "receivedOn": day }),
            )
        });
    }
    refused(&k, "post.not_permitted", |k| {
        k.call("boss", "noteLetter", json!({ "from": "x" }))
    });
}

#[test]
fn a_line_entered_by_mistake_stays_in_the_book() {
    let k = office();
    let id = line(&k, "a");
    let void = |k: &Kernel| {
        k.call(
            "office",
            "voidLetter",
            json!({ "incoming": id, "reason": "blank" }),
        )
    };
    void(&k).unwrap();
    assert_eq!((state(&k, &id).as_str(), role(&k, &id)), ("voided", None));
    assert_eq!(k.obj(&id).more["post:Voided"]["voidedReason"], "blank");
    assert_eq!(take_in(&k), 0);
    refused(&k, "post.wrong_state", void);
    refused(&k, "post.wrong_state", |k| file(k, &id));
}

#[test]
fn the_book_keeps_its_rules_past_the_operations() {
    let k = office();
    let id = line(&k, "a");
    for field in ["state", "number", "partyText"] {
        refused(&k, "post.line_reserved", |k| {
            let values = json!({ INCOMING: { field: "filed" } });
            k.plain(
                "admin",
                json!([{ "op": "update", "id": id, "types": values }]),
            )
        });
    }
    refused(&k, "post.line_reserved", |k| {
        let op = json!({ "op": "unlink", "id": id, "end": "document", "target": "a" });
        k.plain("admin", json!([op]))
    });
    // the day on the envelope may be set right
    let day = json!({ INCOMING: { "receivedOn": "2026-12-22" } });
    k.plain("admin", json!([{ "op": "update", "id": id, "types": day }]))
        .unwrap();
    // a filing past the operations does not fit the state
    let c = opened(&k, &["ben"]);
    refused(&k, "post.filing_mismatch", |k| {
        let filing = json!({ FILING: { "filedAt": "2026-12-24T08:00:00Z" } });
        let note = json!({ INCOMING: { "note": "x" } });
        k.plain(
            "admin",
            json!([
                { "op": "create", "ref": "f", "room": "post-in", "types": filing },
                { "op": "link", "reference": "post:Filing.incoming", "from": "f", "to": id },
                { "op": "link", "reference": "post:Filing.correspondence", "from": "f", "to": c },
                { "op": "update", "id": id, "types": note },
            ]),
        )
    });
    refused(&k, "post.only_by_operation", |k| {
        let values = json!({ INCOMING: { "number": "E-1", "state": "noted" } });
        k.plain(
            "admin",
            json!([{ "op": "create", "ref": "x", "room": "post-in", "types": values }]),
        )
    });
    // nobody but the module writes lines
    refused(&k, "rights.denied", |k| {
        let values = json!({ INCOMING: { "note": "x" } });
        k.plain(
            "office",
            json!([{ "op": "update", "id": id, "types": values }]),
        )
    });
}

#[test]
fn days_are_counted_across_leap_years() {
    let between = |a: &str, b: &str| days(b).unwrap() - days(a).unwrap();
    assert_eq!(between("2027-12-31", "2028-01-01"), 1);
    assert_eq!(between("2028-02-28", "2028-03-01T10:00:00Z"), 2);
    assert_eq!(between("2027-02-28", "2027-03-01"), 1);
    assert_eq!(between("2000-01-01", "2100-01-01"), 36525);
    for bad in [
        "",
        "2027-02-29",
        "2027-13-01",
        "2027-00-10",
        "27-01-01",
        "2027/01/01",
        "äöüäöü",
    ] {
        assert_eq!(days(bad), None, "{bad}");
    }
}

#[test]
fn the_manager_makes_a_channel() {
    let k = office();
    let make = |who: &str, params: Value| k.call(who, "createChannel", params);
    for who in ["office", "ben"] {
        refused(&k, "post.not_permitted", |_| {
            make(who, json!({ "name": "Scanner" }))
        });
    }
    for params in [json!({}), json!({ "name": "x", "from": "soon" })] {
        refused(&k, "post.bad_params", |_| make("boss", params.clone()));
    }
    let r = make("boss", json!({ "name": "Scanner" })).unwrap();
    let (id, room) = (r["id"].as_str().unwrap(), r["room"].as_str().unwrap());
    assert_eq!(k.refs(room, "parent"), ["post-scans"]);
    assert_eq!(k.refs(id, "channelRoom"), [room]);
    assert_eq!(k.obj(id).more["post:PostChannel"]["from"], "2026-12-24");
    // the post office reads what arrives there, nobody else does
    let at = [room.to_string()];
    assert!(k.holds("office", "read", &[DOCUMENT], &at));
    assert!(!k.holds("ben", "read", &[DOCUMENT], &at));
}

#[test]
fn a_channel_of_dms_does_not_become_a_post_channel() {
    let k = office();
    k.state
        .borrow_mut()
        .put("other", "dms:Channel", "root", json!({ "name": "other" }));
    let mark = json!({ "op": "attach", "id": "other", "type": "post:PostChannel", "values": { "from": "2026-12-01" } });
    refused(&k, "post.only_by_operation", |k| {
        k.plain("admin", json!([mark]))
    });
}

#[test]
fn a_frozen_scan_is_not_filed() {
    let k = office();
    let id = line(&k, "a");
    k.state.borrow_mut().frozen.insert("a".into());
    refused(&k, "dms.frozen_in_channel", |k| file(k, &id));
    assert_eq!(state(&k, &id), "unfiled");
}

#[test]
fn a_letter_whose_channel_is_gone_stays_filed() {
    let k = office();
    let id = line(&k, "a");
    file(&k, &id).unwrap();
    k.state.borrow_mut().drop_refs("a", "releasedFrom", "scans");
    refused(&k, "post.channel_gone", |k| undo(k, "dora", &id));
    assert_eq!(state(&k, &id), "filed");
}

#[test]
fn a_letter_that_would_stay_readable_is_not_filed() {
    let k = office();
    let id = line(&k, "a");
    k.state.borrow_mut().kept.insert("a".into());
    refused(&k, "post.letter_stays", |k| file(k, &id));
}

#[test]
fn whoever_took_the_task_does_not_hold_up_the_letter() {
    let k = office();
    let named = |k: &Kernel, id: &str| {
        k.state
            .borrow_mut()
            .link("tasks:Task.assignees", id, "office");
    };
    let id = line(&k, "a");
    named(&k, &id);
    file(&k, &id).unwrap();
    assert!(k.refs(&id, "assignees").is_empty());
    let id = line(&k, "b");
    named(&k, &id);
    k.call(
        "office",
        "voidLetter",
        json!({ "incoming": id, "reason": "blank" }),
    )
    .unwrap();
    // handed on to the correspondents
    let id = line(&k, "c");
    named(&k, &id);
    let ask = json!({ "incoming": id, "confirmReceipt": true });
    k.call("office", "correctLine", ask).unwrap();
    assert_eq!(file(&k, &id).unwrap()["unconfirmed"], true);
    assert!(k.refs(&id, "assignees").is_empty());
}

#[test]
fn what_a_task_is_about_stays_until_the_task_is_taken_off() {
    let k = office();
    let id = line(&k, "a");
    {
        let mut s = k.state.borrow_mut();
        s.put("desk", "base:Room", "root", json!({ "name": "desk" }));
        s.put("reminder", "dunning:Reminder", "desk", json!({}));
        s.link("tasks:Task.concerns", &id, "reminder");
    }
    assert!(!k.reads("post:system", "reminder"));
    let ask = json!({ "incoming": id, "confirmReceipt": true });
    k.call("office", "correctLine", ask).unwrap();
    assert_eq!(file(&k, &id).unwrap()["unconfirmed"], true);
    assert_eq!(k.refs(&id, "concerns"), ["reminder"]);
    k.call(
        "office",
        "undoFiling",
        json!({ "incoming": id, "reason": "wrong" }),
    )
    .unwrap();
    assert_eq!(k.refs(&id, "concerns"), ["reminder"]);
    let void = json!({ "incoming": id, "reason": "blank" });
    k.call("office", "voidLetter", void).unwrap();
    assert!(k.refs(&id, "concerns").is_empty());
}

#[test]
fn the_post_office_corrects_a_line() {
    let k = office();
    let id = line(&k, "a");
    let change = |who: &str, field: &str, value: Value| {
        k.call(who, "correctLine", json!({ "incoming": id, field: value }))
    };
    change("office", "receivedOn", json!("2026-12-22")).unwrap();
    change("office", "subject", json!("Permit")).unwrap();
    assert_eq!(k.obj(&id).attrs["receivedOn"], "2026-12-22");
    assert_eq!(k.obj(&id).attrs["subject"], "Permit");
    refused(&k, "post.not_permitted", |_| {
        change("boss", "subject", json!("x"))
    });
    refused(&k, "post.bad_params", |_| {
        change("office", "receivedOn", json!("2027-01-01"))
    });
    refused(&k, "post.bad_params", |_| {
        change("office", "receivedOn", json!("2026-12-22T10:00"))
    });
    refused(&k, "post.bad_params", |_| {
        change("office", "note", json!("x"))
    });
    file(&k, &id).unwrap();
    refused(&k, "post.wrong_state", |_| {
        change("office", "confirmReceipt", json!(true))
    });
}

/// `office`, with the agent `helper` that suggests filings.
fn with_agent() -> Kernel {
    let k = office();
    let helper = json!({ "login": "helper" });
    let mut s = k.state.borrow_mut();
    s.put("helper", "base:AgentAccount", "root", helper);
    s.put("case", "dunning:Reminder", "root", json!({}));
    drop(s);
    k.assign("helper", "post:suggester");
    k
}

fn suggest(k: &Kernel, line: &str, values: Value, to: Option<&str>) -> Result<Value, String> {
    let mut ops =
        vec![json!({ "op": "attach", "id": line, "type": "post:Suggestion", "values": values })];
    ops.extend(to.map(|c| {
        json!({ "op": "link", "reference": "post:Suggestion.suggestedCorrespondence", "from": line, "to": c })
    }));
    k.plain("helper", Value::Array(ops))
}

fn suggested(k: &Kernel, line: &str) -> bool {
    k.obj(line).more.contains_key("post:Suggestion")
}

#[test]
fn an_agent_suggests_and_the_office_files() {
    let k = with_agent();
    let c = opened(&k, &["ben"]);
    let id = line(&k, "a");
    assert!(k.reads("helper", "a") && k.reads("helper", &id) && k.reads("helper", &c));
    suggest(&k, &id, json!({ "reason": "same file number" }), Some(&c)).unwrap();
    // an end the module cannot read into is emptied all the same
    let mut s = k.state.borrow_mut();
    s.link("post:Suggestion.suggestedConcerns", &id, "case");
    drop(s);
    assert_eq!(state(&k, &id), "unfiled");
    let to = json!({ "incoming": id, "correspondence": c });
    refused(&k, "post.not_permitted", |k| {
        k.call("helper", "fileLetter", to.clone())
    });
    k.call("office", "fileLetter", to).unwrap();
    assert!(!suggested(&k, &id));
    assert!(k.refs(&c, "suggestions").is_empty() && k.refs("case", "letterSuggestions").is_empty());
    // the agent keeps the line, not the letter
    assert!(!k.reads("helper", "a"));
}

#[test]
fn the_right_on_a_part_does_not_delete_the_whole() {
    let k = with_agent();
    let id = line(&k, "a");
    suggest(&k, &id, json!({ "suggestedName": "Miller" }), None).unwrap();
    k.state.borrow_mut().one_type_deletes = true;
    let gone = |who: &str, id: &str| k.plain(who, json!([{ "op": "delete", "id": id }]));
    refused(&k, "post.delete_reserved", |_| gone("helper", &id));
    // the agent still takes its suggestion back
    let back = json!([{ "op": "detach", "id": id, "type": "post:Suggestion" }]);
    k.plain("helper", back).unwrap();
    assert!(!suggested(&k, &id));

    let r = k.call("boss", "createChannel", json!({ "name": "Scanner" }));
    let channel = r.unwrap()["id"].as_str().unwrap().to_string();
    let mut s = k.state.borrow_mut();
    let more = &mut s.objects.get_mut(&channel).unwrap().more;
    more.insert("dms:RejectedCases".into(), Map::new());
    drop(s);
    refused(&k, "post.delete_reserved", |_| gone("boss", &channel));
    // without any right to delete, the answer is the same
    let c = opened(&k, &["ben"]);
    for who in ["office", "boss", "ben"] {
        refused(&k, "post.delete_reserved", |_| gone(who, &c));
    }

    // the tenant administrator may
    gone("admin", &id).unwrap();
    gone("admin", &channel).unwrap();
}

#[test]
fn a_suggestion_needs_an_open_letter_and_a_place() {
    let k = with_agent();
    let id = line(&k, "a");
    refused(&k, "post.empty_suggestion", |k| {
        suggest(k, &id, json!({ "suggestedName": " ", "reason": "?" }), None)
    });
    refused(&k, "post.bad_params", |k| {
        suggest(k, &id, json!({ "suggestedName": "x".repeat(501) }), None)
    });
    suggest(&k, &id, json!({ "suggestedName": "New Sender Ltd" }), None).unwrap();
    // the office works on with a suggestion at the line
    let day = json!({ "incoming": id, "receivedOn": "2026-12-23" });
    k.call("office", "correctLine", day).unwrap();
    assert!(suggested(&k, &id));
    file(&k, &id).unwrap();
    assert!(!suggested(&k, &id));
    refused(&k, "post.wrong_state", |k| {
        suggest(k, &id, json!({ "suggestedName": "Too Late Ltd" }), None)
    });
    // taken back, the letter is open again
    undo(&k, "office", &id).unwrap();
    suggest(&k, &id, json!({ "suggestedName": "New Sender Ltd" }), None).unwrap();
}

#[test]
fn voiding_takes_the_suggestion_off() {
    let k = with_agent();
    let id = line(&k, "a");
    suggest(&k, &id, json!({ "suggestedName": "Advertising" }), None).unwrap();
    let why = json!({ "incoming": id, "reason": "blank page" });
    k.call("office", "voidLetter", why).unwrap();
    assert!(!suggested(&k, &id));
}

#[test]
fn a_suggestion_that_lost_its_correspondence_stops_nothing() {
    let k = with_agent();
    let c = opened(&k, &["ben"]);
    let id = line(&k, "a");
    suggest(&k, &id, json!({}), Some(&c)).unwrap();
    let mut s = k.state.borrow_mut();
    s.drop_refs(&id, "suggestedCorrespondence", &c);
    s.drop_refs(&c, "suggestions", &id);
    drop(s);
    let day = json!({ "incoming": id, "receivedOn": "2026-12-23" });
    k.call("office", "correctLine", day).unwrap();
    // nor whoever writes the line without the module, such as the task at it
    let done = json!([{ "op": "update", "id": id, "types": { "tasks:Task": { "subject": "x" } } }]);
    k.plain("office", done).unwrap();
}
