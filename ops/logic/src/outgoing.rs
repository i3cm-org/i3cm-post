//! The book of outgoing letters: handing in, printing, recording as sent, the proof of sending,
//! giving back and withdrawing.
//!
//! What is sent are copies made when the letter is handed in, so the original may change
//! afterwards. They lie in `post-dispatch` until the letter is recorded as sent and in the room of
//! the correspondence afterwards; those of a confidential letter lie there from the start. The line
//! always stays in `post-out`. Sending a letter gives nobody a right to read a correspondence.

use super::*;
use crate::correspondence::{self, belongs};
use crate::incoming::{
    Clock, DOCUMENT, MAX_TEXT, ROLE_OFFICE, TASK, VOIDED, day_param, days, held, id_param,
    is_office, need_office, needed, refuse_closed, released, relocate, room_of, taken_off,
    text_param, year,
};

pub const OUTGOING: &str = "post:Outgoing";
pub const PROOF: &str = "post:Proof";
const ROOM_OUT: &str = "post-out";
const ROOM_DISPATCH: &str = "post-dispatch";
/// Letters one call of `submit` takes, and documents in one envelope.
pub const MAX_LETTERS: usize = 20;
/// Documents one call of `submit` copies: an order has ten seconds, and nobody else hands in meanwhile.
const MAX_COPIES: usize = 40;
/// How many days back a letter may be recorded as sent.
const MAX_BACK: i64 = 30;
/// What the post office can print: media types, or the start of some. Archives are none of them.
const PRINTABLE: [&str; 9] = [
    "application/pdf",
    "image/",
    "text/",
    "application/rtf",
    "application/msword",
    "application/vnd.ms-excel",
    "application/vnd.ms-powerpoint",
    "application/vnd.oasis.opendocument.",
    "application/vnd.openxmlformats-officedocument.",
];
const METHODS: [&str; 6] = [
    "letter",
    "registered_drop",
    "registered_handover",
    "registered_receipt",
    "courier",
    "messenger",
];
/// What the book shows instead of the subject of a confidential letter.
const CONFIDENTIAL: &str = "confidential";

// ---------- parameters and permission ----------

/// The day at `sentOn`: today or a day not long ago.
fn sent_param(params: &Value, today: &str) -> Result<Option<String>, String> {
    let day = day_param(params, "sentOn", today)?;
    match day.as_deref().and_then(days).zip(days(today)) {
        Some((d, t)) if t - d > MAX_BACK => {
            Err(bad_params("sentOn", "give a day at most 30 days ago"))
        }
        _ => Ok(day),
    }
}

/// The name of a way of sending at `method`.
fn method_param(params: &Value) -> Result<Option<String>, String> {
    let Some(m) = text_param(params, "method")? else {
        return Ok(None);
    };
    if METHODS.contains(&m.as_str()) {
        return Ok(Some(m));
    }
    Err(bad_params(
        "method",
        &format!("give one of {}", METHODS.join(", ")),
    ))
}

/// An address as it is on the envelope: line by line, without empty lines.
fn address_param(params: &Value) -> Result<Option<String>, String> {
    let text = match &params["addressText"] {
        Value::Null => return Ok(None),
        Value::String(s) => s,
        _ => return Err(bad_params("addressText", "give the address as text")),
    };
    let lines: Vec<String> = text
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect();
    let text = lines.join("\n");
    if text.is_empty() || text.chars().count() > MAX_TEXT {
        return Err(bad_params("addressText", "give 1 to 500 characters"));
    }
    Ok(Some(text))
}

fn flag(params: &Value, name: &str) -> Result<bool, String> {
    match &params[name] {
        Value::Null => Ok(false),
        Value::Bool(b) => Ok(*b),
        _ => Err(bad_params(name, "give true or false")),
    }
}

fn refused(id: &str) -> String {
    error(
        "post.not_permitted",
        "only whoever handed the letter in or sends it does this",
        json!({ "id": id }),
        "ask whoever handles the post",
    )
}

fn wrong_state(id: &str, view: &Value, hint: &str) -> String {
    error(
        "post.wrong_state",
        "the letter is not in a state that allows this",
        json!({ "id": id, "state": attr_str(view, OUTGOING, "state") }),
        hint,
    )
}

fn state_is(view: &Value, states: &[&str]) -> bool {
    attr_str(view, OUTGOING, "state").is_some_and(|s| states.contains(&s))
}

fn is_confidential(view: &Value) -> bool {
    attrs(view, OUTGOING).and_then(|a| a.get("confidential")?.as_bool()) == Some(true)
}

/// The line a caller who handles the post names, as the order before this one left it.
fn office_line(host: &dyn Host, sys: &dyn Host, params: &Value) -> Result<(String, Value), String> {
    need_office(host)?;
    let id = id_param(params, "outgoing")?;
    if attrs(&host.get(id)?, OUTGOING).is_none() {
        return Err(wrong_type("outgoing", id, OUTGOING));
    }
    Ok((id.into(), held(sys, id)?))
}

