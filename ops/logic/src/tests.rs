//! Tests against an in-memory stand-in for the kernel. It takes profiles, accounts, operations,
//! hooks and the placement rule from `i3cm/module.ts` and checks every read and write against the
//! rights declared there, so a right the module's accounts lack fails a test. It models what the
//! module relies on: rights that act downwards from rooms, through groups; references with both
//! ends; `grant` for groups, memberships and assignments, nobody handing on more than they hold; an
//! assignment alone in its order; the room end only the module's accounts link; unique keys and
//! group names; `hold`; hooks after each operation; the placement rule and the transaction hook at
//! the end; and orders that leave nothing behind when they fail.

use super::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

const MANIFEST: &str = include_str!("../../../i3cm/module.ts");
mod incoming;
mod outgoing;

const ROOMS: [&str; 7] = [
    "post-scans",
    "post-in",
    "post-out",
    "post-dispatch",
    "post-directory",
    "post-letters",
    "post-work",
];

// ---------- the manifest ----------

#[derive(Clone, Debug)]
struct Right {
    arts: Vec<String>,
    types: Vec<String>,
    room: Option<String>,
}

/// A literal of the manifest as JSON: keys quoted.
fn literal(text: &str) -> Value {
    let mut out = String::new();
    let mut word = String::new();
    let mut quoted = false;
    for c in text.chars() {
        if quoted || c == '"' {
            quoted ^= c == '"';
            out.push(c);
        } else if c.is_alphanumeric() {
            word.push(c);
        } else {
            if c == ':' {
                out.push_str(&format!("\"{word}\""));
            } else {
                out.push_str(&word);
            }
            word.clear();
            out.push(c);
        }
    }
    serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}"))
}

/// The lines of the list `export const <name>` that start with `{`, as JSON.
fn entries(name: &str) -> Vec<Value> {
    let start = MANIFEST
        .find(&format!("export const {name}"))
        .unwrap_or_else(|| panic!("no {name}"));
    let body = &MANIFEST[start..];
    let body = &body[..body.find("\n];").unwrap()];
    body.lines()
        .map(str::trim)
        .filter(|l| l.starts_with("{ "))
        .map(|l| literal(l.trim_end_matches(',')))
        .collect()
}

/// The profiles of the manifest with their rights.
fn profiles() -> BTreeMap<String, Vec<Right>> {
    let start = MANIFEST.find("export const profiles").unwrap();
    let body = &MANIFEST[start..];
    let body = &body[..body.find("\n];").unwrap()];
    let mut out: BTreeMap<String, Vec<Right>> = BTreeMap::new();
    let mut current = String::new();
    for line in body.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("{ name: \"") {
            current = format!("post:{}", rest.split('"').next().unwrap());
            out.insert(current.clone(), vec![]);
        } else if line.starts_with("{ sign: ") {
            let v = literal(&line[..=line.find('}').unwrap()]);
            assert_eq!(v["sign"], "+");
            let list = |k: &str| -> Vec<String> {
                v[k].as_array()
                    .unwrap()
                    .iter()
                    .map(|x| x.as_str().unwrap().into())
                    .collect()
            };
            out.get_mut(&current).unwrap().push(Right {
                arts: list("art"),
                types: list("types"),
                room: v["room"].as_str().map(String::from),
            });
        }
    }
    out
}

/// A type with its supertypes.
fn lineage(t: &str) -> Vec<&str> {
    match t {
        "base:Group" => vec![t, "base:Carrier"],
        "base:PersonAccount" | "base:AgentAccount" => vec![t, "base:Account", "base:Carrier"],
        CONFIG => vec![t, "base:ModuleConfig"],
        _ => vec![t],
    }
}

/// Reference → (end at the holder, end at the target, type of the target).
fn reference(name: &str) -> (&'static str, &'static str, &'static str) {
    match name {
        "post:Correspondence.withPerson" => ("withPerson", "correspondences", "base:Person"),
        "post:Correspondence.withCompany" => ("withCompany", "correspondences", "base:Company"),
        "post:Correspondence.members" => ("members", "memberOfCorrespondences", "base:Carrier"),
        "post:Correspondence.room" => ("room", "correspondence", "base:Room"),
        "post:Config.defaultMembers" => ("defaultMembers", "defaultForPost", "base:Carrier"),
        "post:Incoming.document" => ("document", "incomingLetter", "dms:Document"),
        "post:Incoming.returnOf" => ("returnOf", "returns", OUTGOING),
        "post:Suggestion.suggestedCorrespondence" => {
            ("suggestedCorrespondence", "suggestions", CORRESPONDENCE)
        }
        "post:Suggestion.suggestedConcerns" => {
            ("suggestedConcerns", "letterSuggestions", "dunning:Reminder")
        }
        "post:Filing.incoming" => ("incoming", "filings", INCOMING),
        "post:Filing.correspondence" => ("correspondence", "filings", CORRESPONDENCE),
        "post:Filing.filedBy" => ("filedBy", "filedLetters", "base:Carrier"),
        "post:Filing.confirmedBy" => ("confirmedBy", "confirmedLetters", "base:Carrier"),
        "post:Filing.undoneBy" => ("undoneBy", "undoneFilings", "base:Carrier"),
        "post:Outgoing.correspondence" => ("correspondence", "outgoing", CORRESPONDENCE),
        "post:Outgoing.enclosures" => ("enclosures", "outgoingLetters", "dms:Document"),
        "post:Outgoing.sender" => ("sender", "sentLetters", "base:Carrier"),
        "post:Outgoing.submittedBy" => ("submittedBy", "submittedLetters", "base:Carrier"),
        "post:Outgoing.printedBy" => ("printedBy", "printedLetters", "base:Carrier"),
        "post:Outgoing.sentBy" => ("sentBy", "dispatchedLetters", "base:Carrier"),
        "post:Outgoing.about" => ("about", "outgoingPost", "dunning:Reminder"),
        "post:Proof.outgoing" => ("outgoing", "proofs", OUTGOING),
        "post:Proof.document" => ("document", "proofOfSending", "dms:Document"),
        "tasks:Task.assignees" => ("assignees", "assignedTasks", "base:Carrier"),
        "tasks:Task.concerns" => ("concerns", "relatedTasks", "dunning:Reminder"),
        "dms:Document.channel" => ("channel", "arrivals", "dms:Channel"),
        "dms:Document.duplicateOf" => ("duplicateOf", "duplicates", "dms:Document"),
        "dms:Channel.channelReleased" => ("channelReleased", "releasedFrom", "dms:Document"),
        "dms:Channel.channelRoom" => ("channelRoom", "channel", "base:Room"),
        "base:Room.parent" => ("parent", "children", "base:Room"),
        "base:GroupMembership.group" => ("group", "memberships", "base:Group"),
        "base:GroupMembership.member" => ("member", "groupMemberships", "base:Carrier"),
        "base:Assignment.holder" => ("holder", "assignments", "base:Carrier"),
        other => panic!("unknown reference {other}"),
    }
}

const GRANT_TYPES: [&str; 3] = ["base:Group", "base:GroupMembership", "base:Assignment"];

// ---------- the stand-in ----------

#[derive(Clone, Debug, PartialEq)]
struct Obj {
    t: String,
    attrs: Map<String, Value>,
    refs: BTreeMap<String, Vec<String>>,
    /// Types attached to it, with their attributes.
    more: BTreeMap<String, Map<String, Value>>,
    /// Rooms of its own; for a room its parent.
    rooms: Vec<String>,
}

/// What another order commits while one waits for the object it holds.
type Meanwhile = Rc<dyn Fn(&mut State)>;

#[derive(Clone, Default)]
struct State {
    objects: BTreeMap<String, Obj>,
    next: u32,
    /// Objects written or created in the open order, with the account that did it.
    touched: BTreeMap<String, BTreeSet<String>>,
    new: BTreeSet<String>,
    /// Types attached in the open order, by object.
    attached: BTreeMap<String, Vec<String>>,
    /// Local names used in the open request, kept over every call as the kernel does.
    local: BTreeSet<String>,
    /// A failed `order` dooms the whole order, also when the code goes on.
    doomed: Option<String>,
    /// Operations as `(account, op)`.
    log: Vec<(String, Value)>,
    meanwhile: Vec<(String, Meanwhile)>,
    /// The day in the tenant's time zone; empty: 2026-12-24.
    today: String,
    /// Rooms a document lies in only by a rule that ends with the order.
    ending: BTreeSet<(String, String)>,
    /// Documents a rule of `dms` keeps in the room of their channel.
    kept: BTreeSet<String>,
    /// The checksum of the content of a document.
    contents: BTreeMap<String, String>,
    frozen: BTreeSet<String>,
    /// Documents `dms` still works on.
    busy: BTreeSet<String>,
    /// Documents `dms:alignRooms` was called for.
    aligned: Vec<String>,
    /// A kernel that asks for `delete` on one type of the object only.
    one_type_deletes: bool,
}

impl State {
    fn put(&mut self, id: &str, t: &str, room: &str, attrs: Value) {
        let attrs = attrs.as_object().unwrap().clone();
        let o = Obj {
            t: t.into(),
            attrs,
            refs: BTreeMap::new(),
            more: BTreeMap::new(),
            rooms: vec![room.into()],
        };
        self.objects.insert(id.into(), o);
    }

    fn link(&mut self, name: &str, from: &str, to: &str) {
        let (a, b, _) = reference(name);
        let add = |s: &mut Self, id: &str, end: &str, x: &str| {
            let o = s
                .objects
                .get_mut(id)
                .unwrap_or_else(|| panic!("no object {id}"));
            o.refs.entry(end.into()).or_default().push(x.into());
        };
        add(self, from, a, to);
        add(self, to, b, from);
    }

