//! Operations and hooks of the post module, written against a small `Host` trait so that they can
//! be tested without the kernel. The component (`post-ops`) implements `Host` on the kernel's
//! connection.
//!
//! Every operation checks the caller first and writes only afterwards, as one of the module's
//! accounts: `system` keeps correspondences, settings and counters and grants nothing; `access`
//! makes rooms, groups, memberships and assignments and is used only by the hook
//! `onCorrespondence`. Each call runs in one order: all or nothing. A failed `order` aborts the
//! whole order even if the code catches the error, so nothing here tries a write to find out
//! whether it works.
//!
//! Orders that must not run side by side hold an object first, always in the sequence settings,
//! then counters (`in` before `out`), so that two orders never wait for each other crosswise. For
//! the kernel a hold is a write: whoever meets, at a later hold, an object that an order begun
//! afterwards has changed is refused with `order.retry`; the kernel repeats a request once.

use serde_json::{Map, Value, json};
use std::sync::{
    OnceLock,
    atomic::{AtomicU64, Ordering},
};

mod correspondence;
mod counter;
mod incoming;
mod outgoing;
mod settings;
#[cfg(test)]
mod tests;

pub use correspondence::{
    MAX_MEMBERS, Opened, Party, change_members, check_correspondence, find_or_open,
    on_correspondence, open_correspondence,
};
pub use counter::{Book, next_number};
pub use incoming::{
    FILING, INCOMING, MAX_LINES, check_incoming, confirm_receipt, correct_line, create_channel,
    file_letter, guard_channel, guard_line, note_letter, take_in, undo_filing, void_letter,
};
pub use outgoing::{
    MAX_LETTERS, OUTGOING, PROOF, check_outgoing, correct_letter, file_proof, guard_outgoing,
    mark_printed, my_letters, record_sent, reject_letter, sort_out, submit, tend, void_sent,
    withdraw,
};
pub use settings::set_up;

/// The module's account that keeps correspondences, settings and counters.
pub const SYSTEM: &str = "system";
/// The module's account that makes rooms, groups, memberships and assignments.
pub const ACCESS: &str = "access";

pub const CORRESPONDENCE: &str = "post:Correspondence";
pub const CONFIG: &str = "post:Config";
pub const COUNTER: &str = "post:Counter";
const ROOM_DIRECTORY: &str = "post-directory";
const ROOM_LETTERS: &str = "post-letters";
const ROOM_WORK: &str = "post-work";
/// IDs per call of `ends` (the kernel allows 500).
const PAGE: u32 = 500;

/// What the operations need from the kernel. Every call is checked against the rights of the
/// handle's identity.
pub trait Host {
    /// The account the handle acts as.
    fn me(&self) -> String;
    /// One object: `rooms`, `parts` (`[{type, attributes}]`) and `references` (`{end: [id, …]}`).
    fn get(&self, id: &str) -> Result<Value, String>;
    /// `{"equals": {attribute: value}}` answers an array of at most 200 objects of the type,
    /// `{"where": "@ns:filter", "limit": n}` answers `{items: [{id, …}], next}`.
    fn query(&self, t: &str, filter: &Value) -> Result<Value, String>;
    /// IDs at a reference end, from `offset`, at most `limit` (1 to 500).
    fn ends(&self, id: &str, end: &str, offset: u32, limit: u32) -> Result<Value, String>;
    /// Apply operations in the open order; returns `{local name: id}`.
    fn order(&self, ops: &Value) -> Result<Value, String>;
    /// The rooms of this module, `{name: id}`.
    fn rooms(&self) -> Result<Value, String>;
    /// May the handle's identity do `art` (`write`, `read@ns:Type`, `create@ns:Type`, …) on `id`?
    fn may(&self, id: &str, art: &str) -> Result<bool, String>;
    /// An operation of another module (`ns:op`), in the same order and identity.
    fn call(&self, op: &str, params: &Value) -> Result<Value, String>;
    /// A ticket for the content of an object, to attach the same content to another one.
    fn content_ticket(&self, id: &str) -> Result<String, String>;
    /// `{now, today}`: now in UTC and the day in the tenant's time zone.
    fn time(&self) -> Result<Value, String>;
    /// A handle acting as one of the module's accounts.
    fn carrier(&self, name: &str) -> Result<Box<dyn Host + '_>, String>;
}