/// The line, for whoever handed it in or sends it. They need not be able to read it: the answer to
/// anyone else says no more than that it is not theirs.
fn own_line(host: &dyn Host, sys: &dyn Host, params: &Value) -> Result<(String, Value), String> {
    let id = id_param(params, "outgoing")?;
    let me = Some(host.me());
    let mine = |v: &Value| {
        attrs(v, OUTGOING).is_some()
            && (one_ref(v, "submittedBy") == me || one_ref(v, "sender") == me)
    };
    if !sys.get(id).is_ok_and(|v| mine(&v)) {
        return Err(refused(id));
    }
    let view = held(sys, id)?;
    Ok((id.into(), view))
}

// ---------- the task at a line ----------

struct Todo<'a> {
    what: &'a str,
    /// The profile whose holders do it, or
    role: Option<&'a str>,
    /// the one who does it.
    who: Option<&'a str>,
}

const SEND: Todo = Todo {
    what: "Send letter",
    role: Some(ROLE_OFFICE),
    who: None,
};

/// The operations that bring the task of a line in step; a line carries at most one.
fn task(id: &str, view: &Value, todo: Option<Todo>) -> Vec<Value> {
    let has = attrs(view, TASK).is_some();
    let Some(todo) = todo else {
        return if has { taken_off(id) } else { vec![] };
    };
    let mut ops = if has { released(id) } else { vec![] };
    let to = attr_str(view, OUTGOING, "partyText").unwrap_or_default();
    let subject = format!("{}: {to}", todo.what);
    if has {
        let values = json!({ "subject": subject, "status": "open", "role": todo.role });
        ops.push(json!({ "op": "update", "id": id, "types": { TASK: values } }));
    } else {
        let mut values = json!({ "subject": subject, "status": "open" });
        if let Some(role) = todo.role {
            values["role"] = json!(role);
        }
        ops.push(json!({ "op": "attach", "id": id, "type": TASK, "values": values }));
    }
    if let Some(who) = todo.who {
        ops.push(assign(id, who));
    }
    ops
}

fn assign(id: &str, who: &str) -> Value {
    json!({ "op": "link", "reference": "tasks:Task.assignees", "from": id, "to": who })
}

fn link(end: &str, from: &str, to: &str) -> Value {
    json!({ "op": "link", "reference": format!("{OUTGOING}.{end}"), "from": from, "to": to })
}

fn update(id: &str, values: Value) -> Value {
    json!({ "op": "update", "id": id, "types": { OUTGOING: values } })
}

// ---------- handing in ----------

/// A document with a content, read as the caller.
fn letter(host: &dyn Host, id: &str) -> Result<Value, String> {
    let view = host.get(id)?;
    if attrs(&view, DOCUMENT).is_none() {
        return Err(wrong_type("documents", id, DOCUMENT));
    }
    if view["content"]["sha256"].is_string() {
        let media = view["content"]["mediaType"].as_str().unwrap_or_default();
        if PRINTABLE
            .iter()
            .any(|p| media.to_lowercase().starts_with(p))
        {
            return Ok(view);
        }
        return Err(error(
            "post.not_printable",
            "the document is of a kind nobody can print",
            json!({ "id": id, "mediaType": media }),
            "hand in a PDF, an image, a text or an office document",
        ));
    }
    Err(error(
        "post.no_content",
        "the document has no content to print",
        json!({ "id": id }),
        "wait until the document is finished, or store its file",
    ))
}

/// The operations that copy a document into `room`, and the local name of the copy.
fn copy(sys: &dyn Host, view: &Value, room: &str) -> Result<(String, Vec<Value>), String> {
    let id = view["id"].as_str().ok_or("the object has no ID")?;
    let new = local("copy");
    let mut values = json!({ "title": attr_str(view, DOCUMENT, "title").unwrap_or("Letter") });
    if let Some(day) = attr_str(view, DOCUMENT, "documentDate") {
        values["documentDate"] = json!(day);
    }
    let mut content = json!({ "op": "content", "id": new, "ticket": sys.content_ticket(id)?,
        "mediaType": view["content"]["mediaType"] });
    if view["content"]["filename"].is_string() {
        content["filename"] = view["content"]["filename"].clone();
    }
    let create = json!({ "op": "create", "ref": new, "room": room, "types": { DOCUMENT: values } });
    Ok((new, vec![create, content]))
}

fn checksums(views: &[Value]) -> Vec<&str> {
    let mut all: Vec<&str> = views
        .iter()
        .filter_map(|v| v["content"]["sha256"].as_str())
        .collect();
    all.sort_unstable();
    all
}