    fn drop_refs(&mut self, id: &str, end: &str, target: &str) {
        if let Some(v) = self.objects.get_mut(id).and_then(|o| o.refs.get_mut(end)) {
            v.retain(|x| x != target);
        }
    }

    fn refs(&self, id: &str, end: &str) -> Vec<String> {
        self.objects
            .get(id)
            .and_then(|o| o.refs.get(end))
            .cloned()
            .unwrap_or_default()
    }

    /// The rooms at and above `room`.
    fn above(&self, room: &str) -> Vec<String> {
        let mut out = vec![room.to_string()];
        while let Some(o) = self.objects.get(out.last().unwrap()) {
            match o.rooms.first() {
                Some(p) if !p.is_empty() => out.push(p.clone()),
                _ => break,
            }
        }
        out
    }

    /// The account and every group above it.
    fn carriers(&self, account: &str) -> Vec<String> {
        let mut out = vec![account.to_string()];
        let mut i = 0;
        while i < out.len() {
            for m in self.refs(&out[i], "groupMemberships") {
                for g in self.refs(&m, "group") {
                    if !out.contains(&g) {
                        out.push(g);
                    }
                }
            }
            i += 1;
        }
        out
    }
}

struct Kernel {
    state: RefCell<State>,
    profiles: BTreeMap<String, Vec<Right>>,
}

struct Handle<'a> {
    kernel: &'a Kernel,
    account: String,
    /// The accounts the running operation may act as.
    impersonates: Vec<String>,
    read_only: bool,
}

fn kernel_error(id: &str, params: Value) -> String {
    json!({ "error_id": id, "params": params }).to_string()
}

/// The error ID of a refusal.
fn error_id(r: Result<Value, String>) -> String {
    let e = r.expect_err("refused");
    let v: Value = serde_json::from_str(&e).unwrap_or_else(|_| panic!("no JSON: {e}"));
    if v["error_id"].as_str().unwrap().starts_with("post.") {
        assert!(
            !v["hint"].as_str().unwrap().is_empty() && v["status"].is_u64(),
            "{v}"
        );
    }
    v["error_id"].as_str().unwrap().into()
}

impl Kernel {
    /// A tenant with the module active: its rooms, accounts and settings; `office` with the profile
    /// `postOffice`, `boss` with `manager`, `nobody` without any, the group `readers` as default
    /// member with `rita` in it, and the persons and companies to write to.
    fn new() -> Self {
        let k = Kernel {
            state: RefCell::default(),
            profiles: profiles(),
        };
        {
            let mut s = k.state.borrow_mut();
            s.put("root", "base:Room", "", json!({}));
            for r in ROOMS {
                s.put(r, "base:Room", "root", json!({ "name": r }));
            }
            for a in ["office", "boss", "nobody", "ben", "dora", "rita"] {
                s.put(a, "base:PersonAccount", "root", json!({ "login": a }));
            }
            for a in ["post:system", "post:access"] {
                s.put(a, "base:AgentAccount", "root", json!({ "login": a }));
            }
            s.put(
                "city",
                "base:Company",
                "root",
                json!({ "name": "Building Authority" }),
            );
            s.put(
                "smith",
                "base:Person",
                "root",
                json!({ "lastName": "Smith", "firstName": "Ann" }),
            );
            s.put("cher", "base:Person", "root", json!({ "lastName": "Cher" }));
        }
        for (account, profile) in [("office", "post:postOffice"), ("boss", "post:manager")] {
            k.assign(account, profile);
        }
        for c in entries("carriers") {
            for p in c["profiles"].as_array().unwrap() {
                let account = format!("post:{}", c["name"].as_str().unwrap());
                k.assign(&account, &format!("post:{}", p.as_str().unwrap()));
            }
        }
        k.group("readers", &["rita"]);
        k.run_hook("setUp", "post:system", json!({ "on": "activate" }))
            .unwrap();
        k.state.borrow_mut().log.clear();
        k
    }

    /// Like `new`, with the default members named.
    fn ready() -> Self {
        let k = Kernel::new();
        let config = k.config();
        k.state
            .borrow_mut()
            .link("post:Config.defaultMembers", &config, "readers");
        k
    }

    /// An assignment at the root whose rights act at the rooms the profile names.
    fn assign(&self, account: &str, profile: &str) {
        let id = format!("assignment-{account}");
        let mut s = self.state.borrow_mut();
        let attrs = json!({ "profile": profile, "profileRooms": true });
        s.put(&id, "base:Assignment", "root", attrs);
        s.link("base:Assignment.holder", &id, account);
    }

    fn group(&self, group: &str, members: &[&str]) {
        let mut s = self.state.borrow_mut();
        s.put(group, "base:Group", "root", json!({ "name": group }));
        for m in members {
            let id = format!("membership-{group}-{m}");
            s.put(&id, "base:GroupMembership", "root", json!({}));
            s.link("base:GroupMembership.group", &id, group);
            s.link("base:GroupMembership.member", &id, m);
        }
    }

    fn all(&self, t: &str) -> Vec<String> {
        let s = self.state.borrow();
        s.objects
            .iter()
            .filter(|(_, o)| o.t == t)
            .map(|(id, _)| id.clone())
            .collect()
    }

    fn config(&self) -> String {
        self.all(CONFIG).remove(0)
    }

    fn obj(&self, id: &str) -> Obj {
        self.state.borrow().objects[id].clone()
    }

    fn refs(&self, id: &str, end: &str) -> Vec<String> {
        let mut v = self.state.borrow().refs(id, end);
        v.sort();
        v
    }

