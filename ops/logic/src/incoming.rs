//! The book of incoming letters: lines for scans, filing a letter to a correspondence, confirming
//! its receipt, undoing a filing, and voiding a line.
//!
//! The letter lies in the room of its channel until it is filed and in the room of the
//! correspondence afterwards. The line always stays in `post-in` and lies in the room of the
//! correspondence as well while the letter is filed there. Every change of a line holds it first
//! and reads it afterwards, so two people never file the same letter twice.

use super::*;
use crate::correspondence::{self, belongs};
use crate::outgoing::OUTGOING;

pub const INCOMING: &str = "post:Incoming";
pub const FILING: &str = "post:Filing";
pub(crate) const VOIDED: &str = "post:Voided";
const SUGGESTION: &str = "post:Suggestion";
pub(crate) const DOCUMENT: &str = "dms:Document";
pub(crate) const TASK: &str = "tasks:Task";
const ROOM_IN: &str = "post-in";
const ROOM_SCANS: &str = "post-scans";
/// Whoever files letters; the role of the task "file".
pub(crate) const ROLE_OFFICE: &str = "post:postOffice";
/// The members of the correspondence; the role of the task "confirm".
const ROLE_CORRESPONDENT: &str = "post:correspondent";
/// The kind of the channels this module makes, a free word for `dms`.
const CHANNEL_KIND: &str = "letters";
/// Lines one run of `takeIn` makes; the next run goes on.
pub const MAX_LINES: usize = 20;
/// The ends that name people at a task: whoever works on it, whoever is told.
const TASK_PEOPLE: [&str; 3] = ["assignees", "editor", "escalateTo"];
/// The end that names what a task is about.
const TASK_ABOUT: [&str; 1] = ["concerns"];
const SUGGESTION_ENDS: [&str; 2] = ["suggestedCorrespondence", "suggestedConcerns"];
pub(crate) const MAX_TEXT: usize = 500;

// ---------- parameters and permission ----------

pub(crate) fn id_param<'a>(params: &'a Value, name: &str) -> Result<&'a str, String> {
    params[name]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| bad_params(name, "give the ID of an object"))
}

/// Text without surplus white space; an empty one counts as missing.
pub(crate) fn text_param(params: &Value, name: &str) -> Result<Option<String>, String> {
    let text = match &params[name] {
        Value::Null => return Ok(None),
        Value::String(s) => s.split_whitespace().collect::<Vec<_>>().join(" "),
        _ => return Err(bad_params(name, "give a text")),
    };
    if text.chars().count() > MAX_TEXT {
        return Err(bad_params(name, "give at most 500 characters"));
    }
    Ok(Some(text).filter(|t| !t.is_empty()))
}

pub(crate) fn needed(params: &Value, name: &str) -> Result<String, String> {
    text_param(params, name)?.ok_or_else(|| bad_params(name, "give a text"))
}

/// Whether the caller handles the post: whoever may open correspondences may file into them.
pub(crate) fn is_office(host: &dyn Host) -> Result<bool, String> {
    let directory = module_room(host, ROOM_DIRECTORY)?;
    host.may(&directory, "create@post:Correspondence")
}

pub(crate) fn need_office(host: &dyn Host) -> Result<(), String> {
    if is_office(host)? {
        return Ok(());
    }
    Err(error(
        "post.not_permitted",
        "only whoever handles the post does this",
        json!({}),
        "ask the tenant administrator for the profile post:postOffice",
    ))
}

// ---------- reading a line ----------

/// The line `id`, which the caller must be able to read.
fn need_line(host: &dyn Host, id: &str) -> Result<(), String> {
    match attrs(&host.get(id)?, INCOMING) {
        Some(_) => Ok(()),
        None => Err(wrong_type("incoming", id, INCOMING)),
    }
}

/// The line as the order before this one left it.
pub(crate) fn held(sys: &dyn Host, id: &str) -> Result<Value, String> {
    hold(sys, id)?;
    sys.get(id)
}

fn wrong_state(id: &str, view: &Value, hint: &str) -> String {
    error(
        "post.wrong_state",
        "the letter is not in a state that allows this",
        json!({ "id": id, "state": attr_str(view, INCOMING, "state") }),
        hint,
    )
}

fn state_is(view: &Value, states: &[&str]) -> bool {
    attr_str(view, INCOMING, "state").is_some_and(|s| states.contains(&s))
}

/// The filing that has not been undone: its ID and what it holds.
fn open_filing(sys: &dyn Host, line: &str) -> Result<Option<(String, Value)>, String> {
    for id in all_ends(sys, line, "filings")? {
        let view = sys.get(&id)?;
        if attr_str(&view, FILING, "undoneAt").is_none() {
            return Ok(Some((id, view)));
        }
    }
    Ok(None)
}