/// Operation `submit`: letters to be sent on paper, all or none. The caller must be able to read
/// the documents, the recipient and what the letter concerns.
pub fn submit(host: &dyn Host, params: &Value) -> Result<Value, String> {
    let dispatch = module_room(host, ROOM_DISPATCH)?;
    if !host.may(&dispatch, "create@post:Outgoing")? {
        return Err(error(
            "post.not_permitted",
            "the caller may not hand in letters",
            json!({}),
            "ask the tenant administrator for the profile post:member, for a module's account post:submitter",
        ));
    }
    let letters = match &params["letters"] {
        Value::Null => std::slice::from_ref(params),
        Value::Array(a) if (1..=MAX_LETTERS).contains(&a.len()) => a,
        _ => return Err(bad_params("letters", "give a list of 1 to 20 letters")),
    };
    let copies: usize = letters
        .iter()
        .map(|l| l["documents"].as_array().map_or(0, Vec::len))
        .sum();
    if copies > MAX_COPIES {
        return Err(bad_params(
            "documents",
            "give at most 40 documents in one call",
        ));
    }
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    // letters are handed in one call after the other, so a key is never used twice
    hold(sys, &settings::need_config(sys)?)?;
    let today = Clock::read(sys)?.today;
    let mut out = vec![];
    for one in letters {
        out.push(submit_one(host, sys, one, &today)?);
    }
    Ok(json!({ "letters": out }))
}

fn submit_one(
    host: &dyn Host,
    sys: &dyn Host,
    params: &Value,
    today: &str,
) -> Result<Value, String> {
    let me = host.me();
    let person = attrs(&host.get(&me)?, "base:PersonAccount").is_some();
    let documents = correspondence::ids_param(params, "documents")?;
    if documents.is_empty() || documents.len() > MAX_LETTERS {
        return Err(bad_params("documents", "give the IDs of 1 to 20 documents"));
    }
    let documents: Vec<Value> = documents
        .iter()
        .map(|d| letter(host, d))
        .collect::<Result<_, _>>()?;
    let party = correspondence::recipient(host, params, "recipient")?;
    let address = address_param(params)?
        .ok_or_else(|| bad_params("addressText", "give the address on the envelope"))?;
    let subject = needed(params, "subject")?;
    let method = method_param(params)?.unwrap_or_else(|| "letter".into());
    let confidential = flag(params, "confidential")?;
    let concerns = correspondence::ids_param(params, "concerns")?;
    let key = text_param(params, "submissionKey")?;
    if !person && (key.is_none() || concerns.is_empty()) {
        let missing = if key.is_none() {
            "submissionKey"
        } else {
            "concerns"
        };
        return Err(bad_params(
            missing,
            "a module names a key of its own and the object the letter belongs to",
        ));
    }
    let sender = match &params["sender"] {
        Value::Null => person.then(|| me.clone()),
        _ => Some(id_param(params, "sender")?.to_lowercase()),
    };
    if let Some(s) = &sender {
        correspondence::check_carriers(sys, std::slice::from_ref(s))?;
    }

    // the key belongs to the account, so two modules never meet
    let key = key.map(|k| format!("{me}:{k}"));
    if let Some(key) = &key
        && let Some(id) = find(sys, OUTGOING, json!({ "submissionKey": key }))?
            .into_iter()
            .next()
    {
        return same_letter(sys, &id, &party.id, &address, &documents);
    }

    let topic = correspondence::topic_param(params)?;
    let mut members = correspondence::ids_param(params, "members")?;
    if topic.is_empty() && !members.is_empty() && !is_office(host)? {
        return Err(bad_params(
            "members",
            "only whoever handles the post names who reads the main correspondence; name a topic as well",
        ));
    }
    if confidential {
        if topic.is_empty() {
            return Err(bad_params(
                "topic",
                "a confidential letter goes to a correspondence of its own: name its topic",
            ));
        }
        let hint = "name the person who sends the confidential letter: they print it and hand it in closed";
        let s = sender.as_ref().ok_or_else(|| bad_params("sender", hint))?;
        if !sys.may(s, "read@base:PersonAccount")? {
            return Err(bad_params("sender", hint));
        }
        // never the default members
        if !members.contains(s) {
            members.push(s.clone());
        }
    }
    let opened = correspondence::find_or_open(sys, &party, &topic, &members)?;
    if confidential && opened.created {
        sys.order(&json!([{ "op": "update", "id": opened.id, "types": { CORRESPONDENCE: { "confidential": true } } }]))?;
    }
    let target = sys.get(&opened.id)?;
    refuse_closed(&opened.id, &target, today)?;
    if let Some(s) = sender.as_ref().filter(|_| confidential) {
        let marked = attrs(&target, CORRESPONDENCE).and_then(|a| a.get("confidential")?.as_bool())
            == Some(true);
        let readers = all_ends(sys, &opened.id, "members")?;
        // someone may have opened it to read what comes later: the caller has to name every reader
        let known = readers.iter().all(|r| members.contains(r));
        if !marked || !known || !belongs(sys, s, &readers)? {
            // one answer for all, so that it does not tell who reads what
            return Err(error(
                "post.topic_taken",
                "this topic cannot be used for the confidential letter",
                json!({ "topic": topic }),
                "name everyone who reads it as members, or another topic",
            ));
        }
    }
    let own = one_ref(&target, "room").ok_or("the correspondence has no room")?;

    let new = local("outgoing");
    let mut values = json!({ "partyText": party.name, "addressText": address, "method": method,
        "subject": if confidential { CONFIDENTIAL } else { &subject }, "state": "to_send" });
    if confidential {
        values["confidential"] = json!(true);
    }
    if let Some(key) = key {
        values["submissionKey"] = json!(key);
    }
    let mut ops = vec![
        json!({ "op": "create", "ref": new, "room": ROOM_OUT, "types": { OUTGOING: values } }),
        link("correspondence", &new, &opened.id),
        link("submittedBy", &new, &me),
    ];
    if let Some(s) = &sender {
        ops.push(link("sender", &new, s));
    }
    for d in &documents {
        let (c, make) = copy(sys, d, if confidential { &own } else { ROOM_DISPATCH })?;
        ops.extend(make);
        ops.push(link("enclosures", &new, &c));
    }
    if confidential {
        ops.push(json!({ "op": "place", "id": new, "room": own }));
    }
    let id = created(&sys.order(&Value::Array(ops))?, &new)?;
    // before the line carries a task, which the caller may not write
    if !concerns.is_empty() {
        if !host.may(&id, "write@post:Outgoing")? {
            return Err(bad_params(
                "concerns",
                "only the account of a module names what a letter concerns",
            ));
        }
        // as the caller, who must be able to read the objects; the module's account reads none
        host.order(&concerns.iter().map(|c| link("about", &id, c)).collect())?;
    }
    let todo = match sender.as_deref().filter(|_| confidential) {
        Some(who) => Todo {
            what: "Print letter and hand it in closed",
            role: None,
            who: Some(who),
        },
        None => SEND,
    };
    sys.order(&Value::Array(task(&id, &sys.get(&id)?, Some(todo))))?;
    Ok(json!({ "id": id, "created": true, "state": "to_send",
        "correspondence": opened.id, "opened": opened.created }))
}