    fn handle(&self, account: &str, op: &str) -> Handle<'_> {
        let ops = entries("operations");
        let def = ops
            .iter()
            .find(|o| o["name"] == op)
            .unwrap_or_else(|| panic!("{op} not declared"));
        let list = def["impersonates"].as_array().cloned().unwrap_or_default();
        Handle {
            kernel: self,
            account: account.into(),
            impersonates: list.iter().map(|x| x.as_str().unwrap().into()).collect(),
            read_only: false,
        }
    }

    fn run_hook(&self, op: &str, account: &str, params: Value) -> Result<Value, String> {
        dispatch(&self.handle(account, op), op, &params)
    }

    /// One order: `f` with a handle, then the placement rule and the transaction hook; a refusal
    /// leaves nothing behind but the log.
    fn order_of<T>(
        &self,
        account: &str,
        op: &str,
        f: impl FnOnce(&Handle) -> Result<T, String>,
    ) -> Result<T, String> {
        let before = self.state.borrow().clone();
        let done = f(&self.handle(account, op)).and_then(|v| self.finish().map(|()| v));
        let mut s = self.state.borrow_mut();
        if done.is_err() {
            let log = std::mem::take(&mut s.log);
            *s = State { log, ..before };
        }
        s.touched.clear();
        s.new.clear();
        s.attached.clear();
        s.local.clear();
        s.doomed = None;
        done
    }

    fn finish(&self) -> Result<(), String> {
        if let Some(e) = self.state.borrow().doomed.clone() {
            return Err(e);
        }
        let ending = std::mem::take(&mut self.state.borrow_mut().ending);
        for (id, room) in ending {
            let mut s = self.state.borrow_mut();
            if !s.kept.contains(&id) {
                let o = s.objects.get_mut(&id).unwrap();
                o.rooms.retain(|r| *r != room);
            }
        }
        let touched = self.state.borrow().touched.clone();
        let changed: Vec<&String> = touched
            .keys()
            .filter(|id| {
                self.state
                    .borrow()
                    .objects
                    .get(*id)
                    .is_some_and(|o| o.t == CORRESPONDENCE)
            })
            .collect();
        // the placement rule `inOwnRoom`, as the module's first account
        assert!(MANIFEST.contains(
            r#"{ name: "inOwnRoom", type: "post:Correspondence", on: "room", action: "place", target: "room" }"#
        ));
        for id in &changed {
            let Some(room) = self.state.borrow().refs(id, "room").first().cloned() else {
                return Err(kernel_error("integrity.violated", json!({ "end": "room" })));
            };
            self.need(
                "post:system",
                "place",
                CORRESPONDENCE,
                std::slice::from_ref(&room),
            )?;
            let mut s = self.state.borrow_mut();
            let o = s.objects.get_mut(*id).unwrap();
            if !o.rooms.contains(&room) {
                o.rooms.push(room);
            }
        }
        if !changed.is_empty() {
            let list: Vec<Value> = changed
                .iter()
                .map(|id| {
                    let by: Vec<&String> = touched[*id].iter().collect();
                    let by = if by.len() == 1 {
                        json!(by[0])
                    } else {
                        json!(by)
                    };
                    let new = self.state.borrow().new.contains(*id);
                    let kinds = if new {
                        json!(["create", "link"])
                    } else {
                        json!(["update", "link"])
                    };
                    json!({ "id": id, "deleted": false, "by": by, "kinds": kinds })
                })
                .collect();
            let mut h = self.handle("post:system", "checkCorrespondence");
            h.read_only = true;
            dispatch(
                &h,
                "checkCorrespondence",
                &json!({ "phase": "transaction", "type": CORRESPONDENCE, "changed": list }),
            )?;
        }
        let lines: Vec<Value> = touched
            .iter()
            .filter(|(id, _)| {
                self.state
                    .borrow()
                    .objects
                    .get(*id)
                    .is_some_and(|o| o.t == INCOMING)
            })
            .map(|(id, by)| {
                let kinds = if self.state.borrow().new.contains(id) {
                    ["create"]
                } else {
                    ["update"]
                };
                let attached = self.state.borrow().attached.get(id).cloned();
                json!({ "id": id, "deleted": false, "by": by, "kinds": kinds, "attached": attached })
            })
            .collect();
        self.check_out(&touched)?;
        if !lines.is_empty() {
            let mut h = self.handle("post:system", "checkIncoming");
            h.read_only = true;
            let params = json!({ "phase": "transaction", "type": INCOMING, "changed": lines });
            dispatch(&h, "checkIncoming", &params)?;
        }
        Ok(())
    }

    fn check_out(&self, touched: &BTreeMap<String, BTreeSet<String>>) -> Result<(), String> {
        let lines: Vec<Value> = {
            let s = self.state.borrow();
            let is_line = |id: &String| s.objects.get(id).is_some_and(|o| o.t == OUTGOING);
            let kind = |id| {
                if s.new.contains(id) {
                    "create"
                } else {
                    "update"
                }
            };
            touched
                .iter()
                .filter(|(id, _)| is_line(id))
                .map(
                    |(id, by)| json!({ "id": id, "deleted": false, "by": by, "kinds": [kind(id)] }),
                )
                .collect()
        };
        if lines.is_empty() {
            return Ok(());
        }
        let mut h = self.handle("post:system", "checkOutgoing");
        h.read_only = true;
        let params = json!({ "phase": "transaction", "type": OUTGOING, "changed": lines });
        dispatch(&h, "checkOutgoing", &params).map(|_| ())
    }

    /// An operation called with a request of its own.
    fn call(&self, account: &str, op: &str, params: Value) -> Result<Value, String> {
        self.order_of(account, op, |h| dispatch(h, op, &params))
    }

    /// A plain order of an account, as through the API.
    fn plain(&self, account: &str, ops: Value) -> Result<Value, String> {
        self.order_of(account, "setUp", |h| h.order(&ops))
    }

    /// Whether `account` holds `art` on one of `types` at one of `rooms`.
    fn holds(&self, account: &str, art: &str, types: &[&str], rooms: &[String]) -> bool {
        if account == "admin" {
            return true;
        }
        let s = self.state.borrow();
        let above: BTreeSet<String> = rooms.iter().flat_map(|r| s.above(r)).collect();
        for c in s.carriers(account) {
            for a in s.refs(&c, "assignments") {
                let a = &s.objects[&a];
                let fixed = a.attrs.get("profileRooms") == Some(&json!(true));
                for r in &self.profiles[a.attrs["profile"].as_str().unwrap()] {
                    let at = if fixed {
                        r.room.clone()
                    } else {
                        a.rooms.first().cloned()
                    };
                    if at.is_some_and(|x| above.contains(&x))
                        && r.arts
                            .iter()
                            .any(|x| x == art || (art == "read" && x == "write"))
                        && r.types
                            .iter()
                            .any(|x| x == "*" || types.contains(&x.as_str()))
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn need(&self, account: &str, art: &str, t: &str, rooms: &[String]) -> Result<(), String> {
        if self.holds(account, art, &[t], rooms) {
            return Ok(());
        }
        Err(kernel_error(
            "rights.denied",
            json!({ "account": account, "art": art, "type": t, "rooms": rooms }),
        ))
    }

    fn reads(&self, account: &str, id: &str) -> bool {
        let Some(o) = self.state.borrow().objects.get(id).cloned() else {
            return false;
        };
        // an account reads itself
        id == account || self.holds(account, "read", &lineage(&o.t), &o.rooms)
    }

    /// Nobody hands on a right they do not hold: `profile` at `room`.
    fn may_hand_on(&self, account: &str, profile: &str, room: &str) -> Result<(), String> {
        for r in &self.profiles[profile] {
            for (a, t) in r
                .arts
                .iter()
                .flat_map(|a| r.types.iter().map(move |t| (a, t)))
            {
                if !self.holds(account, a, &[t], &[room.to_string()]) {
                    return Err(kernel_error(
                        "grant.beyond_own",
                        json!({ "art": a, "type": t }),
                    ));
                }
            }
        }
        Ok(())
    }
}

fn not_found(id: &str) -> String {
    kernel_error("object.not_found", json!({ "id": id }))
}

impl Handle<'_> {
    /// What `dms` does for the module a channel belongs to: `place` and `remove` in the module's
    /// rooms are asked of the caller, the room of the channel is the matter of `dms`.
    fn channel_call(&self, op: &str, params: &Value) -> Result<Value, String> {
        let id = params["id"].as_str().unwrap();
        assert!(self.account.starts_with("post:"), "only module code");
        let o = self.live(id)?;
        let k = self.kernel;
        let own = |c: &str| k.obj(c).more.contains_key("post:PostChannel");
        let refuse = |e: &str| Err(kernel_error(e, json!({ "id": id })));
        if k.state.borrow().frozen.contains(id) {
            return refuse("dms.frozen_in_channel");
        }
        match op {
            "dms:adoptChannel" => {
                let room = params["room"].as_str().unwrap();
                k.need(&self.account, "write", "post:PostChannel", &o.rooms)?;
                assert!(own(id) && o.rooms == [room] && o.attrs["name"] == params["name"]);
                let mut s = k.state.borrow_mut();
                s.link("dms:Channel.channelRoom", id, room);
                Ok(json!({ "id": id, "room": room, "adopted": true }))
            }
            "dms:releaseFromChannel" => {
                let room = params["room"].as_str().unwrap();
                let Some(channel) = k.refs(id, "channel").pop() else {
                    return refuse("dms.not_in_channel");
                };
                if !own(&channel) {
                    return refuse("rights.denied");
                }
                let from = k.refs(&channel, "channelRoom").remove(0);
                self.order(&json!([{ "op": "place", "id": id, "room": room }]))?;
                let mut s = k.state.borrow_mut();
                s.ending.insert((id.into(), from));
                s.drop_refs(id, "channel", &channel);
                s.drop_refs(&channel, "arrivals", id);
                s.link("dms:Channel.channelReleased", &channel, id);
                Ok(json!({ "id": id, "more": true, "next": { "id": id, "at": 50 } }))
            }
            "dms:returnToChannel" => {
                let channel = params["channel"].as_str().unwrap();
                if k.refs(id, "releasedFrom") != [channel] {
                    return refuse("dms.not_released");
                }
                let room = k.refs(channel, "channelRoom").remove(0);
                {
                    let mut s = k.state.borrow_mut();
                    s.objects.get_mut(id).unwrap().rooms.push(room);
                    s.drop_refs(id, "releasedFrom", channel);
                    s.drop_refs(channel, "channelReleased", id);
                    s.link("dms:Document.channel", id, channel);
                }
                self.order(&json!([{ "op": "remove", "id": id, "room": params["from"] }]))?;
                Ok(json!({ "id": id, "channel": channel }))
            }
            other => panic!("unknown operation {other}"),
        }
    }

    fn live(&self, id: &str) -> Result<Obj, String> {
        self.kernel
            .state
            .borrow()
            .objects
            .get(id)
            .cloned()
            .ok_or_else(|| not_found(id))
    }

    fn touch(&self, id: &str) {
        let mut s = self.kernel.state.borrow_mut();
        s.touched
            .entry(id.into())
            .or_default()
            .insert(self.account.clone());
    }

    /// Write on an object, which `create` covers for one of the same order.
    fn may_write(&self, id: &str, o: &Obj) -> Result<(), String> {
        let art = if GRANT_TYPES.contains(&o.t.as_str()) {
            "grant"
        } else {
            "write"
        };
        let new = self.kernel.state.borrow().new.contains(id);
        if new
            && self
                .kernel
                .holds(&self.account, "create", &[&o.t], &o.rooms)
        {
            return Ok(());
        }
        // whoever writes the whole writes its parts
        if o.t == PROOF && self.kernel.holds(&self.account, art, &[OUTGOING], &o.rooms) {
            return Ok(());
        }
        self.kernel.need(&self.account, art, &o.t, &o.rooms)
    }

    fn apply(&self, op: &Value, names: &mut Map<String, Value>) -> Result<(), String> {
        let k = self.kernel;
        let id_of = |key: &str| {
            let x = op[key]
                .as_str()
                .unwrap_or_else(|| panic!("{key} missing in {op}"));
            names
                .get(x)
                .and_then(Value::as_str)
                .unwrap_or(x)
                .to_string()
        };
        match op["op"].as_str().unwrap() {
            "create" => {
                let room = id_of("room");
                self.live(&room)?;
                let mut types = op["types"].as_object().unwrap().iter();
                let (t, values) = types.next().unwrap();
                let more: Vec<_> = types.collect();
                for (t, _) in &more {
                    k.need(&self.account, "create", t, std::slice::from_ref(&room))?;
                }
                let art = if GRANT_TYPES.contains(&t.as_str()) {
                    "grant"
                } else {
                    "create"
                };
                k.need(&self.account, art, t, std::slice::from_ref(&room))?;
                for (t, _) in &more {
                    self.hooks("before", "create", "", t, None, op)?;
                }
                for unique in ["key", "name", "submissionKey"] {
                    let same = |o: &Obj| o.t == *t && o.attrs.get(unique) == values.get(unique);
                    let applies = unique != "name" || t == "base:Group";
                    if applies
                        && values.get(unique).is_some()
                        && k.state.borrow().objects.values().any(same)
                    {
                        return Err(kernel_error(
                            "value.not_unique",
                            json!({ "attribute": unique }),
                        ));
                    }
                }
                let mut s = k.state.borrow_mut();
                if t == CONFIG && s.objects.values().any(|o| o.t == CONFIG) {
                    return Err(kernel_error("config.exists", json!({})));
                }
                s.next += 1;
                let id = format!("id-{}", s.next);
                s.put(&id, t, &room, values.clone());
                for (t, values) in more {
                    let values = values.as_object().unwrap().clone();
                    s.objects
                        .get_mut(&id)
                        .unwrap()
                        .more
                        .insert(t.clone(), values);
                }
                s.new.insert(id.clone());
                let local = op["ref"].as_str().unwrap().to_string();
                if !s.local.insert(local.clone()) {
                    return Err(kernel_error("order.duplicate_ref", json!({ "ref": local })));
                }
                names.insert(local, json!(id));
                drop(s);
                self.touch(&id);
                self.hook("create", &id, t, None)?;
            }
            "link" => {
                let name = op["reference"].as_str().unwrap();
                let (from, to) = (id_of("from"), id_of("to"));
                let (end, _, target) = reference(name);
                let (a, b) = (self.live(&from)?, self.live(&to)?);
                if !lineage(&b.t).contains(&target) {
                    return Err(kernel_error("reference.wrong_type", json!({ "id": to })));
                }
                if name == "post:Correspondence.room" && !self.account.starts_with("post:") {
                    return Err(kernel_error(
                        "placement.end_reserved",
                        json!({ "end": "room" }),
                    ));
                }
                self.hooks("before", "link", &from, &a.t, Some((end, &to)), op)?;
                // the end of an attached type is written with the right on that type
                match name.split('.').next().unwrap() {
                    "post:Suggestion" => {
                        assert!(a.more.contains_key("post:Suggestion"));
                        k.need(&self.account, "write", "post:Suggestion", &a.rooms)?;
                    }
                    _ => self.may_write(&from, &a)?,
                }
                if !k.reads(&self.account, &to) {
                    return Err(kernel_error(
                        "rights.denied",
                        json!({ "account": self.account, "art": "read", "id": to }),
                    ));
                }
                if name == "base:GroupMembership.group" {
                    for x in k.refs(&to, "assignments") {
                        let x = k.obj(&x);
                        k.may_hand_on(
                            &self.account,
                            x.attrs["profile"].as_str().unwrap(),
                            &x.rooms[0],
                        )?;
                    }
                }
                if name == "base:Assignment.holder" {
                    k.may_hand_on(
                        &self.account,
                        a.attrs["profile"].as_str().unwrap(),
                        &a.rooms[0],
                    )?;
                }
                k.state.borrow_mut().link(name, &from, &to);
                self.touch(&from);
                self.hook("link", &from, &a.t, Some((end, &to)))?;
            }
            "unlink" => {
                let (id, end) = (id_of("id"), op["end"].as_str().unwrap());
                let o = self.live(&id)?;
                if op["target"].is_null() {
                    let (t, back) = match end {
                        "assignees" => ("tasks:Task", "assignedTasks"),
                        "concerns" => ("tasks:Task", "relatedTasks"),
                        "editor" => ("tasks:Task", "taskEdits"),
                        "escalateTo" => ("tasks:Task", "escalationTasks"),
                        "printedBy" => (OUTGOING, "printedLetters"),
                        "suggestedCorrespondence" => ("post:Suggestion", "suggestions"),
                        "suggestedConcerns" => ("post:Suggestion", "letterSuggestions"),
                        other => panic!("no unlink of all at {other}"),
                    };
                    if t != OUTGOING {
                        assert_eq!(op["reference"], json!(format!("{t}.{end}")));
                    }
                    k.need(&self.account, "write", t, &o.rooms)?;
                    for x in k.refs(&id, end) {
                        k.state.borrow_mut().drop_refs(&id, end, &x);
                        k.state.borrow_mut().drop_refs(&x, back, &id);
                    }
                    return Ok(());
                }
                let target = id_of("target");
                self.may_write(&id, &o)?;
                if !k.refs(&id, end).contains(&target) {
                    return Err(kernel_error("reference.not_found", json!({ "end": end })));
                }
                self.hooks("before", "unlink", &id, &o.t, Some((end, &target)), op)?;
                let (_, back, _) = reference(&format!("{}.{end}", o.t));
                k.state.borrow_mut().drop_refs(&id, end, &target);
                k.state.borrow_mut().drop_refs(&target, back, &id);
                self.touch(&id);
                self.hook("unlink", &id, &o.t, Some((end, &target)))?;
            }
            "place" | "remove" => {
                let (id, room) = (id_of("id"), id_of("room"));
                let o = self.live(&id)?;
                self.live(&room)?;
                let art = op["op"].as_str().unwrap();
                for t in std::iter::once(&o.t).chain(o.more.keys()) {
                    if t == "tasks:Open" {
                        continue; // the kernel lets it pass, seen with recordSent
                    }
                    k.need(&self.account, art, t, std::slice::from_ref(&room))?;
                }
                let mut guard = k.state.borrow_mut();
                let s = &mut *guard;
                let rooms = &mut s.objects.get_mut(&id).unwrap().rooms;
                if art == "place" {
                    if !rooms.contains(&room) {
                        rooms.push(room);
                    }
                } else if s.kept.contains(&id) {
                    // a rule of `dms` places it there as well: the room stays
                } else if !rooms.contains(&room) {
                    return Err(kernel_error("object.not_in_room", json!({ "id": id })));
                } else if rooms.len() == 1 {
                    return Err(kernel_error("object.last_room", json!({ "id": id })));
                } else {
                    rooms.retain(|r| *r != room);
                }
                drop(guard);
                self.touch(&id);
            }
            "attach" | "detach" => {
                let (id, t) = (id_of("id"), op["type"].as_str().unwrap());
                let o = self.live(&id)?;
                let attach = op["op"] == "attach";
                let art = if attach { "create" } else { "delete" };
                let on = if attach { "create" } else { "delete" };
                self.hooks("before", on, &id, t, None, op)?;
                k.need(&self.account, art, t, &o.rooms)?;
                if attach == o.more.contains_key(t) {
                    return Err(kernel_error("type.state", json!({ "id": id, "type": t })));
                }
                let ends: &[&str] = match t {
                    "post:Suggestion" => &["suggestedCorrespondence", "suggestedConcerns"],
                    _ => &["assignees", "concerns", "editor", "escalateTo"],
                };
                if !attach && ends.iter().any(|end| !k.refs(&id, end).is_empty()) {
                    return Err(kernel_error("reference.type_lost", json!({ "id": id })));
                }
                let mut s = k.state.borrow_mut();
                // `tasks` marks an open task with a type of its own
                if attach {
                    let types = s.attached.entry(id.clone()).or_default();
                    types.push(t.into());
                    let more = &mut s.objects.get_mut(&id).unwrap().more;
                    more.insert(t.into(), op["values"].as_object().unwrap().clone());
                    if t == "tasks:Task" {
                        more.insert("tasks:Open".into(), Map::new());
                    }
                } else {
                    let more = &mut s.objects.get_mut(&id).unwrap().more;
                    more.remove(t);
                    if t == "tasks:Task" {
                        more.remove("tasks:Open");
                    }
                }
                drop(s);
                self.touch(&id);
            }
            "update" => {
                let id = id_of("id");
                let o = self.live(&id)?;
                self.hooks("before", "update", &id, &o.t, None, op)?;
                for (t, values) in op["types"].as_object().unwrap() {
                    if *t == o.t {
                        self.may_write(&id, &o)?;
                    } else {
                        k.need(&self.account, "write", t, &o.rooms)?;
                    }
                    let mut s = k.state.borrow_mut();
                    let x = s.objects.get_mut(&id).unwrap();
                    let attrs = if *t == o.t {
                        &mut x.attrs
                    } else {
                        x.more.get_mut(t).expect("the type is attached")
                    };
                    for (key, v) in values.as_object().unwrap() {
                        attrs.insert(key.clone(), v.clone());
                    }
                }
                self.touch(&id);
            }
            "delete" => {
                let id = id_of("id");
                let o = self.live(&id)?;
                let types: Vec<&String> = std::iter::once(&o.t).chain(o.more.keys()).collect();
                let one = k.state.borrow().one_type_deletes;
                for t in &types {
                    self.hooks("before", "delete", &id, t, None, op)?;
                }
                if one
                    && !types
                        .iter()
                        .any(|t| k.holds(&self.account, "delete", &[t], &o.rooms))
                {
                    return Err(kernel_error("rights.denied", json!({ "id": id })));
                }
                // letters to be sent go on below, with the links they end
                if one && o.t != OUTGOING {
                    k.state.borrow_mut().objects.remove(&id);
                    return Ok(());
                }
                if [OUTGOING, "dms:Document"].contains(&o.t.as_str()) {
                    for t in std::iter::once(&o.t).chain(o.more.keys()) {
                        k.need(&self.account, "delete", t, &o.rooms)?;
                    }
                    let mut s = k.state.borrow_mut();
                    assert!(!s.frozen.contains(&id), "a frozen object is not deleted");
                    for x in s.objects.values_mut() {
                        for ends in x.refs.values_mut() {
                            ends.retain(|e| *e != id);
                        }
                    }
                    s.objects.remove(&id);
                    s.touched.remove(&id);
                    return Ok(());
                }
                assert_eq!(
                    o.t, "base:GroupMembership",
                    "the module deletes memberships, letters and lines only"
                );
                k.need(&self.account, "grant", &o.t, &o.rooms)?;
                let mut s = k.state.borrow_mut();
                for (end, back) in [("group", "memberships"), ("member", "groupMemberships")] {
                    for x in s.refs(&id, end) {
                        s.drop_refs(&x, back, &id);
                    }
                }
                s.objects.remove(&id);
            }
            "content" => {
                let id = id_of("id");
                let o = self.live(&id)?;
                self.may_write(&id, &o)?;
                let sha = op["ticket"].as_str().unwrap().strip_prefix("tk_").unwrap();
                assert!(op["mediaType"].is_string());
                k.state.borrow_mut().contents.insert(id, sha.into());
            }
            "freeze" => {
                let id = id_of("id");
                let o = self.live(&id)?;
                k.need(&self.account, "freeze", &o.t, &o.rooms)?;
                let mut s = k.state.borrow_mut();
                if s.busy.contains(&id) {
                    return Err(kernel_error("object.no_freeze", json!({ "id": id })));
                }
                s.frozen.insert(id);
            }
            "hold" => {
                let id = id_of("id");
                let o = self.live(&id)?;
                if !k.reads(&self.account, &id) {
                    return Err(not_found(&id));
                }
                k.need(&self.account, "write", &o.t, &o.rooms)?;
                let mut s = k.state.borrow_mut();
                // whoever held it before has committed by now
                let (now, later) = std::mem::take(&mut s.meanwhile)
                    .into_iter()
                    .partition(|(x, _)| *x == id);
                s.meanwhile = later;
                let now: Vec<(String, Meanwhile)> = now;
                for (_, f) in now {
                    f(&mut s);
                }
            }
            other => panic!("unknown operation {other}"),
        }
        Ok(())
    }

    /// The `after` hooks of the manifest for one operation, in the identity of the order.
    fn hook(&self, on: &str, id: &str, t: &str, link: Option<(&str, &str)>) -> Result<(), String> {
        self.hooks("after", on, id, t, link, &Value::Null)
    }

    /// The hooks of one phase; those of `before` only read.
    fn hooks(
        &self,
        phase: &str,
        on: &str,
        id: &str,
        t: &str,
        link: Option<(&str, &str)>,
        op: &Value,
    ) -> Result<(), String> {
        for h in entries("hooks") {
            let end = link.map(|(e, _)| json!(e)).unwrap_or(Value::Null);
            if h["phase"] == phase && h["type"] == t && h["on"] == on && h["end"] == end {
                let params = json!({ "phase": phase, "on": on, "type": t, "id": id, "end": end, "other": link.map(|l| l.1), "op": op });
                let name = h["op"].as_str().unwrap();
                let mut handle = self.kernel.handle(&self.account, name);
                handle.read_only = phase == "before";
                dispatch(&handle, name, &params)?;
            }
        }
        Ok(())
    }
}

impl Handle<'_> {
    /// The named filters `toFreeze` and `proofDue`, as written in the manifest.
    fn due(&self, t: &str, filter: &Value) -> Result<Value, String> {
        assert!(MANIFEST.contains(r#"toFreeze: { type: "dms:Document", where: "_frozen = false and _freezable = true and (outgoingLetters.sentOn.exists() or proofOfSending.receivedOn.exists())" }"#));
        assert!(
            MANIFEST.contains(r#"proofDue: { type: "post:Proof", where: "askOn <= today()" }"#)
        );
        let today = self.time()?["today"].as_str().unwrap().to_string();
        let freeze = filter["where"] == "@post:toFreeze";
        assert!(freeze || filter["where"] == "@post:proofDue");
        let s = self.kernel.state.borrow();
        let set = |id: &String, end: &str, key: &str| {
            s.refs(id, end)
                .iter()
                .any(|x| s.objects[x].attrs.get(key).is_some_and(|v| !v.is_null()))
        };
        let hit = |id: &String, o: &Obj| match freeze {
            true => {
                !s.frozen.contains(id)
                    && !s.busy.contains(id)
                    && (set(id, "outgoingLetters", "sentOn")
                        || set(id, "proofOfSending", "receivedOn"))
            }
            false => o
                .attrs
                .get("askOn")
                .and_then(Value::as_str)
                .is_some_and(|d| d <= today.as_str()),
        };
        let items: Vec<Value> = s
            .objects
            .iter()
            .filter(|(id, o)| o.t == t && hit(id, o) && self.kernel.reads(&self.account, id))
            .take(filter["limit"].as_u64().unwrap() as usize)
            .map(|(id, _)| json!({ "id": id }))
            .collect();
        Ok(json!({ "items": items, "next": null }))
    }

    /// The named filter `toTakeIn`, as written in the manifest.
    fn waiting(&self, t: &str, filter: &Value) -> Result<Value, String> {
        if filter["where"] != "@post:toTakeIn" {
            return self.due(t, filter);
        }
        assert_eq!(
            (t, &filter["where"]),
            ("dms:Document", &json!("@post:toTakeIn"))
        );
        assert!(MANIFEST.contains(r#"where: "_createdAt >= channel.from and incomingLetter.empty() and container.empty() and duplicateOf.empty() and clonedFrom.empty()""#));
        let s = self.kernel.state.borrow();
        let from = |o: &Obj| {
            let channel = o.refs.get("channel")?.first()?;
            let from = &s.objects[channel].more.get("post:PostChannel")?["from"];
            Some(from.as_str()?.to_string())
        };
        let empty = |o: &Obj, end: &str| o.refs.get(end).is_none_or(Vec::is_empty);
        let items: Vec<Value> = s
            .objects
            .iter()
            .filter(|(_, o)| o.t == t)
            .filter(|(_, o)| {
                from(o).is_some_and(|f| o.attrs["_createdAt"].as_str().unwrap() >= f.as_str())
            })
            .filter(|(_, o)| {
                ["incomingLetter", "duplicateOf", "clonedFrom"]
                    .iter()
                    .all(|e| empty(o, e))
            })
            .filter(|(id, _)| self.kernel.reads(&self.account, id))
            .take(filter["limit"].as_u64().unwrap() as usize)
            .map(|(id, _)| json!({ "id": id }))
            .collect();
        Ok(json!({ "items": items, "next": null }))
    }
}

impl Host for Handle<'_> {
    fn me(&self) -> String {
        self.account.clone()
    }

    fn get(&self, id: &str) -> Result<Value, String> {
        let o = self.live(id)?;
        if !self.kernel.reads(&self.account, id) {
            return Err(not_found(id));
        }
        let readable = |t: &&str| {
            id == self.account || self.kernel.holds(&self.account, "read", &[t], &o.rooms)
        };
        let mut parts: Vec<Value> = lineage(&o.t)
            .into_iter()
            .filter(readable)
            .map(|t| json!({ "type": t, "attributes": if t == o.t { json!(o.attrs) } else { json!({}) } }))
            .collect();
        for (t, values) in &o.more {
            if readable(&t.as_str()) {
                parts.push(json!({ "type": t, "attributes": values }));
            }
        }
        let refs: Map<String, Value> = o
            .refs
            .iter()
            .map(|(e, v)| {
                let v: Vec<&String> = v
                    .iter()
                    .filter(|x| self.kernel.reads(&self.account, x))
                    .take(100)
                    .collect();
                (e.clone(), json!(v))
            })
            .collect();
        let rooms: Vec<&String> = o
            .rooms
            .iter()
            .filter(|r| self.kernel.reads(&self.account, r))
            .collect();
        let placements: Vec<Value> = {
            let s = self.kernel.state.borrow();
            let rule = |r: &str| s.ending.contains(&(id.into(), r.into()));
            let origin = |r: &str| if rule(r) { "rule" } else { "own" };
            let one = |r: &&String| json!({ "room": r, "origin": origin(r) });
            rooms.iter().map(one).collect()
        };
        let mut view = json!({ "id": id, "rooms": rooms, "placements": placements, "parts": parts, "references": refs });
        if let Some(sha) = self.kernel.state.borrow().contents.get(id) {
            view["content"] = json!({ "sha256": sha, "mediaType": if sha == "zip" { "application/zip" } else { "application/pdf" }, "filename": "letter.pdf", "size": 1 });
        }
        Ok(view)
    }

    fn query(&self, t: &str, filter: &Value) -> Result<Value, String> {
        if !filter["where"].is_null() {
            return self.waiting(t, filter);
        }
        let want = filter["equals"].as_object().unwrap();
        let mut ids = self.kernel.all(t);
        ids.extend(
            self.kernel
                .state
                .borrow()
                .objects
                .iter()
                .filter(|(_, o)| o.more.contains_key(t))
                .map(|(id, _)| id.clone()),
        );
        let hit = |id: &&String| {
            let o = self.kernel.obj(id);
            self.kernel.holds(&self.account, "read", &[t], &o.rooms)
                && want.iter().all(|(k, v)| o.attrs.get(k) == Some(v))
        };
        Ok(ids
            .iter()
            .filter(hit)
            .map(|id| json!({ "id": id }))
            .collect())
    }

    fn ends(&self, id: &str, end: &str, offset: u32, limit: u32) -> Result<Value, String> {
        assert!((1..=500).contains(&limit));
        let o = self.live(id)?;
        if !self.kernel.reads(&self.account, id) {
            return Err(not_found(id));
        }
        let ids = o.refs.get(end).cloned().unwrap_or_default();
        let shown = ids.iter().filter(|x| self.kernel.reads(&self.account, x));
        Ok(shown
            .skip(offset as usize)
            .take(limit as usize)
            .map(|x| json!(x))
            .collect())
    }

    fn order(&self, ops: &Value) -> Result<Value, String> {
        assert!(!self.read_only, "a transaction hook only reads");
        let list = ops.as_array().unwrap();
        let assigns = list
            .iter()
            .any(|o| o["types"].get("base:Assignment").is_some());
        let mut names = Map::new();
        let mut done = Ok(());
        if assigns && list.len() != 2 {
            done = Err(kernel_error("assignment.alone", json!({})));
        }
        for op in list {
            if done.is_ok() {
                self.kernel
                    .state
                    .borrow_mut()
                    .log
                    .push((self.account.clone(), op.clone()));
                done = self.apply(op, &mut names);
            }
        }
        if let Err(e) = done {
            self.kernel
                .state
                .borrow_mut()
                .doomed
                .get_or_insert(e.clone());
            return Err(e);
        }
        Ok(Value::Object(names))
    }

    fn rooms(&self) -> Result<Value, String> {
        Ok(ROOMS
            .iter()
            .map(|r| (r.to_string(), json!(r)))
            .collect::<Map<_, _>>()
            .into())
    }

    fn may(&self, id: &str, art: &str) -> Result<bool, String> {
        let Ok(o) = self.live(id) else {
            return Ok(false);
        };
        Ok(match art.split_once('@') {
            // asked on a room: may an object of the type be created in it
            Some(("create", t)) => {
                self.kernel
                    .holds(&self.account, "create", &[t], &[id.to_string()])
            }
            Some((art, t)) => {
                (lineage(&o.t).contains(&t) || o.more.contains_key(t))
                    && self.kernel.holds(&self.account, art, &[t], &o.rooms)
            }
            None => {
                // `write` and `freeze` ask for each type the object carries
                std::iter::once(&o.t)
                    .chain(o.more.keys())
                    .all(|t| self.kernel.holds(&self.account, art, &[t], &o.rooms))
                    && !(art == "freeze" && self.kernel.state.borrow().busy.contains(id))
            }
        })
    }

    fn call(&self, op: &str, params: &Value) -> Result<Value, String> {
        if op != "dms:alignRooms" {
            return self.channel_call(op, params);
        }
        let id = params["id"].as_str().unwrap();
        self.get(id)?;
        let mut s = self.kernel.state.borrow_mut();
        s.aligned.push(id.into());
        // the first answer leaves something over
        Ok(match params["at"].as_u64() {
            None => json!({ "placed": 50, "more": true, "next": { "id": id, "at": 50 } }),
            Some(_) => json!({ "placed": 1 }),
        })
    }

    fn content_ticket(&self, id: &str) -> Result<String, String> {
        let view = self.get(id)?;
        Ok(format!(
            "tk_{}",
            view["content"]["sha256"].as_str().unwrap()
        ))
    }

    fn time(&self) -> Result<Value, String> {
        let s = self.kernel.state.borrow();
        let today = if s.today.is_empty() {
            "2026-12-24"
        } else {
            &s.today
        };
        Ok(json!({ "zone": "Europe/Berlin", "now": format!("{today}T08:00:00Z"), "today": today }))
    }

    fn carrier(&self, name: &str) -> Result<Box<dyn Host + '_>, String> {
        assert!(
            self.impersonates.iter().any(|x| x == name),
            "the operation may not act as {name}"
        );
        Ok(Box::new(Handle {
            kernel: self.kernel,
            account: format!("post:{name}"),
            impersonates: vec![],
            read_only: self.read_only,
        }))
    }
}

// ---------- helpers ----------

/// Opens a correspondence with `city` read by `members`.
fn opened(k: &Kernel, members: &[&str]) -> String {
    let r = k
        .call(
            "office",
            "openCorrespondence",
            json!({ "withCompany": "city", "members": members }),
        )
        .unwrap();
    assert_eq!(r["created"], true);
    r["id"].as_str().unwrap().into()
}

/// The members of the group in the room of a correspondence.
fn group_members(k: &Kernel, id: &str) -> Vec<String> {
    let name = json!(format!("post:{id}:correspondents"));
    let groups = k.all("base:Group");
    let g = groups
        .iter()
        .find(|g| k.obj(g).attrs["name"] == name)
        .expect("a group");
    let mut out: Vec<String> = k
        .refs(g, "memberships")
        .iter()
        .flat_map(|m| k.refs(m, "member"))
        .collect();
    out.sort();
    out
}

/// Runs `f`, which must be refused with `id`, and checks that it changed nothing.
fn refused(k: &Kernel, id: &str, f: impl FnOnce(&Kernel) -> Result<Value, String>) {
    let before = k.state.borrow().objects.clone();
    assert_eq!(error_id(f(k)), id);
    assert!(
        before == k.state.borrow().objects,
        "a refused order changed something"
    );
}

/// Like `refused`, for a caller without the right: nothing was even tried.
fn turned_away(k: &Kernel, account: &str, op: &str, params: Value) {
    k.state.borrow_mut().log.clear();
    refused(k, "post.not_permitted", |k| k.call(account, op, params));
    assert!(
        k.state.borrow().log.is_empty(),
        "something was written before the check"
    );
}

// ---------- opening ----------

#[test]
fn opening_builds_room_group_memberships_and_assignment() {
    let k = Kernel::new();
    let id = opened(&k, &["ben", "dora"]);
    let c = k.obj(&id);
    assert_eq!(c.attrs["name"], "Building Authority");
    assert_eq!(c.attrs["key"], "city:");
    assert!(!c.attrs.contains_key("topic"));
    assert_eq!(k.refs(&id, "withCompany"), ["city"]);
    assert_eq!(k.refs(&id, "members"), ["ben", "dora"]);
    let room = k.refs(&id, "room").remove(0);
    assert_eq!(c.rooms, ["post-directory".to_string(), room.clone()]);
    assert_eq!(k.obj(&room).rooms, ["post-letters"]);
    assert_eq!(k.refs(&room, "parent"), ["post-letters"]);
    assert_eq!(group_members(&k, &id), ["ben", "dora"]);
    let assignments: Vec<Obj> = k.all("base:Assignment").iter().map(|a| k.obj(a)).collect();
    let here: Vec<&Obj> = assignments
        .iter()
        .filter(|a| a.rooms == [room.clone()])
        .collect();
    assert_eq!(here.len(), 1);
    assert_eq!(here[0].attrs["profile"], "post:correspondent");
    // its members read it and what lies in its room; nobody else reads the room
    let rooms = [room];
    assert!(k.holds("ben", "read", &["dms:Document"], &rooms));
    for other in ["office", "boss", "nobody", "rita"] {
        assert!(
            !k.holds(other, "read", &["dms:Document"], &rooms),
            "{other}"
        );
    }
}

#[test]
fn opening_again_finds_it_and_keeps_its_members() {
    let k = Kernel::new();
    let id = opened(&k, &["ben"]);
    let before = k.state.borrow().objects.clone();
    let again = k.call(
        "office",
        "openCorrespondence",
        json!({ "withCompany": "city", "topic": "  ", "members": ["dora"] }),
    );
    assert_eq!(again.unwrap(), json!({ "id": id, "created": false }));
    assert!(before == k.state.borrow().objects);
}

#[test]
fn a_topic_makes_a_correspondence_of_its_own() {
    let k = Kernel::new();
    let general = opened(&k, &["ben"]);
    let open = |topic: &str| {
        k.call(
            "office",
            "openCorrespondence",
            json!({ "withCompany": "city", "topic": topic, "members": ["dora"] }),
        )
        .unwrap()
    };
    let staff = open(" Personnel   files ");
    assert_eq!(staff["created"], true);
    let id = staff["id"].as_str().unwrap();
    assert_ne!(id, general);
    assert_eq!(k.obj(id).attrs["topic"], "Personnel files");
    assert_eq!(
        k.obj(id).attrs["name"],
        "Building Authority (Personnel files)"
    );
    // spelling makes no second one
    assert_eq!(
        open("personnel FILES"),
        json!({ "id": id, "created": false })
    );
    // the members of one do not read the other
    let room = k.refs(id, "room");
    assert!(!k.holds("ben", "read", &["dms:Document"], &room));
}

#[test]
fn a_person_is_named_last_name_first() {
    let k = Kernel::ready();
    for (person, name) in [("smith", "Smith, Ann"), ("cher", "Cher")] {
        let r = k
            .call(
                "office",
                "openCorrespondence",
                json!({ "withPerson": person }),
            )
            .unwrap();
        let id = r["id"].as_str().unwrap();
        assert_eq!(k.obj(id).attrs["name"], name);
        assert_eq!(k.refs(id, "withPerson"), [person]);
    }
}

#[test]
fn without_members_the_default_members_read() {
    let k = Kernel::ready();
    for (i, params) in [
        json!({ "withCompany": "city" }),
        json!({ "withPerson": "smith", "members": [] }),
    ]
    .into_iter()
    .enumerate()
    {
        let r = k.call("office", "openCorrespondence", params).unwrap();
        let id = r["id"].as_str().unwrap();
        assert_eq!(k.refs(id, "members"), ["readers"], "{i}");
        assert_eq!(group_members(&k, id), ["readers"]);
        assert!(k.holds("rita", "read", &["dms:Document"], &k.refs(id, "room")));
    }
}

#[test]
fn without_members_and_default_members_it_is_refused() {
    let k = Kernel::new();
    refused(&k, "post.no_default_members", |k| {
        k.call(
            "office",
            "openCorrespondence",
            json!({ "withCompany": "city" }),
        )
    });
}

#[test]
fn only_the_post_office_opens() {
    let k = Kernel::ready();
    for account in ["nobody", "ben", "boss"] {
        turned_away(
            &k,
            account,
            "openCorrespondence",
            json!({ "withCompany": "city", "members": [account] }),
        );
    }
    // nor does a member of another correspondence
    opened(&k, &["ben"]);
    turned_away(
        &k,
        "ben",
        "openCorrespondence",
        json!({ "withPerson": "smith", "members": ["ben"] }),
    );
}

#[test]
fn opening_refuses_wrong_parameters() {
    let k = Kernel::ready();
    let many: Vec<String> = (0..=MAX_MEMBERS).map(|i| format!("m{i}")).collect();
    for (id, params) in [
        ("post.bad_params", json!({})),
        (
            "post.bad_params",
            json!({ "withPerson": "smith", "withCompany": "city" }),
        ),
        ("post.bad_params", json!({ "withPerson": 7 })),
        (
            "post.bad_params",
            json!({ "withCompany": "city", "topic": 1 }),
        ),
        (
            "post.bad_params",
            json!({ "withCompany": "city", "topic": "x".repeat(101) }),
        ),
        (
            "post.bad_params",
            json!({ "withCompany": "city", "members": "ben" }),
        ),
        (
            "post.bad_params",
            json!({ "withCompany": "city", "members": [1] }),
        ),
        (
            "post.bad_params",
            json!({ "withCompany": "city", "members": many }),
        ),
        ("post.wrong_type", json!({ "withPerson": "city" })),
        ("post.wrong_type", json!({ "withCompany": "smith" })),
        (
            "post.unknown_member",
            json!({ "withCompany": "city", "members": ["ben", "smith"] }),
        ),
        (
            "post.unknown_member",
            json!({ "withCompany": "city", "members": ["gone"] }),
        ),
        ("object.not_found", json!({ "withCompany": "gone" })),
    ] {
        refused(&k, id, |k| k.call("office", "openCorrespondence", params));
    }
}

#[test]
fn a_member_named_twice_joins_once() {
    let k = Kernel::new();
    let id = opened(&k, &["ben", "ben", "BEN"]);
    assert_eq!(k.refs(&id, "members"), ["ben"]);
    assert_eq!(group_members(&k, &id), ["ben"]);
}

#[test]
fn two_orders_opening_at_once_make_one() {
    let k = Kernel::ready();
    let config = k.config();
    // while this order waits for the settings, another one opens the same correspondence
    let other: Meanwhile = Rc::new(|s| {
        s.put(
            "theirs",
            CORRESPONDENCE,
            "post-directory",
            json!({ "key": "city:" }),
        )
    });
    k.state.borrow_mut().meanwhile.push((config, other));
    let r = k
        .call(
            "office",
            "openCorrespondence",
            json!({ "withCompany": "city" }),
        )
        .unwrap();
    assert_eq!(r, json!({ "id": "theirs", "created": false }));
    assert_eq!(k.all(CORRESPONDENCE), ["theirs"]);
}

#[test]
fn without_settings_nothing_opens() {
    let k = Kernel::ready();
    let config = k.config();
    k.state.borrow_mut().objects.remove(&config);
    refused(&k, "post.not_set_up", |k| {
        k.call(
            "office",
            "openCorrespondence",
            json!({ "withCompany": "city", "members": ["ben"] }),
        )
    });
}

// ---------- members ----------

#[test]
fn a_member_changes_the_members_and_the_group_follows() {
    let k = Kernel::new();
    let id = opened(&k, &["ben", "dora"]);
    let r = k
        .call(
            "dora",
            "changeMembers",
            json!({ "correspondence": id, "add": ["readers"], "remove": ["ben"] }),
        )
        .unwrap();
    assert_eq!(r, json!({ "members": ["dora", "readers"] }));
    assert_eq!(k.refs(&id, "members"), ["dora", "readers"]);
    assert_eq!(group_members(&k, &id), ["dora", "readers"]);
    let room = k.refs(&id, "room");
    assert!(!k.holds("ben", "read", &["dms:Document"], &room));
    assert!(k.holds("rita", "read", &["dms:Document"], &room));
    // rita is a member through the group and may change them too
    k.call(
        "rita",
        "changeMembers",
        json!({ "correspondence": id, "remove": ["dora"] }),
    )
    .unwrap();
    assert_eq!(group_members(&k, &id), ["readers"]);
    // whoever left no longer may
    refused(&k, "object.not_found", |k| {
        k.call(
            "ben",
            "changeMembers",
            json!({ "correspondence": id, "add": ["ben"] }),
        )
    });
}

#[test]
fn the_manager_changes_the_members_without_being_one() {
    let k = Kernel::new();
    let id = opened(&k, &["ben"]);
    k.call(
        "boss",
        "changeMembers",
        json!({ "correspondence": id, "add": ["boss"], "remove": ["ben"] }),
    )
    .unwrap();
    assert_eq!(group_members(&k, &id), ["boss"]);
}

#[test]
fn others_change_no_members() {
    let k = Kernel::new();
    let id = opened(&k, &["ben"]);
    // the post office reads the directory, so it sees the correspondence but may not change it
    turned_away(
        &k,
        "office",
        "changeMembers",
        json!({ "correspondence": id, "add": ["office"] }),
    );
    // whoever does not read it learns nothing
    refused(&k, "object.not_found", |k| {
        k.call(
            "nobody",
            "changeMembers",
            json!({ "correspondence": id, "add": ["nobody"] }),
        )
    });
}

#[test]
fn the_last_member_stays() {
    let k = Kernel::new();
    let id = opened(&k, &["ben", "dora"]);
    for who in ["ben", "boss"] {
        refused(&k, "post.last_member", |k| {
            k.call(
                who,
                "changeMembers",
                json!({ "correspondence": id, "remove": ["ben", "dora"] }),
            )
        });
    }
    k.call(
        "ben",
        "changeMembers",
        json!({ "correspondence": id, "add": ["rita"], "remove": ["ben", "dora"] }),
    )
    .unwrap();
    assert_eq!(group_members(&k, &id), ["rita"]);
}

#[test]
fn a_change_builds_on_the_one_before_it() {
    let k = Kernel::new();
    let id = opened(&k, &["ben", "dora"]);
    // while the manager waits to take out dora, dora takes out ben: she stays
    let c = id.clone();
    let other: Meanwhile = Rc::new(move |s| {
        s.drop_refs(&c, "members", "ben");
        s.drop_refs("ben", "memberOfCorrespondences", &c);
    });
    k.state.borrow_mut().meanwhile.push((id.clone(), other));
    refused(&k, "post.last_member", |k| {
        k.call(
            "boss",
            "changeMembers",
            json!({ "correspondence": id, "remove": ["dora"] }),
        )
    });
}

#[test]
fn whoever_is_taken_out_while_waiting_changes_nothing() {
    let k = Kernel::new();
    let id = opened(&k, &["ben", "dora"]);
    let c = id.clone();
    let other: Meanwhile = Rc::new(move |s| {
        s.drop_refs(&c, "members", "ben");
        s.drop_refs("ben", "memberOfCorrespondences", &c);
    });
    k.state.borrow_mut().meanwhile.push((id.clone(), other));
    refused(&k, "post.not_permitted", |k| {
        k.call(
            "ben",
            "changeMembers",
            json!({ "correspondence": id, "add": ["ben"] }),
        )
    });
}

#[test]
fn changing_members_refuses_wrong_parameters() {
    let k = Kernel::new();
    let id = opened(&k, &["ben"]);
    for (e, params) in [
        ("post.bad_params", json!({ "add": ["dora"] })),
        ("post.bad_params", json!({ "correspondence": id })),
        (
            "post.bad_params",
            json!({ "correspondence": id, "add": "dora" }),
        ),
        (
            "post.bad_params",
            json!({ "correspondence": id, "add": ["dora"], "remove": ["dora"] }),
        ),
        (
            "post.unknown_member",
            json!({ "correspondence": id, "add": ["city"] }),
        ),
        (
            "post.wrong_type",
            json!({ "correspondence": "ben", "add": ["dora"] }),
        ),
        (
            "object.not_found",
            json!({ "correspondence": "gone", "add": ["dora"] }),
        ),
    ] {
        refused(&k, e, |k| k.call("ben", "changeMembers", params));
    }
}

#[test]
fn a_change_without_effect_writes_nothing() {
    let k = Kernel::new();
    let id = opened(&k, &["ben"]);
    let before = k.state.borrow().objects.clone();
    let r = k
        .call(
            "ben",
            "changeMembers",
            json!({ "correspondence": id, "add": ["ben"], "remove": ["dora"] }),
        )
        .unwrap();
    assert_eq!(r, json!({ "members": ["ben"] }));
    assert!(before == k.state.borrow().objects);
}

#[test]
fn a_group_elsewhere_does_not_count() {
    let k = Kernel::new();
    let id = opened(&k, &["ben"]);
    let name = json!(format!("post:{id}:correspondents"));
    let g = k
        .all("base:Group")
        .into_iter()
        .find(|g| k.obj(g).attrs["name"] == name)
        .unwrap();
    k.state.borrow_mut().objects.get_mut(&g).unwrap().rooms = vec!["post-letters".into()];
    refused(&k, "post.group_missing", |k| {
        k.call(
            "boss",
            "changeMembers",
            json!({ "correspondence": id, "add": ["dora"] }),
        )
    });
}

// ---------- the rules, against orders past the operations ----------

#[test]
fn users_write_no_correspondence_directly() {
    let k = Kernel::new();
    let id = opened(&k, &["ben"]);
    for account in ["ben", "boss", "office", "nobody"] {
        for op in [
            json!({ "op": "update", "id": id, "types": { CORRESPONDENCE: { "name": "x" } } }),
            json!({ "op": "link", "reference": "post:Correspondence.members", "from": id, "to": account }),
        ] {
            refused(&k, "rights.denied", |k| k.plain(account, json!([op])));
        }
    }
}

#[test]
fn only_the_operation_makes_a_correspondence() {
    let k = Kernel::ready();
    // nothing else is wrong with this order: the key fits and there is a member
    for account in ["office", "admin"] {
        let ops = json!([
            { "op": "create", "ref": "c", "room": "post-directory", "types": { CORRESPONDENCE: { "name": "City", "key": "city:" } } },
            { "op": "link", "reference": "post:Correspondence.withCompany", "from": "c", "to": "city" },
            { "op": "link", "reference": "post:Correspondence.members", "from": "c", "to": "ben" },
        ]);
        refused(&k, "post.only_by_operation", |k| k.plain(account, ops));
    }
}

#[test]
fn one_request_opens_several_and_puts_a_member_back() {
    let k = Kernel::ready();
    k.order_of("office", "openCorrespondence", |h| {
        dispatch(
            h,
            "openCorrespondence",
            &json!({ "withCompany": "city", "members": ["ben"] }),
        )?;
        dispatch(
            h,
            "openCorrespondence",
            &json!({ "withCompany": "city", "topic": "Tax", "members": ["ben"] }),
        )
    })
    .unwrap();
    assert_eq!(k.all(CORRESPONDENCE).len(), 2);
    let id = opened_first(&k);
    k.order_of("boss", "changeMembers", |h| {
        dispatch(
            h,
            "changeMembers",
            &json!({ "correspondence": id, "add": ["dora"] }),
        )?;
        dispatch(
            h,
            "changeMembers",
            &json!({ "correspondence": id, "remove": ["dora"] }),
        )?;
        dispatch(
            h,
            "changeMembers",
            &json!({ "correspondence": id, "add": ["dora"] }),
        )
    })
    .unwrap();
    assert_eq!(group_members(&k, &id), ["ben", "dora"]);
}

/// The correspondence with `city` without a topic.
fn opened_first(k: &Kernel) -> String {
    let all = k.all(CORRESPONDENCE);
    all.into_iter()
        .find(|id| k.obj(id).attrs["key"] == "city:")
        .unwrap()
}

#[test]
fn an_administrator_cannot_break_the_rules() {
    let k = Kernel::new();
    let id = opened(&k, &["ben"]);
    let room = k.refs(&id, "room").remove(0);
    let update = |v: Value| json!({ "op": "update", "id": id, "types": { CORRESPONDENCE: v } });
    let link = |end: &str, to: &str| json!({ "op": "link", "reference": format!("{CORRESPONDENCE}.{end}"), "from": id, "to": to });
    let unlink =
        |end: &str, target: &str| json!({ "op": "unlink", "id": id, "end": end, "target": target });
    for (e, ops) in [
        (
            "post.key_reserved",
            json!([update(json!({ "key": "smith:" }))]),
        ),
        (
            "post.key_reserved",
            json!([update(json!({ "topic": "Tax" }))]),
        ),
        (
            "post.key_reserved",
            json!([unlink("withCompany", "city"), link("withPerson", "smith")]),
        ),
        (
            "post.one_correspondent",
            json!([link("withPerson", "smith")]),
        ),
        (
            "post.one_correspondent",
            json!([unlink("withCompany", "city")]),
        ),
        ("post.members_missing", json!([unlink("members", "ben")])),
        ("placement.end_reserved", json!([link("room", &room)])),
    ] {
        refused(&k, e, |k| k.plain("admin", ops));
    }
    // what breaks no rule goes through, and the group follows
    k.plain(
        "admin",
        json!([
            update(json!({ "closedOn": "2027-01-31" })),
            link("members", "dora")
        ]),
    )
    .unwrap();
    assert_eq!(group_members(&k, &id), ["ben", "dora"]);
}

#[test]
fn a_deleted_correspondence_is_not_checked() {
    let k = Kernel::new();
    let params = json!({ "changed": [{ "id": "gone", "deleted": true }] });
    k.run_hook("checkCorrespondence", "post:system", params)
        .unwrap();
}

// ---------- settings ----------

#[test]
fn activation_makes_the_settings_once() {
    let k = Kernel::new();
    let config = k.config();
    let want =
        json!({ "confirmationDays": 2, "proofDays": 10, "undoDays": 30, "retentionYears": 6 });
    assert_eq!(json!(k.obj(&config).attrs), want);
    assert_eq!(k.obj(&config).rooms, ["post-work"]);
    assert!(k.refs(&config, "defaultMembers").is_empty());
    // a later activation leaves what the tenant set
    k.plain(
        "boss",
        json!([{ "op": "update", "id": config, "types": { CONFIG: { "undoDays": 5 } } }]),
    )
    .unwrap();
    k.run_hook("setUp", "post:system", json!({ "on": "activate" }))
        .unwrap();
    assert_eq!(k.all(CONFIG).len(), 1);
    assert_eq!(k.obj(&config).attrs["undoDays"], 5);
}

// ---------- numbers ----------

fn number(k: &Kernel, book: Book, year: u16) -> Result<String, String> {
    k.order_of("office", "openCorrespondence", |h| {
        next_number(h.carrier(SYSTEM)?.as_ref(), book, year)
    })
}

#[test]
fn numbers_count_per_book_and_year() {
    let k = Kernel::new();
    let take = |b, y| number(&k, b, y).unwrap();
    assert_eq!(take(Book::Incoming, 2027), "E-2027-0001");
    assert_eq!(take(Book::Incoming, 2027), "E-2027-0002");
    assert_eq!(take(Book::Outgoing, 2027), "A-2027-0001");
    assert_eq!(take(Book::Incoming, 2028), "E-2028-0001");
    assert_eq!(take(Book::Incoming, 2027), "E-2027-0003");
    let mut keys: Vec<Value> = k
        .all(COUNTER)
        .iter()
        .map(|c| k.obj(c).attrs["key"].clone())
        .collect();
    keys.sort_by_key(|v| v.to_string());
    assert_eq!(keys, ["in-2027", "in-2028", "out-2027"]);
}

#[test]
fn numbers_grow_beyond_four_digits() {
    let k = Kernel::new();
    k.state.borrow_mut().put(
        "c",
        COUNTER,
        "post-work",
        json!({ "key": "in-2027", "last": 9999 }),
    );
    assert_eq!(number(&k, Book::Incoming, 2027).unwrap(), "E-2027-10000");
}

#[test]
fn a_number_is_read_after_the_wait_for_the_counter() {
    let k = Kernel::new();
    number(&k, Book::Incoming, 2027).unwrap();
    let counter = k.all(COUNTER).remove(0);
    let c = counter.clone();
    let other: Meanwhile = Rc::new(move |s| {
        s.objects
            .get_mut(&c)
            .unwrap()
            .attrs
            .insert("last".into(), json!(7));
    });
    k.state.borrow_mut().meanwhile.push((counter, other));
    assert_eq!(number(&k, Book::Incoming, 2027).unwrap(), "E-2027-0008");
}

#[test]
fn the_first_number_of_a_year_makes_one_counter() {
    let k = Kernel::new();
    let config = k.config();
    let other: Meanwhile = Rc::new(|s| {
        s.put(
            "theirs",
            COUNTER,
            "post-work",
            json!({ "key": "out-2027", "last": 1 }),
        )
    });
    k.state.borrow_mut().meanwhile.push((config, other));
    assert_eq!(number(&k, Book::Outgoing, 2027).unwrap(), "A-2027-0002");
    assert_eq!(k.all(COUNTER), ["theirs"]);
}

#[test]
fn a_failed_order_uses_up_no_number() {
    let k = Kernel::new();
    number(&k, Book::Incoming, 2027).unwrap();
    let failed = k.order_of("office", "openCorrespondence", |h| {
        next_number(h.carrier(SYSTEM)?.as_ref(), Book::Incoming, 2027)?;
        Err::<(), _>("something else went wrong".into())
    });
    assert!(failed.is_err());
    assert_eq!(number(&k, Book::Incoming, 2027).unwrap(), "E-2027-0002");
}

#[test]
fn numbers_need_the_settings() {
    let k = Kernel::new();
    let config = k.config();
    k.state.borrow_mut().objects.remove(&config);
    assert_eq!(
        error_id(number(&k, Book::Incoming, 2027).map(Value::from)),
        "post.not_set_up"
    );
}

// ---------- the manifest ----------

#[test]
fn every_declared_operation_and_hook_is_known() {
    let k = Kernel::new();
    let ops = entries("operations");
    for name in ops.iter().map(|o| o["name"].as_str().unwrap()) {
        let e = k.call("nobody", name, json!({})).err().unwrap_or_default();
        assert!(!e.contains("post.unknown_operation"), "{name}");
    }
    for h in entries("hooks") {
        let def = ops
            .iter()
            .find(|o| o["name"] == h["op"])
            .unwrap_or_else(|| panic!("{h}"));
        assert_eq!(def["hookOnly"], true, "{h}");
    }
    assert_eq!(
        error_id(dispatch(&k.handle("nobody", "setUp"), "other", &json!({}))),
        "post.unknown_operation"
    );
}

#[test]
fn only_the_hook_acts_as_the_account_that_grants() {
    for (profile, rights) in profiles() {
        let grants = rights.iter().any(|r| r.arts.iter().any(|a| a == "grant"));
        assert_eq!(grants, profile == "post:accessKeeper", "{profile}");
    }
    for o in entries("operations") {
        let access = o["impersonates"]
            .as_array()
            .is_some_and(|a| a.contains(&json!(ACCESS)));
        assert_eq!(access, o["name"] == "onCorrespondence", "{o}");
    }
}
