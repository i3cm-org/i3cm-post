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
mod settings;
#[cfg(test)]
mod tests;

pub use correspondence::{
    MAX_MEMBERS, Opened, Party, change_members, check_correspondence, find_or_open,
    on_correspondence, open_correspondence,
};
pub use counter::{Book, next_number};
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
    /// `{"equals": {attribute: value}}` answers an array of at most 200 objects of the type.
    fn query(&self, t: &str, filter: &Value) -> Result<Value, String>;
    /// IDs at a reference end, from `offset`, at most `limit` (1 to 500).
    fn ends(&self, id: &str, end: &str, offset: u32, limit: u32) -> Result<Value, String>;
    /// Apply operations in the open order; returns `{local name: id}`.
    fn order(&self, ops: &Value) -> Result<Value, String>;
    /// The rooms of this module, `{name: id}`.
    fn rooms(&self) -> Result<Value, String>;
    /// May the handle's identity do `art` (`write`, `read@ns:Type`, `create@ns:Type`, …) on `id`?
    fn may(&self, id: &str, art: &str) -> Result<bool, String>;
    /// A handle acting as one of the module's accounts.
    fn carrier(&self, name: &str) -> Result<Box<dyn Host + '_>, String>;
}

/// The HTTP status a module error answers with.
fn status_of(id: &str) -> u16 {
    match id {
        "post.not_permitted" => 404,
        "post.not_set_up" | "post.group_missing" => 409,
        "post.no_default_members"
        | "post.last_member"
        | "post.members_missing"
        | "post.one_correspondent"
        | "post.key_reserved"
        | "post.only_by_operation"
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
        "setUp" => set_up(host),
        other => Err(error(
            "post.unknown_operation",
            "no such operation",
            json!({ "op": other }),
            "call one of the operations the module declares",
        )),
    }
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