/// The answer to a key used before: the line there is, if it is the same letter.
fn same_letter(
    sys: &dyn Host,
    id: &str,
    party: &str,
    address: &str,
    documents: &[Value],
) -> Result<Value, String> {
    let line = sys.get(id)?;
    let correspondence =
        one_ref(&line, "correspondence").ok_or("the line names no correspondence")?;
    let with = sys.get(&correspondence)?;
    let to = one_ref(&with, "withPerson").or_else(|| one_ref(&with, "withCompany"));
    let copies: Vec<Value> = all_ends(sys, id, "enclosures")?
        .iter()
        .map(|d| sys.get(d))
        .collect::<Result<_, _>>()?;
    if to.as_deref() != Some(party)
        || attr_str(&line, OUTGOING, "submittedAddress")
            .or_else(|| attr_str(&line, OUTGOING, "addressText"))
            != Some(address)
        || checksums(&copies) != checksums(documents)
    {
        return Err(error(
            "post.key_used",
            "the key belongs to another letter",
            json!({ "id": id }),
            "withdraw that letter first, or hand this one in with a key of its own",
        ));
    }
    Ok(
        json!({ "id": id, "created": false, "state": attr_str(&line, OUTGOING, "state"),
        "correspondence": correspondence, "opened": false }),
    )
}

// ---------- before it is sent ----------

/// Operation `withdraw`: whoever handed the letter in or sends it takes it back. Once it is printed
/// the post office has to take the envelope out first.
pub fn withdraw(host: &dyn Host, params: &Value) -> Result<Value, String> {
    let reason = text_param(params, "reason")?;
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    let (id, line) = own_line(host, sys, params)?;
    if !state_is(&line, &["to_send", "rejected"]) {
        return Err(wrong_state(
            &id,
            &line,
            "a letter is withdrawn before it is sent",
        ));
    }
    let printed = attr_str(&line, OUTGOING, "printedAt").is_some();
    if state_is(&line, &["to_send"]) && printed {
        let mut ops = vec![update(
            &id,
            json!({ "state": "stop", "withdrawnReason": reason }),
        )];
        let stop = Todo {
            what: "Do not send letter, take it out",
            ..SEND
        };
        ops.extend(task(&id, &line, Some(stop)));
        sys.order(&Value::Array(ops))?;
        return Ok(json!({ "state": "stop" }));
    }
    delete(sys, &id, &line)?;
    Ok(json!({ "state": "withdrawn" }))
}

/// Letters in one answer of `myLetters`.
const MINE: usize = 50;

