//! Correspondences: finding or opening one, who reads it, and the rules they keep.

use super::*;
use std::collections::VecDeque;

const PERSON: &str = "base:Person";
const COMPANY: &str = "base:Company";
const GROUP: &str = "base:Group";
const MEMBERSHIP: &str = "base:GroupMembership";
const PROFILE: &str = "post:correspondent";
/// Most members one call names; for more people a correspondence names a group.
pub const MAX_MEMBERS: usize = 50;
/// Most characters of a topic.
const MAX_TOPIC: usize = 100;
/// Most groups looked through to find out whether an account belongs to a member.
const MAX_GROUPS: usize = 500;

/// Whom a correspondence is with.
#[derive(Clone, Debug)]
pub struct Party {
    pub id: String,
    /// A company, else a person.
    pub company: bool,
    /// The name shown: `Last, First` for a person.
    pub name: String,
}

/// The answer of `find_or_open`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opened {
    pub id: String,
    pub created: bool,
}

/// A topic without surplus white space.
fn tidy(topic: &str) -> String {
    topic.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Correspondent and topic as one key; upper and lower case make no difference.
fn key(party: &str, topic: &str) -> String {
    format!("{party}:{}", tidy(topic).to_lowercase())
}

fn group_name(correspondence: &str) -> String {
    format!("post:{correspondence}:correspondents")
}

fn not_permitted(description: &str, params: Value, hint: &str) -> String {
    error("post.not_permitted", description, params, hint)
}

// ---------- parameters ----------

/// A list of IDs in the kernel's spelling (lower case) without repetitions; missing is empty.
pub(crate) fn ids_param(params: &Value, name: &str) -> Result<Vec<String>, String> {
    let bad = || bad_params(name, "give a list of IDs of accounts or groups, at most 50");
    let list = match &params[name] {
        Value::Null => return Ok(vec![]),
        Value::Array(a) if a.len() <= MAX_MEMBERS => a,
        _ => return Err(bad()),
    };
    let mut out: Vec<String> = vec![];
    for x in list {
        let id = x.as_str().filter(|s| !s.is_empty()).ok_or_else(bad)?;
        let id = id.to_lowercase();
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

/// The person or company at `withPerson` or `withCompany`, read as the caller.
fn party_param(host: &dyn Host, params: &Value) -> Result<Party, String> {
    let given = |name: &str| match &params[name] {
        Value::Null => Ok(None),
        Value::String(s) if !s.is_empty() => Ok(Some(s.clone())),
        _ => Err(bad_params(name, "give the ID of a person or company")),
    };
    let (param, id, company) = match (given("withPerson")?, given("withCompany")?) {
        (Some(id), None) => ("withPerson", id, false),
        (None, Some(id)) => ("withCompany", id, true),
        _ => {
            return Err(bad_params(
                "withPerson",
                "give exactly one of withPerson and withCompany",
            ));
        }
    };
    let t = if company { COMPANY } else { PERSON };
    let view = host.get(&id)?;
    if attrs(&view, t).is_none() {
        return Err(wrong_type(param, &id, t));
    }
    let name = name_of(&view).ok_or_else(|| wrong_type(param, &id, t))?;
    // the ID as the kernel spells it: it becomes part of the key
    let id = view["id"].as_str().ok_or("the object has no ID")?.into();
    Ok(Party { id, company, name })
}

/// The person or company at `name`, read as the caller.
pub(crate) fn recipient(host: &dyn Host, params: &Value, name: &str) -> Result<Party, String> {
    let id = crate::incoming::id_param(params, name)?;
    let view = host.get(id)?;
    let company = attrs(&view, COMPANY).is_some();
    let shown = name_of(&view).ok_or_else(|| wrong_type(name, id, PERSON))?;
    let id = view["id"].as_str().ok_or("the object has no ID")?.into();
    Ok(Party {
        id,
        company,
        name: shown,
    })
}

/// The name shown of a person (`Last, First`) or a company.
pub(crate) fn name_of(view: &Value) -> Option<String> {
    if let Some(name) = attr_str(view, COMPANY, "name") {
        return Some(name.into());
    }
    let last = attr_str(view, PERSON, "lastName")?;
    Some(match attr_str(view, PERSON, "firstName") {
        Some(first) if !first.is_empty() => format!("{last}, {first}"),
        _ => last.into(),
    })
}

pub(crate) fn topic_param(params: &Value) -> Result<String, String> {
    let topic = match &params["topic"] {
        Value::Null => String::new(),
        Value::String(s) => tidy(s),
        _ => return Err(bad_params("topic", "give the topic as text")),
    };
    if topic.chars().count() > MAX_TOPIC {
        return Err(bad_params("topic", "give at most 100 characters"));
    }
    Ok(topic)
}

/// Refuse unless every ID is an account or a group.
pub(crate) fn check_carriers(sys: &dyn Host, ids: &[String]) -> Result<(), String> {
    for id in ids {
        if !sys.may(id, "read@base:Carrier")? {
            return Err(error(
                "post.unknown_member",
                "a member is neither an account nor a group",
                json!({ "id": id }),
                "name accounts or groups of the tenant",
            ));
        }
    }
    Ok(())
}

// ---------- operations ----------

/// Operation `openCorrespondence`: the correspondence with a person or company, for a topic of its
/// own if one is given. The caller must be allowed to create correspondences.
pub fn open_correspondence(host: &dyn Host, params: &Value) -> Result<Value, String> {
    let directory = module_room(host, ROOM_DIRECTORY)?;
    if !host.may(&directory, "create@post:Correspondence")? {
        return Err(not_permitted(
            "the caller may not open correspondences",
            json!({ "art": "create", "type": CORRESPONDENCE }),
            "ask someone who handles the post (profile post:postOffice)",
        ));
    }
    let sys = host.carrier(SYSTEM)?;
    let opened = open_for(host, sys.as_ref(), params)?;
    Ok(json!({ "id": opened.id, "created": opened.created }))
}

/// The correspondence that `withPerson` or `withCompany`, `topic` and `members` name, read as the
/// caller, who has been checked.
pub(crate) fn open_for(host: &dyn Host, sys: &dyn Host, params: &Value) -> Result<Opened, String> {
    let party = party_param(host, params)?;
    let topic = topic_param(params)?;
    let members = ids_param(params, "members")?;
    find_or_open(sys, &party, &topic, &members)
}

/// Find the correspondence with `party` about `topic`, or make it with `members`, or with the
/// default members when none are named. An existing one stays as it is. `sys` acts as `system`; the
/// caller has been checked.
///
/// Opening holds the settings, so two orders never open the same correspondence twice. The hook
/// `onCorrespondence` makes the room, the group and the memberships in the same order.
pub fn find_or_open(
    sys: &dyn Host,
    party: &Party,
    topic: &str,
    members: &[String],
) -> Result<Opened, String> {
    let topic = tidy(topic);
    let key = key(&party.id, &topic);
    let existing = || -> Result<Option<Opened>, String> {
        let found = find(sys, CORRESPONDENCE, json!({ "key": key }))?;
        Ok(found
            .into_iter()
            .next()
            .map(|id| Opened { id, created: false }))
    };
    if let Some(found) = existing()? {
        return Ok(found);
    }
    let config = settings::need_config(sys)?;
    hold(sys, &config)?;
    // another order may have opened it while this one waited
    if let Some(found) = existing()? {
        return Ok(found);
    }
    let defaults;
    let members = if members.is_empty() {
        defaults = all_ends(sys, &config, "defaultMembers")?;
        &defaults[..]
    } else {
        members
    };
    if members.is_empty() {
        return Err(error(
            "post.no_default_members",
            "nobody is named to read this correspondence, and the settings name no default members",
            json!({ "param": "members" }),
            "name members, or ask the manager of the post to set the default members",
        ));
    }
    check_carriers(sys, members)?;

    let name = if topic.is_empty() {
        party.name.clone()
    } else {
        format!("{} ({topic})", party.name)
    };
    let mut values = json!({ "name": name, "key": key });
    if !topic.is_empty() {
        values["topic"] = json!(topic);
    }
    let with = if party.company {
        "withCompany"
    } else {
        "withPerson"
    };
    let new = local("correspondence");
    let mut ops = vec![
        json!({ "op": "create", "ref": new, "room": ROOM_DIRECTORY, "types": { CORRESPONDENCE: values } }),
        json!({ "op": "link", "reference": format!("{CORRESPONDENCE}.{with}"), "from": new, "to": party.id }),
    ];
    ops.extend(members.iter().map(|m| link_member(&new, m)));
    let id = created(&sys.order(&Value::Array(ops))?, &new)?;
    Ok(Opened { id, created: true })
}

fn link_member(correspondence: &str, member: &str) -> Value {
    json!({ "op": "link", "reference": "post:Correspondence.members", "from": correspondence, "to": member })
}

/// Operation `changeMembers`: add and remove members of a correspondence. Allowed for its members,
/// also through groups, and for whoever may write the settings. One member at least stays.
pub fn change_members(host: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = params["correspondence"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| bad_params("correspondence", "give the ID of a correspondence"))?;
    if attrs(&host.get(id)?, CORRESPONDENCE).is_none() {
        return Err(wrong_type("correspondence", id, CORRESPONDENCE));
    }
    let sys = host.carrier(SYSTEM)?;
    let sys = sys.as_ref();
    let manager = match settings::config(host)? {
        Some(config) => host.may(&config, "write@post:Config")?,
        None => false,
    };
    let permitted = |members: &[String]| -> Result<(), String> {
        if manager || belongs(sys, &host.me(), members)? {
            return Ok(());
        }
        Err(not_permitted(
            "only a member of the correspondence or the manager of the post changes its members",
            json!({ "id": id }),
            "ask a member of the correspondence or the manager of the post",
        ))
    };
    permitted(&all_ends(sys, id, "members")?)?;
    let (add, remove) = (ids_param(params, "add")?, ids_param(params, "remove")?);
    if add.is_empty() && remove.is_empty() {
        return Err(bad_params("add", "name members to add or to remove"));
    }
    if add.iter().any(|m| remove.contains(m)) {
        return Err(bad_params(
            "add",
            "name a member either in add or in remove",
        ));
    }

    // two changes at once run one after the other, each on what the one before left
    hold(sys, id)?;
    let now = all_ends(sys, id, "members")?;
    // the caller may have been taken out while this call waited
    permitted(&now)?;
    let add: Vec<String> = add.into_iter().filter(|m| !now.contains(m)).collect();
    let (gone, mut members): (Vec<String>, Vec<String>) =
        now.into_iter().partition(|m| remove.contains(m));
    members.extend(add.iter().cloned());
    if members.is_empty() {
        return Err(error(
            "post.last_member",
            "a correspondence keeps at least one member",
            json!({ "id": id }),
            "add another member in the same call",
        ));
    }
    check_carriers(sys, &add)?;
    let mut ops: Vec<Value> = add.iter().map(|m| link_member(id, m)).collect();
    ops.extend(
        gone.iter()
            .map(|m| json!({ "op": "unlink", "id": id, "end": "members", "target": m })),
    );
    if !ops.is_empty() {
        sys.order(&Value::Array(ops))?;
    }
    Ok(json!({ "members": members }))
}

/// Whether `account` is one of `members` or belongs to one, directly or through groups.
pub(crate) fn belongs(sys: &dyn Host, account: &str, members: &[String]) -> Result<bool, String> {
    let mut seen = vec![account.to_string()];
    let mut queue = VecDeque::from([account.to_string()]);
    while let Some(c) = queue.pop_front() {
        if members.contains(&c) {
            return Ok(true);
        }
        for m in all_ends(sys, &c, "groupMemberships")? {
            let Some(g) = one_ref(&sys.get(&m)?, "group") else {
                continue;
            };
            if !seen.contains(&g) {
                if seen.len() > MAX_GROUPS {
                    return Err(error(
                        "post.too_many_groups",
                        "the account belongs to more groups than the module looks through",
                        json!({ "max": MAX_GROUPS }),
                        "ask the tenant administrator to simplify the groups",
                    ));
                }
                seen.push(g.clone());
                queue.push_back(g);
            }
        }
    }
    Ok(false)
}

// ---------- hooks ----------

/// Hook `onCorrespondence` (phase `after`), as `access`: a new correspondence gets its room, its
/// group and the group's assignment there; a member linked or unlinked joins or leaves the group.
/// Members are written by `system`, after the caller was checked, and by tenant administrators. An
/// order that creates a correspondence past the operation is refused at its end
/// (`checkCorrespondence`), with everything this hook made for it.
pub fn on_correspondence(host: &dyn Host, params: &Value) -> Result<Value, String> {
    let id = params["id"].as_str().ok_or("the hook got no object")?;
    let access = host.carrier(ACCESS)?;
    let access = access.as_ref();
    match (params["on"].as_str(), params["other"].as_str()) {
        (Some("create"), _) => build(access, id)?,
        (Some("link"), Some(member)) => {
            let (group, room) = group_of(access, id)?;
            let new = local("membership");
            access.order(&json!([
                { "op": "create", "ref": new, "room": room, "types": { MEMBERSHIP: {} } },
                { "op": "link", "reference": "base:GroupMembership.group", "from": new, "to": group },
                { "op": "link", "reference": "base:GroupMembership.member", "from": new, "to": member },
            ]))?;
        }
        (Some("unlink"), Some(member)) => {
            let (group, _) = group_of(access, id)?;
            let mut ops = vec![];
            for m in all_ends(access, &group, "memberships")? {
                if one_ref(&access.get(&m)?, "member").as_deref() == Some(member) {
                    ops.push(json!({ "op": "delete", "id": m }));
                }
            }
            if !ops.is_empty() {
                access.order(&Value::Array(ops))?;
            }
        }
        _ => {}
    }
    Ok(json!({}))
}

/// The room below `post-letters`, the group in it and its assignment.
fn build(access: &dyn Host, id: &str) -> Result<(), String> {
    let view = access.get(id)?;
    let name = attr_str(&view, CORRESPONDENCE, "name").unwrap_or(id);
    let letters = module_room(access, ROOM_LETTERS)?;
    let (room, group) = (local("room"), local("group"));
    let out = access.order(&json!([
        { "op": "create", "ref": room, "room": letters, "types": { "base:Room": { "name": name } } },
        { "op": "link", "reference": "base:Room.parent", "from": room, "to": letters },
        { "op": "link", "reference": "post:Correspondence.room", "from": id, "to": room },
        { "op": "create", "ref": group, "room": room, "types": { GROUP: { "name": group_name(id) } } },
    ]))?;
    let (room, group) = (created(&out, &room)?, created(&out, &group)?);
    // the kernel wants an assignment and its holder in one call
    let assignment = local("assignment");
    access.order(&json!([
        { "op": "create", "ref": assignment, "room": room, "types": { "base:Assignment": { "profile": PROFILE } } },
        { "op": "link", "reference": "base:Assignment.holder", "from": assignment, "to": group },
    ]))?;
    Ok(())
}

/// The group of a correspondence and its room. Only a group in the correspondence's own room
/// counts: one of that name elsewhere was made by someone else.
fn group_of(access: &dyn Host, id: &str) -> Result<(String, String), String> {
    if let Some(room) = one_ref(&access.get(id)?, "room") {
        for g in find(access, GROUP, json!({ "name": group_name(id) }))? {
            let view = access.get(&g)?;
            if view["rooms"]
                .as_array()
                .is_some_and(|r| r.iter().any(|x| *x == json!(room)))
            {
                return Ok((g, room));
            }
        }
    }
    Err(error(
        "post.group_missing",
        "the group of the correspondence is missing from its room",
        json!({ "id": id, "group": group_name(id) }),
        "ask the tenant administrator to restore the group",
    ))
}

/// Hook `checkCorrespondence` (phase `transaction`), as `system`: on the end state of each order a
/// correspondence was made by the module (its `create` is a write of `system`), is with exactly one
/// person or company, has a member, and its key is the one the module computes. The kernel itself keeps the key unique and lets only the module set the room.
pub fn check_correspondence(sys: &dyn Host, params: &Value) -> Result<Value, String> {
    for entry in params["changed"].as_array().into_iter().flatten() {
        if entry["deleted"] == true {
            continue;
        }
        let id = entry["id"].as_str().ok_or("the hook got no object")?;
        if is_foreign_create(sys, entry) {
            return Err(error(
                "post.only_by_operation",
                "only the module makes a correspondence",
                json!({ "id": id }),
                "call the operation openCorrespondence",
            ));
        }
        let view = sys.get(id)?;
        let party = match (one_ref(&view, "withPerson"), one_ref(&view, "withCompany")) {
            (Some(p), None) | (None, Some(p)) => p,
            _ => {
                return Err(error(
                    "post.one_correspondent",
                    "a correspondence is with exactly one person or company",
                    json!({ "id": id }),
                    "link either withPerson or withCompany",
                ));
            }
        };
        if one_ref(&view, "members").is_none() {
            return Err(error(
                "post.members_missing",
                "a correspondence has at least one member",
                json!({ "id": id }),
                "name another member first (changeMembers)",
            ));
        }
        let topic = attr_str(&view, CORRESPONDENCE, "topic").unwrap_or_default();
        if attr_str(&view, CORRESPONDENCE, "key") != Some(key(&party, topic).as_str()) {
            return Err(error(
                "post.key_reserved",
                "only the module sets the key, which follows the correspondent and the topic",
                json!({ "id": id }),
                "leave the key, the correspondent and the topic as they are, or open another correspondence (openCorrespondence)",
            ));
        }
    }
    Ok(json!({}))
}