fn need_filing(sys: &dyn Host, line: &str) -> Result<(String, Value, String), String> {
    let (filing, view) = open_filing(sys, line)?.ok_or("a filed letter has no filing")?;
    let correspondence =
        one_ref(&view, "correspondence").ok_or("a filing names no correspondence")?;
    Ok((filing, view, correspondence))
}

pub(crate) fn room_of(sys: &dyn Host, correspondence: &str) -> Result<String, String> {
    one_ref(&sys.get(correspondence)?, "room")
        .ok_or_else(|| "the correspondence has no room".into())
}

fn lies_in(view: &Value, room: &str) -> bool {
    view["rooms"]
        .as_array()
        .is_some_and(|r| r.iter().any(|x| x == room))
}

/// The room where the letters of the document's channel arrive.
fn channel_room(sys: &dyn Host, document: &Value) -> Result<Option<String>, String> {
    match one_ref(document, "channel") {
        Some(channel) => Ok(one_ref(&sys.get(&channel)?, "channelRoom")),
        None => Ok(None),
    }
}

// ---------- the task at a line ----------

/// A line carries at most one task: whatever is to be done with the letter next.
enum Todo {
    File,
    Confirm,
    /// One of our own letters came back: its sender sees to it, or without one any correspondent.
    Returned(Option<String>),
    Nothing,
}

/// The operations that bring the task of a line in step. A task handed to another role loses the
/// people named at it.
fn task(id: &str, view: &Value, todo: Todo) -> Vec<Value> {
    let number = attr_str(view, INCOMING, "number").unwrap_or_default();
    let has = attrs(view, TASK).is_some();
    let (what, who) = match todo {
        Todo::File => ("File letter", None),
        Todo::Confirm => ("Confirm receipt of letter", None),
        Todo::Returned(ref who) => ("Letter came back", who.as_deref()),
        Todo::Nothing => {
            if !has {
                return vec![];
            }
            return taken_off(id);
        }
    };
    let role = match (&todo, who) {
        (_, Some(_)) => None,
        (Todo::File, None) => Some(ROLE_OFFICE),
        _ => Some(ROLE_CORRESPONDENT),
    };
    let mut values = json!({ "subject": format!("{what} {number}"), "status": "open" });
    let mut ops = vec![];
    if has {
        values["role"] = json!(role);
        ops = released(id);
        ops.push(json!({ "op": "update", "id": id, "types": { TASK: values } }));
    } else {
        if let Some(role) = role {
            values["role"] = json!(role);
        }
        ops.push(json!({ "op": "attach", "id": id, "type": TASK, "values": values }));
    }
    if let Some(who) = who {
        ops.push(
            json!({ "op": "link", "reference": "tasks:Task.assignees", "from": id, "to": who }),
        );
    }
    ops
}

/// Unlinks the people named at the task a line carries.
pub(crate) fn released(id: &str) -> Vec<Value> {
    emptied(id, TASK, &TASK_PEOPLE)
}

/// Takes the task off a line, its ends first: the kernel detaches no type whose ends are still
/// linked.
pub(crate) fn taken_off(id: &str) -> Vec<Value> {
    let mut ops = released(id);
    ops.extend(emptied(id, TASK, &TASK_ABOUT));
    ops.push(json!({ "op": "detach", "id": id, "type": TASK }));
    ops
}

/// Takes the suggestion off a line, if it carries one: once a letter is filed or voided, nobody
/// reads what was suggested.
fn suggestion_off(id: &str, view: &Value) -> Vec<Value> {
    if attrs(view, SUGGESTION).is_none() {
        return vec![];
    }
    let mut ops = emptied(id, SUGGESTION, &SUGGESTION_ENDS);
    ops.push(json!({ "op": "detach", "id": id, "type": SUGGESTION }));
    ops
}

/// Empties ends of a type at the line, also those that look empty: the view names nothing the module cannot
/// read, and unlinking an empty end changes nothing. The reference is named because another type at
/// the line may have an end of the same name.
fn emptied(id: &str, t: &str, ends: &[&str]) -> Vec<Value> {
    ends.iter()
        .map(|end| json!({ "op": "unlink", "id": id, "end": end, "reference": format!("{t}.{end}") }))
        .collect()
}

// ---------- scans ----------

/// Hook at `PostChannel`, before a create: a channel marked past `createChannel` would fill the book
/// with letters that can never be filed.
pub fn guard_channel(host: &dyn Host, _params: &Value) -> Result<Value, String> {
    if host.me() == host.carrier(SYSTEM)?.me() {
        return Ok(json!({}));
    }
    Err(error(
        "post.only_by_operation",
        "only the module makes a post channel",
        json!({}),
        "call the operation createChannel; a channel made with dms cannot become a post channel",
    ))
}