/// Operation `myLetters`: the caller's own letters, newest first. Whoever hands in a letter need not
/// read its line, so the module reads it for them.
pub fn my_letters(host: &dyn Host, params: &Value) -> Result<Value, String> {
    let end = if flag(params, "handedIn")? {
        "submittedLetters"
    } else {
        "sentLetters"
    };
    let offset = match &params["offset"] {
        Value::Null => 0,
        v => v
            .as_u64()
            .ok_or_else(|| bad_params("offset", "give a whole number from 0 on"))?,
    };
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    let ids = all_ends(sys, &host.me(), end)?;
    let letters: Vec<Value> = ids
        .iter()
        .rev()
        .skip(usize::try_from(offset).unwrap_or(usize::MAX))
        .take(MINE)
        .map(|id| {
            let view = sys.get(id)?;
            let mut letter = json!({ "id": id });
            for name in [
                "number",
                "state",
                "partyText",
                "addressText",
                "subject",
                "method",
                "confidential",
                "printedAt",
                "sentOn",
                "returnedOn",
                "rejectedReason",
                "withdrawnReason",
            ] {
                if let Some(v) = attrs(&view, OUTGOING).and_then(|a| a.get(name))
                    && !v.is_null()
                {
                    letter[name] = v.clone();
                }
            }
            if let Some(reason) = attr_str(&view, VOIDED, "voidedReason") {
                letter["voidedReason"] = json!(reason);
            }
            Ok(letter)
        })
        .collect::<Result<_, String>>()?;
    Ok(json!({ "letters": letters, "total": ids.len() }))
}

/// Operation `sortOut`: the printed letter was taken out and is not sent. If it had gone already,
/// it is recorded as sent instead.
pub fn sort_out(host: &dyn Host, params: &Value) -> Result<Value, String> {
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    let (id, line) = office_line(host, sys, params)?;
    if !state_is(&line, &["stop"]) {
        return Err(wrong_state(
            &id,
            &line,
            "only a withdrawn letter is taken out; give this one back with rejectLetter",
        ));
    }
    delete(sys, &id, &line)?;
    Ok(json!({ "state": "withdrawn" }))
}

/// A line without a number goes, with the copies made for it; its key is free again.
fn delete(sys: &dyn Host, id: &str, line: &Value) -> Result<(), String> {
    // the task goes first: `tasks` marks an open one with a type only it may delete
    let done = task(id, line, None);
    if !done.is_empty() {
        sys.order(&Value::Array(done))?;
    }
    let copies = all_ends(sys, id, "enclosures")?;
    let ops = std::iter::once(id)
        .chain(copies.iter().map(String::as_str))
        .map(|x| json!({ "op": "delete", "id": x }))
        .collect();
    sys.order(&ops).map(|_| ())
}

/// Operation `markPrinted`: who printed the letter, so that nobody prints it twice unawares. A
/// confidential letter is printed by its sender, who hands in the closed envelope.
pub fn mark_printed(host: &dyn Host, params: &Value) -> Result<Value, String> {
    let again = flag(params, "again")?;
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    let me = host.me();
    let id = id_param(params, "outgoing")?;
    let closed = sys.get(id).is_ok_and(|v| {
        is_confidential(&v) && one_ref(&v, "sender").as_deref() == Some(me.as_str())
    });
    let (id, line) = if closed {
        own_line(host, sys, params)?
    } else {
        office_line(host, sys, params)?
    };
    if is_confidential(&line) && !closed {
        return Err(refused(&id));
    }
    if !state_is(&line, &["to_send"]) {
        return Err(wrong_state(
            &id,
            &line,
            "only a letter still to be sent is printed",
        ));
    }
    if !again && let Some(at) = attr_str(&line, OUTGOING, "printedAt") {
        return Err(error(
            "post.already_printed",
            "the letter has been printed already",
            json!({ "id": id, "printedAt": at, "printedBy": one_ref(&line, "printedBy") }),
            "ask whoever printed it, or call again with again: true",
        ));
    }
    let mut ops = vec![update(&id, json!({ "printedAt": Clock::read(sys)?.now }))];
    if one_ref(&line, "printedBy").is_some() {
        ops.push(json!({ "op": "unlink", "id": id, "end": "printedBy" }));
    }
    ops.push(link("printedBy", &id, &me));
    let send = if closed {
        SEND
    } else {
        Todo {
            who: Some(&me),
            ..SEND
        }
    };
    ops.extend(task(&id, &line, Some(send)));
    sys.order(&Value::Array(ops))?;
    Ok(json!({ "id": id }))
}

/// Operation `rejectLetter`: the post office cannot send it. Whoever handed it in withdraws it and
/// hands it in anew.
pub fn reject_letter(host: &dyn Host, params: &Value) -> Result<Value, String> {
    let reason = needed(params, "reason")?;
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    let (id, line) = office_line(host, sys, params)?;
    if !state_is(&line, &["to_send"]) {
        return Err(wrong_state(
            &id,
            &line,
            "only a letter still to be sent is given back",
        ));
    }
    let mut ops = vec![update(
        &id,
        json!({ "state": "rejected", "rejectedReason": reason }),
    )];
    let sender = one_ref(&line, "sender");
    let todo = sender.as_deref().map(|who| Todo {
        what: "Letter given back",
        role: None,
        who: Some(who),
    });
    ops.extend(task(&id, &line, todo));
    sys.order(&Value::Array(ops))?;
    Ok(json!({ "state": "rejected" }))
}

