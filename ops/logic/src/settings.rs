//! The settings of the tenant: one object, made when the module is activated.

use super::*;

/// The settings object, if the handle may read it.
pub(crate) fn config(host: &dyn Host) -> Result<Option<String>, String> {
    Ok(find(host, CONFIG, json!({}))?.into_iter().next())
}

pub(crate) fn need_config(host: &dyn Host) -> Result<String, String> {
    config(host)?.ok_or_else(|| {
        error(
            "post.not_set_up",
            "the settings of the module are missing",
            json!({ "type": CONFIG }),
            "ask the tenant administrator to create the settings in the room post-work",
        )
    })
}

/// Lifecycle hook `activate`, as the module's account: the settings with their defaults, unless
/// there are some. `defaultMembers` stays empty: the tenant names them.
pub fn set_up(sys: &dyn Host) -> Result<Value, String> {
    if config(sys)?.is_none() {
        sys.order(
            &json!([{ "op": "create", "ref": local("config"), "room": ROOM_WORK, "types": { CONFIG: {
            "confirmationDays": 2, "proofDays": 10, "undoDays": 30, "retentionYears": 6
        } } }]),
        )?;
    }
    Ok(json!({}))
}