/// Operation `createChannel`: a channel for scanned letters in a room of its own below
/// `post-scans`. The module makes it itself and has `dms` adopt it, because `dms` lets documents go
/// only to the module a channel belongs to.
pub fn create_channel(host: &dyn Host, params: &Value) -> Result<Value, String> {
    let manager = match settings::config(host)? {
        Some(config) => host.may(&config, "write")?,
        None => false,
    };
    if !manager {
        return Err(error(
            "post.not_permitted",
            "only the manager of the post makes a channel",
            json!({}),
            "ask the tenant administrator for the profile post:manager",
        ));
    }
    let name = needed(params, "name")?;
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    let from = match text_param(params, "from")? {
        Some(day) if day.len() == 10 && days(&day).is_some() => day,
        Some(_) => return Err(bad_params("from", "give a day as YYYY-MM-DD")),
        None => Clock::read(sys)?.today,
    };
    let mut values = json!({ "name": name, "kind": CHANNEL_KIND, "state": "active" });
    if let Some(text) = text_param(params, "description")? {
        values["description"] = json!(text);
    }
    let scans = module_room(sys, ROOM_SCANS)?;
    let (room, channel) = (local("room"), local("channel"));
    let out = sys.order(&json!([
        { "op": "create", "ref": room, "room": scans, "types": { "base:Room": { "name": name } } },
        { "op": "link", "reference": "base:Room.parent", "from": room, "to": scans },
        { "op": "create", "ref": channel, "room": room, "types": { "dms:Channel": values, "post:PostChannel": { "from": from } } },
    ]))?;
    let (room, id) = (created(&out, &room)?, created(&out, &channel)?);
    sys.call(
        "dms:adoptChannel",
        &json!({ "id": id, "kind": CHANNEL_KIND, "name": name, "room": room }),
    )?;
    Ok(json!({ "id": id, "room": room }))
}