/// Other modules count from the day of sending, so it changes only on the day it was recorded.
fn same_day(id: &str, line: &Value, today: &str) -> Result<(), String> {
    if attr_str(line, OUTGOING, "recordedOn") == Some(today) {
        return Ok(());
    }
    Err(error(
        "post.too_late",
        "a letter recorded as sent is corrected only on the day it was recorded",
        json!({ "id": id }),
        "write the letter again if it has to go once more",
    ))
}

/// Operation `correctLetter`: the address and the way of sending before the letter is sent; the day
/// of sending on the day it was recorded, because other modules count from it afterwards.
pub fn correct_letter(host: &dyn Host, params: &Value) -> Result<Value, String> {
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    let (id, line) = office_line(host, sys, params)?;
    let today = Clock::read(sys)?.today;
    let (address, method) = (address_param(params)?, method_param(params)?);
    let day = sent_param(params, &today)?;
    let mut values = Map::new();
    let before = address.is_some() || method.is_some();
    if let Some(a) = address {
        if attr_str(&line, OUTGOING, "submittedAddress").is_none() {
            let handed_in = attr_str(&line, OUTGOING, "addressText");
            values.insert("submittedAddress".into(), json!(handed_in));
        }
        values.insert("addressText".into(), json!(a));
    }
    if let Some(m) = method {
        values.insert("method".into(), json!(m));
    }
    if values.is_empty() && day.is_none() {
        return Err(bad_params(
            "addressText",
            "give addressText, method or sentOn",
        ));
    }
    if before && !state_is(&line, &["to_send"]) {
        return Err(wrong_state(
            &id,
            &line,
            "address and way of sending are corrected before the letter is sent",
        ));
    }
    let mut ops = vec![];
    if let Some(day) = day {
        if !state_is(&line, &["sent"]) {
            return Err(wrong_state(
                &id,
                &line,
                "the day of sending is corrected once the letter is recorded as sent",
            ));
        }
        same_day(&id, &line, &today)?;
        let number = attr_str(&line, OUTGOING, "number").unwrap_or_default();
        if number.get(2..6) != day.get(..4) {
            return Err(bad_params(
                "sentOn",
                "the number belongs to another year: void the line and record the letter again",
            ));
        }
        for p in open_proofs(sys, &id)? {
            ops.push(proof_update(
                &p,
                json!({ "askOn": later(&day, proof_days(sys)?)? }),
            ));
        }
        values.insert("sentOn".into(), json!(day));
    }
    ops.push(update(&id, Value::Object(values)));
    sys.order(&Value::Array(ops))?;
    Ok(json!({ "id": id }))
}

// ---------- sending ----------

/// The proof to expect for a way of sending.
fn expected(method: &str) -> Option<&'static str> {
    match method {
        "registered_drop" | "registered_handover" => Some("delivery_record"),
        "registered_receipt" => Some("return_receipt"),
        "messenger" => Some("messenger_protocol"),
        _ => None,
    }
}

/// Operation `recordSent`: the letter has gone. The line gets its number, the letter goes to the
/// correspondence and is frozen as it was sent.
pub fn record_sent(host: &dyn Host, params: &Value) -> Result<Value, String> {
    need_office(host)?;
    let method = method_param(params)?;
    let tracking = text_param(params, "trackingNumber")?;
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    let today = Clock::read(sys)?.today;
    let day = sent_param(params, &today)?.unwrap_or_else(|| today.clone());
    // the counter is held before the line
    let number = next_number(sys, Book::Outgoing, year(&day)?)?;
    let (id, line) = office_line(host, sys, params)?;
    if !state_is(&line, &["to_send", "stop"]) {
        return Err(wrong_state(
            &id,
            &line,
            "only a letter still to be sent is recorded",
        ));
    }
    let confidential = is_confidential(&line);
    if confidential && attr_str(&line, OUTGOING, "printedAt").is_none() {
        return Err(wrong_state(
            &id,
            &line,
            "the sender prints a confidential letter and hands it in first",
        ));
    }
    let method = method
        .or_else(|| attr_str(&line, OUTGOING, "method").map(String::from))
        .ok_or("the line has no way of sending")?;
    let correspondence =
        one_ref(&line, "correspondence").ok_or("the line names no correspondence")?;
    let room = room_of(sys, &correspondence)?;

    let mut ops = vec![
        update(
            &id,
            json!({ "number": number, "state": "sent", "sentOn": day, "recordedOn": today, "method": method }),
        ),
        link("sentBy", &id, &host.me()),
    ];
    if !confidential {
        ops.push(json!({ "op": "place", "id": id, "room": room }));
    }
    if let Some(expected) = expected(&method) {
        let new = local("proof");
        let mut values = json!({ "expected": expected, "askOn": later(&day, proof_days(sys)?)? });
        if let Some(t) = tracking {
            values["trackingNumber"] = json!(t);
        }
        ops.push(
            json!({ "op": "create", "ref": new, "room": ROOM_OUT, "types": { PROOF: values } }),
        );
        ops.push(
            json!({ "op": "link", "reference": "post:Proof.outgoing", "from": new, "to": id }),
        );
    } else if tracking.is_some() {
        return Err(bad_params(
            "trackingNumber",
            "only registered letters and those by messenger keep a proof",
        ));
    }
    ops.extend(task(&id, &line, None));
    sys.order(&Value::Array(ops))?;

    let dispatch = module_room(sys, ROOM_DISPATCH)?;
    for d in all_ends(sys, &id, "enclosures")? {
        if !confidential {
            relocate(sys, &d, &sys.get(&d)?, Some(&dispatch), &room)?;
        }
        freeze(sys, &d)?;
    }
    Ok(json!({ "number": number, "correspondence": correspondence }))
}