/// The HTTP status a module error answers with.
fn status_of(id: &str) -> u16 {
    match id {
        "post.not_permitted" => 404,
        "post.not_set_up"
        | "post.group_missing"
        | "post.wrong_state"
        | "post.closed"
        | "post.too_late"
        | "post.letter_stays"
        | "post.channel_gone"
        | "post.already_printed"
        | "post.key_used"
        | "post.no_proof_expected" => 409,
        "post.no_default_members"
        | "post.last_member"
        | "post.members_missing"
        | "post.one_correspondent"
        | "post.key_reserved"
        | "post.only_by_operation"
        | "post.filing_mismatch"
        | "post.empty_suggestion"
        | "post.delete_reserved"
        | "post.line_reserved"
        | "post.no_content"
        | "post.topic_taken"
        | "post.not_printable"
        | "post.outgoing_mismatch"
        | "post.too_many_groups" => 422,
        _ => 400,
    }
}

/// A module error: JSON with `error_id`, `description`, `params`, `hint` and `status`.
fn error(id: &str, description: &str, params: Value, hint: &str) -> String {
    json!({ "error_id": id, "description": description, "params": params, "hint": hint, "status": status_of(id) }).to_string()
}

fn bad_params(param: &str, hint: &str) -> String {
    error(
        "post.bad_params",
        "a parameter is missing or has the wrong form",
        json!({ "param": param }),
        hint,
    )
}

fn wrong_type(param: &str, id: &str, t: &str) -> String {
    error(
        "post.wrong_type",
        "the object is not of the expected type",
        json!({ "param": param, "id": id, "type": t }),
        "pass the ID of an object of this type",
    )
}

/// Run an operation or hook by name.
pub fn dispatch(host: &dyn Host, op: &str, params: &Value) -> Result<Value, String> {
    match op {
        "openCorrespondence" => open_correspondence(host, params),
        "changeMembers" => change_members(host, params),
        "onCorrespondence" => on_correspondence(host, params),
        "checkCorrespondence" => check_correspondence(host, params),
        "guardChannel" => guard_channel(host, params),
        "guardDelete" => guard_delete(host, params),
        "createChannel" => create_channel(host, params),
        "takeIn" => take_in(host),
        "noteLetter" => note_letter(host, params),
        "fileLetter" => file_letter(host, params),
        "confirmReceipt" => confirm_receipt(host, params),
        "undoFiling" => undo_filing(host, params),
        "correctLine" => correct_line(host, params),
        "voidLetter" => void_letter(host, params),
        "guardLine" => guard_line(host, params),
        "checkIncoming" => check_incoming(host, params),
        "submit" => submit(host, params),
        "withdraw" => withdraw(host, params),
        "markPrinted" => mark_printed(host, params),
        "recordSent" => record_sent(host, params),
        "rejectLetter" => reject_letter(host, params),
        "sortOut" => sort_out(host, params),
        "correctLetter" => correct_letter(host, params),
        "fileProof" => file_proof(host, params),
        "voidSent" => void_sent(host, params),
        "myLetters" => my_letters(host, params),
        "tend" => tend(host),
        "guardOutgoing" => guard_outgoing(host, params),
        "checkOutgoing" => check_outgoing(host, params),
        "setUp" => set_up(host),
        other => Err(error(
            "post.unknown_operation",
            "no such operation",
            json!({ "op": other }),
            "call one of the operations the module declares",
        )),
    }
}