/// Schedule `takeIn`, as `system`: a line for each document of a post channel that has none yet
/// (named filter `toTakeIn`). A letter counts as received on the day the line is made.
pub fn take_in(sys: &dyn Host) -> Result<Value, String> {
    let today = Clock::read(sys)?.today;
    let found = sys.query(
        DOCUMENT,
        &json!({ "where": "@post:toTakeIn", "limit": MAX_LINES }),
    )?;
    let waiting: Vec<&str> = found["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| d["id"].as_str())
        .collect();
    for document in &waiting {
        let number = next_number(sys, Book::Incoming, year(&today)?)?;
        let title = attr_str(&sys.get(document)?, DOCUMENT, "title").map(String::from);
        let line = new_line(
            sys,
            json!({ "number": number, "receivedOn": today, "subject": title, "state": "unfiled" }),
            Some(document),
        )?;
        sys.order(&Value::Array(task(&line, &sys.get(&line)?, Todo::File)))?;
    }
    Ok(json!({ "lines": waiting.len() }))
}

fn new_line(sys: &dyn Host, mut values: Value, document: Option<&str>) -> Result<String, String> {
    if let Some(v) = values.as_object_mut() {
        v.retain(|_, x| !x.is_null());
    }
    let new = local("incoming");
    let mut ops =
        vec![json!({ "op": "create", "ref": new, "room": ROOM_IN, "types": { INCOMING: values } })];
    if let Some(d) = document {
        ops.push(
            json!({ "op": "link", "reference": "post:Incoming.document", "from": new, "to": d }),
        );
    }
    created(&sys.order(&Value::Array(ops))?, &new)
}

/// Operation `noteLetter`: a line for a letter that is not scanned. Nothing is left to do with it,
/// unless it is one of our own that came back.
pub fn note_letter(host: &dyn Host, params: &Value) -> Result<Value, String> {
    need_office(host)?;
    let back = returned_param(host, params)?;
    let from = match back {
        Some(_) => None,
        None => Some(needed(params, "from")?),
    };
    let (subject, note) = (text_param(params, "subject")?, text_param(params, "note")?);
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    let today = Clock::read(sys)?.today;
    let received = day_param(params, "receivedOn", &today)?.unwrap_or(today);
    let number = next_number(sys, Book::Incoming, year(&received)?)?;
    let values = json!({ "number": number, "receivedOn": received, "partyText": from,
        "subject": subject, "note": note, "state": if back.is_some() { "unfiled" } else { "noted" } });
    let id = new_line(sys, values, None)?;
    if let Some(back) = back {
        let line = sys.get(&id)?;
        file_returned(host, sys, &id, &line, &back)?;
    }
    Ok(json!({ "id": id, "number": number }))
}

// ---------- filing ----------

/// Operation `fileLetter`: the letter goes to the correspondence named, or to the one with the
/// person or company named, which is opened if there is none. With it goes the right to read it:
/// whoever handles the post keeps the line, its members read the letter.
pub fn file_letter(host: &dyn Host, params: &Value) -> Result<Value, String> {
    need_office(host)?;
    let id = id_param(params, "incoming")?;
    need_line(host, id)?;
    let back = returned_param(host, params)?;
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    // before anything is opened for a letter someone else has filed meanwhile
    let line = held(sys, id)?;
    if !state_is(&line, &["unfiled"]) {
        return Err(wrong_state(
            id,
            &line,
            "undo the filing first, then file the letter again",
        ));
    }
    if let Some(back) = back {
        return file_returned(host, sys, id, &line, &back);
    }
    let (correspondence, opened) = match &params["correspondence"] {
        Value::Null => {
            let o = correspondence::open_for(host, sys, params)?;
            (o.id, o.created)
        }
        _ => (id_param(params, "correspondence")?.to_string(), false),
    };
    file_to(host, sys, id, &line, &correspondence, None)
        .map(|confirm| json!({ "correspondence": correspondence, "opened": opened, "unconfirmed": confirm }))
}

/// The sent letter `returnOf` names, which the caller must be able to read. It says already where
/// the line belongs.
fn returned_param(host: &dyn Host, params: &Value) -> Result<Option<String>, String> {
    if params["returnOf"].is_null() {
        return Ok(None);
    }
    let id = id_param(params, "returnOf")?;
    let others = [
        "from",
        "correspondence",
        "withPerson",
        "withCompany",
        "topic",
        "members",
    ];
    if let Some(other) = others.into_iter().find(|k| !params[k].is_null()) {
        return Err(bad_params(
            other,
            "leave it out: a letter that came back goes where it was sent from",
        ));
    }
    if attrs(&host.get(id)?, OUTGOING).is_none() {
        return Err(wrong_type("returnOf", id, OUTGOING));
    }
    Ok(Some(id.into()))
}

/// Files the line of a letter of our own that came back undelivered.
fn file_returned(
    host: &dyn Host,
    sys: &dyn Host,
    id: &str,
    line: &Value,
    back: &str,
) -> Result<Value, String> {
    let sent = held(sys, back)?;
    if attr_str(&sent, OUTGOING, "state") != Some("sent") {
        return Err(error(
            "post.wrong_state",
            "the letter is not in a state that allows this",
            json!({ "id": back, "state": attr_str(&sent, OUTGOING, "state") }),
            "only a letter recorded as sent comes back, and only once",
        ));
    }
    let correspondence =
        one_ref(&sent, "correspondence").ok_or("the line names no correspondence")?;
    file_to(host, sys, id, line, &correspondence, Some((back, &sent)))?;
    Ok(json!({ "correspondence": correspondence, "opened": false, "unconfirmed": true }))
}

/// Other modules count with the day a letter came back, so it is no day before it was sent.
fn not_before_sent(sent: &Value, day: Option<&str>) -> Result<(), String> {
    let gone = attr_str(sent, OUTGOING, "sentOn");
    if day >= gone {
        return Ok(());
    }
    Err(error(
        "post.before_sent",
        "a letter does not come back before the day it was sent",
        json!({ "receivedOn": day, "sentOn": gone }),
        "correct receivedOn, or name the letter that really came back",
    ))
}

/// Files a held line to a correspondence, with the sent letter if it is one that came back. Answers
/// whether a correspondent has to confirm it.
fn file_to(
    host: &dyn Host,
    sys: &dyn Host,
    id: &str,
    line: &Value,
    correspondence: &str,
    back: Option<(&str, &Value)>,
) -> Result<bool, String> {
    let clock = Clock::read(sys)?;
    let target = sys.get(correspondence)?;
    if attrs(&target, CORRESPONDENCE).is_none() {
        return Err(wrong_type("correspondence", correspondence, CORRESPONDENCE));
    }
    match back {
        // what was sent before the correspondence was closed may still come back
        Some((_, sent)) => not_before_sent(sent, attr_str(line, INCOMING, "receivedOn"))?,
        None => refuse_closed(correspondence, &target, &clock.today)?,
    }

    let asked = |view: &Value, t: &str| {
        attrs(view, t).and_then(|a| a.get("confirmReceipt")?.as_bool()) == Some(true)
    };
    let confirm = back.is_some() || asked(line, INCOMING) || asked(&target, CORRESPONDENCE);
    let room = one_ref(&target, "room").ok_or("the correspondence has no room")?;

    let new = local("filing");
    let link = |end: &str, to: &str| json!({ "op": "link", "reference": format!("{FILING}.{end}"), "from": new, "to": to });
    let mut ops = suggestion_off(id, line);
    ops.extend([
        json!({ "op": "create", "ref": new, "room": ROOM_IN, "types": { FILING: { "filedAt": clock.now } } }),
        link("incoming", id),
        link("correspondence", correspondence),
        link("filedBy", &host.me()),
        json!({ "op": "update", "id": id, "types": { INCOMING: {
            "state": if confirm { "unconfirmed" } else { "filed" },
            "partyText": party_name(sys, &target)?,
        } } }),
        json!({ "op": "place", "id": id, "room": room }),
    ]);
    let mut todo = if confirm {
        Todo::Confirm
    } else {
        Todo::Nothing
    };
    if let Some((back, sent)) = back {
        let day = attr_str(line, INCOMING, "receivedOn").ok_or("the line has no day")?;
        ops.push(
            json!({ "op": "link", "reference": "post:Incoming.returnOf", "from": id, "to": back }),
        );
        ops.push(json!({ "op": "update", "id": back, "types": { OUTGOING: { "state": "returned", "returnedOn": day } } }));
        // a sender who does not read the correspondence could not see the letter
        let sender = match one_ref(sent, "sender") {
            Some(s) if belongs(sys, &s, &all_ends(sys, correspondence, "members")?)? => Some(s),
            _ => None,
        };
        todo = Todo::Returned(sender);
    }
    ops.extend(task(id, line, todo));
    sys.order(&Value::Array(ops))?;
    if let Some(document) = one_ref(line, "document") {
        let view = sys.get(&document)?;
        release(sys, &document, &view, &room)?;
    }
    Ok(confirm)
}

/// A closed correspondence takes no letters in either direction.
pub(crate) fn refuse_closed(id: &str, view: &Value, today: &str) -> Result<(), String> {
    if attr_str(view, CORRESPONDENCE, "closedOn").is_none_or(|d| d > today) {
        return Ok(());
    }
    Err(error(
        "post.closed",
        "the correspondence is closed and takes no new letters",
        json!({ "id": id }),
        "name another correspondence, or ask the manager of the post to open it again",
    ))
}

/// The correspondent's name without the topic.
fn party_name(sys: &dyn Host, correspondence: &Value) -> Result<String, String> {
    let party = one_ref(correspondence, "withPerson")
        .or_else(|| one_ref(correspondence, "withCompany"))
        .ok_or("the correspondence is with nobody")?;
    correspondence::name_of(&sys.get(&party)?).ok_or_else(|| "the correspondent has no name".into())
}

/// Takes a scan out of its channel into the room of a correspondence.
fn release(sys: &dyn Host, document: &str, view: &Value, room: &str) -> Result<(), String> {
    let Some(from) = channel_room(sys, view)? else {
        return relocate(sys, document, view, None, room);
    };
    let done = sys.call(
        "dms:releaseFromChannel",
        &json!({ "id": document, "room": room }),
    )?;
    align(sys, done)?;
    // the rule of `dms` that placed it there as well ends only with the order: `checkIncoming` looks again
    gone_from(sys, document, &from, true)
}

/// Lets the images and parts `dms` keeps beside a document follow it, from the answer `done` on.
fn align(sys: &dyn Host, mut done: Value) -> Result<(), String> {
    while done["more"] == true {
        done = sys.call("dms:alignRooms", &done["next"])?;
    }
    Ok(())
}

/// Whoever reads the old room would go on reading a letter that also stayed there. A placement by a
/// rule counts unless `rule_ends`: rules are applied when the order ends.
fn gone_from(sys: &dyn Host, document: &str, room: &str, rule_ends: bool) -> Result<(), String> {
    let view = sys.get(document)?;
    let stays = view["placements"]
        .as_array()
        .ok_or("the kernel names no placements")?
        .iter()
        .any(|p| p["room"] == room && !(rule_ends && p["origin"] == "rule"));
    if stays {
        return Err(letter_stays(document, room));
    }
    Ok(())
}

fn letter_stays(document: &str, room: &str) -> String {
    error(
        "post.letter_stays",
        "the letter cannot leave the room it lies in",
        json!({ "id": document, "room": room }),
        "ask the tenant administrator: another rule or a whole it is part of keeps the letter there",
    )
}

/// The room of a post channel a filed scan still lies in, if any.
fn still_in_channel(sys: &dyn Host, document: &str) -> Result<Option<String>, String> {
    let scans = module_room(sys, ROOM_SCANS)?;
    for room in sys.get(document)?["rooms"].as_array().into_iter().flatten() {
        let room = room.as_str().ok_or("a room without an ID")?;
        if one_ref(&sys.get(room)?, "parent").as_ref() == Some(&scans) {
            return Ok(Some(room.into()));
        }
    }
    Ok(None)
}

/// Takes a letter from one room to another; other rooms it lies in stay. The images and parts that
/// `dms` keeps beside it follow.
pub(crate) fn relocate(
    sys: &dyn Host,
    document: &str,
    view: &Value,
    from: Option<&str>,
    to: &str,
) -> Result<(), String> {
    let mut ops = vec![];
    if !lies_in(view, to) {
        ops.push(json!({ "op": "place", "id": document, "room": to }));
    }
    if let Some(from) = from.filter(|f| lies_in(view, f)) {
        ops.push(json!({ "op": "remove", "id": document, "room": from }));
    }
    if ops.is_empty() {
        return Ok(());
    }
    sys.order(&Value::Array(ops))?;
    align(sys, json!({ "more": true, "next": { "id": document } }))?;
    from.map_or(Ok(()), |from| gone_from(sys, document, from, false))
}

/// Operation `confirmReceipt`: a member of the correspondence has the letter. One is enough.
pub fn confirm_receipt(host: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = id_param(params, "incoming")?;
    need_line(host, id)?;
    let note = text_param(params, "note")?;
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    let line = held(sys, id)?;
    if !state_is(&line, &["unconfirmed"]) {
        return Err(wrong_state(
            id,
            &line,
            "only a letter that waits for a confirmation is confirmed",
        ));
    }
    let (filing, _, correspondence) = need_filing(sys, id)?;
    if !belongs(sys, &host.me(), &all_ends(sys, &correspondence, "members")?)? {
        return Err(error(
            "post.not_permitted",
            "only a member of the correspondence confirms the receipt",
            json!({ "id": id }),
            "ask a member of the correspondence",
        ));
    }
    let confidential = attrs(&sys.get(&correspondence)?, CORRESPONDENCE)
        .and_then(|a| a.get("confidential")?.as_bool());
    if note.is_some() && confidential == Some(true) {
        return Err(error(
            "post.note_not_confidential",
            "the post office would read the note",
            json!({ "id": id }),
            "confirm without a note and keep it in the correspondence",
        ));
    }
    let mut values = json!({ "confirmedAt": Clock::read(sys)?.now });
    if let Some(note) = note {
        values["confirmedNote"] = json!(note);
    }
    let mut ops = vec![
        json!({ "op": "update", "id": filing, "types": { FILING: values } }),
        json!({ "op": "link", "reference": "post:Filing.confirmedBy", "from": filing, "to": host.me() }),
        json!({ "op": "update", "id": id, "types": { INCOMING: { "state": "filed" } } }),
    ];
    ops.extend(task(id, &line, Todo::Nothing));
    sys.order(&Value::Array(ops))?;
    Ok(json!({ "state": "filed" }))
}

/// Operation `undoFiling`: the letter goes back to the incoming letters. A member of the
/// correspondence may always do it; whoever handles the post only in the days the settings name,
/// or they could make any old letter readable for themselves again.
pub fn undo_filing(host: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = id_param(params, "incoming")?;
    need_line(host, id)?;
    let reason = needed(params, "reason")?;
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    let line = held(sys, id)?;
    if !state_is(&line, &["unconfirmed", "filed"]) {
        return Err(wrong_state(id, &line, "only a filed letter goes back"));
    }
    let clock = Clock::read(sys)?;
    let (filing, view, correspondence) = need_filing(sys, id)?;
    if !belongs(sys, &host.me(), &all_ends(sys, &correspondence, "members")?)? {
        need_office(host)?;
        let config = sys.get(&settings::need_config(sys)?)?;
        let limit = attrs(&config, CONFIG)
            .and_then(|a| a.get("undoDays")?.as_i64())
            .ok_or("the settings name no undoDays")?;
        let filed = attr_str(&view, FILING, "filedAt")
            .and_then(days)
            .ok_or("the filing has no date")?;
        if days(&clock.now).ok_or("the kernel gave no time")? - filed > limit {
            return Err(error(
                "post.too_late",
                "the letter was filed too long ago for whoever handles the post to take it back",
                json!({ "id": id, "days": limit }),
                "ask a member of the correspondence to give the letter back",
            ));
        }
    }
    let room = room_of(sys, &correspondence)?;
    if let Some(document) = one_ref(&line, "document") {
        let letter = sys.get(&document)?;
        let channel = one_ref(&letter, "releasedFrom").ok_or_else(|| {
            error(
                "post.channel_gone",
                "the channel the letter came from is gone",
                json!({ "id": id }),
                "the letter stays in the correspondence; one of its members can add whoever has to read it",
            )
        })?;
        let done = sys.call(
            "dms:returnToChannel",
            &json!({ "id": document, "channel": channel, "from": room }),
        )?;
        align(sys, done)?;
        gone_from(sys, &document, &room, false)?;
    }
    let mut ops = vec![
        json!({ "op": "update", "id": filing, "types": { FILING: { "undoneAt": clock.now, "undoneReason": reason } } }),
        json!({ "op": "link", "reference": "post:Filing.undoneBy", "from": filing, "to": host.me() }),
        json!({ "op": "update", "id": id, "types": { INCOMING: { "state": "unfiled", "partyText": null } } }),
        json!({ "op": "remove", "id": id, "room": room }),
    ];
    if let Some(back) = one_ref(&line, "returnOf") {
        hold(sys, &back)?;
        ops.push(json!({ "op": "unlink", "id": id, "end": "returnOf", "target": back }));
        ops.push(json!({ "op": "update", "id": back, "types": { OUTGOING: { "state": "sent", "returnedOn": null } } }));
    }
    ops.extend(task(id, &line, Todo::File));
    sys.order(&Value::Array(ops))?;
    Ok(json!({ "state": "unfiled" }))
}

/// Operation `correctLine`: whoever handles the post sets the day of receipt, the subject or
/// whether this letter needs a confirmation, the last only before the letter is filed.
pub fn correct_line(host: &dyn Host, params: &Value) -> Result<Value, String> {
    need_office(host)?;
    let id = id_param(params, "incoming")?;
    need_line(host, id)?;
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    let mut values = Map::new();
    if let Some(day) = day_param(params, "receivedOn", &Clock::read(sys)?.today)? {
        values.insert("receivedOn".into(), json!(day));
    }
    if let Some(subject) = text_param(params, "subject")? {
        values.insert("subject".into(), json!(subject));
    }
    let confirm = match &params["confirmReceipt"] {
        Value::Null => None,
        Value::Bool(b) => Some(*b),
        _ => return Err(bad_params("confirmReceipt", "give true or false")),
    };
    if let Some(b) = confirm {
        values.insert("confirmReceipt".into(), json!(b));
    }
    if values.is_empty() {
        return Err(bad_params(
            "receivedOn",
            "give receivedOn, subject or confirmReceipt",
        ));
    }
    let line = held(sys, id)?;
    if state_is(&line, &["voided"]) {
        return Err(wrong_state(
            id,
            &line,
            "a line entered by mistake stays as it is",
        ));
    }
    if confirm.is_some() && !state_is(&line, &["unfiled"]) {
        return Err(wrong_state(
            id,
            &line,
            "undo the filing first, then ask for a confirmation",
        ));
    }
    let mut ops = vec![];
    if let (Some(day), Some(back)) = (values.get("receivedOn"), one_ref(&line, "returnOf")) {
        not_before_sent(&held(sys, &back)?, day.as_str())?;
        ops.push(
            json!({ "op": "update", "id": back, "types": { OUTGOING: { "returnedOn": day } } }),
        );
    }
    ops.push(json!({ "op": "update", "id": id, "types": { INCOMING: values } }));
    sys.order(&Value::Array(ops))?;
    Ok(json!({ "id": id }))
}

/// The day at `name`, which is not in the future.
pub(crate) fn day_param(params: &Value, name: &str, today: &str) -> Result<Option<String>, String> {
    let Some(day) = text_param(params, name)? else {
        return Ok(None);
    };
    if day.len() != 10 || days(&day).is_none() {
        return Err(bad_params(name, "give a day as YYYY-MM-DD"));
    }
    if day.as_str() > today {
        return Err(bad_params(name, "give a day that is not in the future"));
    }
    Ok(Some(day))
}

/// Operation `voidLetter`: a line entered by mistake. It stays in the book with its number.
pub fn void_letter(host: &dyn Host, params: &Value) -> Result<Value, String> {
    need_office(host)?;
    let id = id_param(params, "incoming")?;
    need_line(host, id)?;
    let reason = needed(params, "reason")?;
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    let line = held(sys, id)?;
    if !state_is(&line, &["unfiled", "noted"]) {
        return Err(wrong_state(id, &line, "undo the filing first"));
    }
    let mut ops = vec![
        json!({ "op": "attach", "id": id, "type": VOIDED,
            "values": { "voidedReason": reason, "voidedAt": Clock::read(sys)?.now } }),
        json!({ "op": "update", "id": id, "types": { INCOMING: { "state": "voided" } } }),
    ];
    ops.extend(suggestion_off(id, &line));
    ops.extend(task(id, &line, Todo::Nothing));
    sys.order(&Value::Array(ops))?;
    Ok(json!({ "state": "voided" }))
}

/// Hook `guardLine` (phase `before`): number, sender, state, scan and `returnOf` of a line are written by the
/// module's operations only, so that the book says what happened to the letter. The rest of a line
/// is left to the rights of the caller.
pub fn guard_line(host: &dyn Host, params: &Value) -> Result<Value, String> {
    let fixed = match &params["end"] {
        Value::Null => ["number", "partyText", "state"]
            .into_iter()
            .find(|k| params["op"]["types"][INCOMING].get(k).is_some()),
        end => end.as_str(),
    };
    let Some(field) = fixed else {
        return Ok(json!({}));
    };
    if host.me() == host.carrier(SYSTEM)?.me() {
        return Ok(json!({}));
    }
    Err(error(
        "post.line_reserved",
        "only the module changes this part of a line",
        json!({ "id": params["id"], "field": field }),
        "file, take back or void the letter with the operations of the module",
    ))
}

/// Hook `checkIncoming` (phase `transaction`), as `system`: only the module makes a line, and at
/// most one filing is not undone, exactly when the state says the letter is filed. A suggestion lies
/// only at a letter nobody has filed.
pub fn check_incoming(sys: &dyn Host, params: &Value) -> Result<Value, String> {
    for entry in params["changed"].as_array().into_iter().flatten() {
        if entry["deleted"] == true {
            continue;
        }
        let id = entry["id"].as_str().ok_or("the hook got no object")?;
        if is_foreign_create(sys, entry) {
            return Err(error(
                "post.only_by_operation",
                "only the module enters a letter in the book",
                json!({ "id": id }),
                "call the operation noteLetter, or deliver the scan to a post channel",
            ));
        }
        let mut open = 0;
        for f in all_ends(sys, id, "filings")? {
            open += usize::from(attr_str(&sys.get(&f)?, FILING, "undoneAt").is_none());
        }
        let line = sys.get(id)?;
        let filed = state_is(&line, &["unconfirmed", "filed"]);
        if open != usize::from(filed) {
            return Err(error(
                "post.filing_mismatch",
                "the state of the letter does not fit its filings",
                json!({ "id": id, "filings": open }),
                "file and take back letters with fileLetter and undoFiling",
            ));
        }
        check_suggestion(id, &line, only_ours(sys, entry))?;
        // here the placement rules have been applied
        if let Some(document) = one_ref(&line, "document").filter(|_| filed)
            && let Some(room) = still_in_channel(sys, &document)?
        {
            return Err(letter_stays(&document, &room));
        }
    }
    Ok(json!({}))
}

/// Whether nobody but the module wrote the object of an entry in the order.
fn only_ours(sys: &dyn Host, entry: &Value) -> bool {
    let me = json!(sys.me());
    match entry["by"].as_array() {
        Some(by) => by.iter().all(|x| *x == me),
        None => entry["by"] == me,
    }
}

/// What an agent or a person suggests is data they write themselves, so its form is checked here.
/// The module's own orders pass with a suggestion that has lost its correspondence meanwhile.
fn check_suggestion(id: &str, line: &Value, ours: bool) -> Result<(), String> {
    let Some(suggestion) = attrs(line, SUGGESTION) else {
        return Ok(());
    };
    if !state_is(line, &["unfiled"]) {
        return Err(wrong_state(
            id,
            line,
            "suggest only for letters nobody has filed; the filter post:toSuggest finds them",
        ));
    }
    if ours {
        return Ok(());
    }
    let text = |key: &str| suggestion.get(key).and_then(Value::as_str).unwrap_or("");
    for key in ["suggestedName", "suggestedAddress", "reason"] {
        if text(key).chars().count() > MAX_TEXT {
            return Err(bad_params(key, "give at most 500 characters"));
        }
    }
    let named = !text("suggestedName").trim().is_empty();
    if !named && one_ref(line, "suggestedCorrespondence").is_none() {
        return Err(error(
            "post.empty_suggestion",
            "the suggestion does not say where the letter belongs",
            json!({ "id": id }),
            "link suggestedCorrespondence in the same order, or give suggestedName for a sender not known yet",
        ));
    }
    Ok(())
}

// ---------- time ----------

pub(crate) struct Clock {
    /// Now, RFC 3339 in UTC.
    pub now: String,
    /// The day in the tenant's time zone.
    pub today: String,
}

impl Clock {
    pub fn read(host: &dyn Host) -> Result<Self, String> {
        let t = host.time()?;
        let part = |k: &str| {
            t[k].as_str()
                .map(String::from)
                .ok_or("the kernel gave no time")
        };
        Ok(Clock {
            now: part("now")?,
            today: part("today")?,
        })
    }
}

pub(crate) fn year(day: &str) -> Result<u16, String> {
    day.get(..4)
        .and_then(|y| y.parse().ok())
        .ok_or_else(|| "a day without a year".into())
}

/// The number of a day (`YYYY-MM-DD`, a time behind it is ignored), to count the days between two.
pub(crate) fn days(day: &str) -> Option<i64> {
    let d = day.get(..10)?.as_bytes();
    if d[4] != b'-' || d[7] != b'-' {
        return None;
    }
    let n = |r: std::ops::Range<usize>| day.get(r)?.parse::<u32>().ok().map(i64::from);
    let (y, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let length = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if y < 1 || !(1..=12).contains(&m) || !(1..=length[m as usize - 1]).contains(&d) {
        return None;
    }
    let before = y - 1;
    let of_year: i64 = length[..m as usize - 1].iter().sum();
    Some(before * 365 + before / 4 - before / 100 + before / 400 + of_year + d)
}