/// Freezes a document, unless `dms` still works on it: then `tend` does it later.
fn freeze(sys: &dyn Host, id: &str) -> Result<bool, String> {
    let ready = sys.may(id, "freeze")?;
    if ready {
        sys.order(&json!([{ "op": "freeze", "id": id }]))?;
    }
    Ok(ready)
}

/// Operation `voidSent`: recorded as sent by mistake, noticed on the same day. The line stays with
/// its number but without a day of sending, the key is free again, and nothing is left to do with it.
pub fn void_sent(host: &dyn Host, params: &Value) -> Result<Value, String> {
    let reason = needed(params, "reason")?;
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    let (id, line) = office_line(host, sys, params)?;
    if !state_is(&line, &["sent"]) {
        return Err(wrong_state(
            &id,
            &line,
            "only a letter recorded as sent is voided; give one still to be sent back",
        ));
    }
    let clock = Clock::read(sys)?;
    same_day(&id, &line, &clock.today)?;
    let mut ops = vec![
        json!({ "op": "attach", "id": id, "type": VOIDED,
            "values": { "voidedReason": reason, "voidedAt": clock.now } }),
        // without a day no other module takes it for sent
        update(
            &id,
            json!({ "state": "voided", "submissionKey": null, "sentOn": null }),
        ),
    ];
    for p in open_proofs(sys, &id)? {
        ops.push(proof_update(&p, json!({ "askOn": null })));
    }
    ops.extend(task(&id, &line, None));
    sys.order(&Value::Array(ops))?;
    Ok(json!({ "state": "voided" }))
}

// ---------- the proof ----------

fn proof_update(id: &str, values: Value) -> Value {
    json!({ "op": "update", "id": id, "types": { PROOF: values } })
}

/// The proofs of a line that are neither filed nor waived.
fn open_proofs(sys: &dyn Host, line: &str) -> Result<Vec<String>, String> {
    let mut open = vec![];
    for p in all_ends(sys, line, "proofs")? {
        let view = sys.get(&p)?;
        if ["receivedOn", "waivedReason"]
            .iter()
            .all(|k| attr_str(&view, PROOF, k).is_none())
        {
            open.push(p);
        }
    }
    Ok(open)
}

fn proof_days(sys: &dyn Host) -> Result<i64, String> {
    attrs(&sys.get(&settings::need_config(sys)?)?, CONFIG)
        .and_then(|a| a.get("proofDays")?.as_i64())
        .ok_or_else(|| "the settings name no proofDays".into())
}

/// The day `n` days after `day`.
fn later(day: &str, n: i64) -> Result<String, String> {
    let target = days(day).ok_or("no day")? + n.max(0);
    let mut y = i64::from(year(day)?);
    let first = |y: i64| days(&format!("{y:04}-01-01"));
    while first(y + 1).is_some_and(|f| f <= target) {
        y += 1;
    }
    for m in (1..=12).rev() {
        let start = days(&format!("{y:04}-{m:02}-01")).ok_or("a day out of range")?;
        if start <= target {
            return Ok(format!("{y:04}-{m:02}-{:02}", target - start + 1));
        }
    }
    Err("a day out of range".into())
}