/// Hook `guardDelete` (phase `before`), as the caller: a line of a book, a correspondence or a post
/// channel is deleted only by whoever may delete that type. A kernel that asks for `delete` on one
/// type of the object only would otherwise let the right to take back a suggestion delete the whole line.
fn guard_delete(host: &dyn Host, params: &Value) -> Result<Value, String> {
    // detaching a type runs its hooks too; the kernel asks for the right on that type itself
    if params["op"]["op"] == "detach" {
        return Ok(json!({}));
    }
    let id = params["id"].as_str().ok_or("the hook got no object")?;
    let t = params["type"].as_str().ok_or("the hook got no type")?;
    if host.may(id, &format!("delete@{t}"))? {
        return Ok(json!({}));
    }
    Err(error(
        "post.delete_reserved",
        "only whoever may delete this type itself deletes the object",
        json!({ "id": id, "type": t }),
        "to take back a suggestion, detach it from the line; a letter entered by mistake is voided (voidLetter, voidSent)",
    ))
}

/// Whether an entry of a transaction hook is an object made past the module's operations. `by` is
/// one account or, when several wrote the object in the order, a list.
fn is_foreign_create(sys: &dyn Host, entry: &Value) -> bool {
    let me = json!(sys.me());
    let ours = entry["by"] == me || entry["by"].as_array().is_some_and(|by| by.contains(&me));
    let new = entry["kinds"]
        .as_array()
        .is_some_and(|kinds| kinds.contains(&json!("create")));
    new && !ours
}

// ---------- reading ----------

/// The attributes of the part `t`, if the object has it and the handle may read it.
fn attrs<'a>(view: &'a Value, t: &str) -> Option<&'a Map<String, Value>> {
    view["parts"].as_array()?.iter().find(|p| p["type"] == t)?["attributes"].as_object()
}

fn attr_str<'a>(view: &'a Value, t: &str, key: &str) -> Option<&'a str> {
    attrs(view, t)?.get(key)?.as_str()
}

/// The one ID at a reference end of a viewed object.
fn one_ref(view: &Value, end: &str) -> Option<String> {
    Some(
        view["references"][end]
            .as_array()?
            .first()?
            .as_str()?
            .into(),
    )
}

/// All IDs at a reference end, page by page.
fn all_ends(host: &dyn Host, id: &str, end: &str) -> Result<Vec<String>, String> {
    let mut out = vec![];
    loop {
        let page = host.ends(id, end, out.len() as u32, PAGE)?;
        let ids = page.as_array().map(Vec::as_slice).unwrap_or_default();
        out.extend(ids.iter().filter_map(|x| x.as_str().map(String::from)));
        if ids.len() < PAGE as usize {
            return Ok(out);
        }
    }
}

/// The IDs of the objects of a type whose attributes equal the given values.
fn find(host: &dyn Host, t: &str, equals: Value) -> Result<Vec<String>, String> {
    let found = host.query(t, &json!({ "equals": equals }))?;
    Ok(found
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|o| o["id"].as_str().map(String::from))
        .collect())
}

fn module_room(host: &dyn Host, name: &str) -> Result<String, String> {
    host.rooms()?[name]
        .as_str()
        .map(String::from)
        .ok_or_else(|| format!("module room {name} is missing"))
}

/// The ID an order gave to the object with the local name `local`.
fn created(out: &Value, local: &str) -> Result<String, String> {
    out[local]
        .as_str()
        .map(String::from)
        .ok_or_else(|| format!("the order returned no {local}"))
}

/// A local name for an object an `order` creates, unique in the whole request. The kernel keeps
/// these names across every `order` call of the operation, of its hooks and of a module that called
/// it, so a fixed name is refused (`order.duplicate_ref`) as soon as two calls create something.
/// Every call runs in an instance of its own with its own random number; the count is for the
/// objects within one call.
fn local(kind: &str) -> String {
    static NONCE: OnceLock<u64> = OnceLock::new();
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let nonce = *NONCE.get_or_init(|| {
        use std::hash::BuildHasher;
        std::hash::RandomState::new().hash_one(0u8)
    });
    let n = COUNT.fetch_add(1, Ordering::Relaxed);
    format!("post:{kind}:{nonce:016x}:{n}")
}

/// Lock an object until the order ends, without writing it: orders that hold the same object run
/// one after the other, and what is read afterwards is what the one before left.
fn hold(host: &dyn Host, id: &str) -> Result<(), String> {
    host.order(&json!([{ "op": "hold", "id": id }])).map(|_| ())
}