/// Operation `fileProof`: a copy of the proof goes to the correspondence, or the reason why there
/// is none is kept.
pub fn file_proof(host: &dyn Host, params: &Value) -> Result<Value, String> {
    let waived = text_param(params, "waivedReason")?;
    let tracking = text_param(params, "trackingNumber")?;
    let document = match &params["document"] {
        Value::Null => None,
        _ => Some(letter(host, id_param(params, "document")?)?),
    };
    if document.is_some() == waived.is_some() {
        return Err(bad_params(
            "document",
            "give either the document or waivedReason",
        ));
    }
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    let (id, line) = office_line(host, sys, params)?;
    if !state_is(&line, &["sent", "returned"]) {
        return Err(wrong_state(
            &id,
            &line,
            "a proof belongs to a letter that was sent",
        ));
    }
    let Some(proof) = open_proofs(sys, &id)?.into_iter().next() else {
        return Err(error(
            "post.no_proof_expected",
            "the letter waits for no proof",
            json!({ "id": id }),
            "store the document in the correspondence instead",
        ));
    };
    let mut values = json!({ "askOn": null });
    if let Some(t) = tracking {
        values["trackingNumber"] = json!(t);
    }
    let mut ops = vec![];
    let mut copied = None;
    if let Some(view) = &document {
        let today = Clock::read(sys)?.today;
        values["receivedOn"] = json!(day_param(params, "receivedOn", &today)?.unwrap_or(today));
        let correspondence =
            one_ref(&line, "correspondence").ok_or("the line names no correspondence")?;
        let (new, make) = copy(sys, view, &room_of(sys, &correspondence)?)?;
        ops.extend(make);
        ops.push(
            json!({ "op": "link", "reference": "post:Proof.document", "from": proof, "to": new }),
        );
        copied = Some(new);
    }
    if let Some(w) = waived {
        values["waivedReason"] = json!(w);
    }
    ops.push(proof_update(&proof, values));
    ops.extend(task(&id, &line, None));
    let out = sys.order(&Value::Array(ops))?;
    if let Some(new) = copied {
        freeze(sys, &created(&out, &new)?)?;
    }
    Ok(json!({ "id": proof }))
}

// ---------- the schedule ----------

/// Schedule `tend`, as `system`: freezes what `dms` has finished and asks for the proofs due. At
/// most 20 of each in one run; the next run goes on.
pub fn tend(sys: &dyn Host) -> Result<Value, String> {
    let ids = |t: &str, filter: &str| -> Result<Vec<String>, String> {
        let found = sys.query(t, &json!({ "where": filter, "limit": MAX_LETTERS }))?;
        Ok(found["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x["id"].as_str().map(String::from))
            .collect())
    };
    let mut frozen = 0;
    for d in ids(DOCUMENT, "@post:toFreeze")? {
        frozen += usize::from(freeze(sys, &d)?);
    }
    let mut asked = 0;
    for p in ids(PROOF, "@post:proofDue")? {
        let Some(id) = one_ref(&sys.get(&p)?, "outgoing") else {
            continue;
        };
        let line = held(sys, &id)?;
        let mut ops = vec![proof_update(&p, json!({ "askOn": null }))];
        // filed, waived or voided while this run waited for the line
        if state_is(&line, &["sent", "returned"]) && open_proofs(sys, &id)?.contains(&p) {
            let file = Todo {
                what: "File proof of sending",
                ..SEND
            };
            ops.extend(task(&id, &line, Some(file)));
            asked += 1;
        }
        sys.order(&Value::Array(ops))?;
    }
    Ok(json!({ "frozen": frozen, "asked": asked }))
}

// ---------- hooks ----------

/// Hook `guardOutgoing` (phase `before`): lines and their proofs are written by the module's operations only. The
/// one exception is `about`, by the account that handed the letter in.
pub fn guard_outgoing(host: &dyn Host, params: &Value) -> Result<Value, String> {
    let sys = host.carrier(SYSTEM)?;
    if host.me() == sys.me() {
        return Ok(json!({}));
    }
    let id = params["id"].as_str().unwrap_or_default();
    if params["end"] == "about"
        && one_ref(&sys.get(id)?, "submittedBy").as_deref() == Some(host.me().as_str())
    {
        return Ok(json!({}));
    }
    Err(error(
        "post.line_reserved",
        "only the module changes a line of the book",
        json!({ "id": id, "field": params["end"] }),
        "use the operations of the module: withdraw, correctLetter, recordSent, voidSent",
    ))
}

/// Hook `checkOutgoing` (phase `transaction`), as `system`: only the module makes a line; it has a
/// number and a day exactly when it was sent, and a day of return exactly when it came back; and a confidential letter never lies where the post
/// office reads it.
pub fn check_outgoing(sys: &dyn Host, params: &Value) -> Result<Value, String> {
    let dispatch = module_room(sys, ROOM_DISPATCH)?;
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
                "call the operation submit",
            ));
        }
        let line = sys.get(id)?;
        let sent = state_is(&line, &["sent", "returned"]);
        let numbered = sent || state_is(&line, &["voided"]);
        let has = |k: &str| attr_str(&line, OUTGOING, k).is_some();
        let mut wrong = has("number") != numbered
            || has("sentOn") != sent
            || has("returnedOn") != state_is(&line, &["returned"]);
        if is_confidential(&line) {
            for d in all_ends(sys, id, "enclosures")? {
                wrong |= sys.get(&d)?["rooms"]
                    .as_array()
                    .is_some_and(|r| r.iter().any(|x| *x == dispatch));
            }
        }
        if wrong {
            return Err(error(
                "post.outgoing_mismatch",
                "the state of the letter does not fit its number, its day or its room",
                json!({ "id": id }),
                "use the operations of the module",
            ));
        }
    }
    Ok(json!({}))
}
