//! The numbers of the two books, counted per year.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Book {
    Incoming,
    Outgoing,
}

impl Book {
    fn key(self) -> &'static str {
        match self {
            Book::Incoming => "in",
            Book::Outgoing => "out",
        }
    }

    fn letter(self) -> char {
        match self {
            Book::Incoming => 'E',
            Book::Outgoing => 'A',
        }
    }
}

/// The next number of a book in a year, such as `E-2027-0043`. `sys` acts as `system`; the caller
/// has been checked.
///
/// The counter is held until the order ends and read only then, so orders that need a number of the
/// same book and year run one after the other, and an order that fails uses up no number. The first
/// number of a year holds the settings while it makes the counter. Take the number before the order
/// writes or holds anything: an order that did either and then meets a counter changed by an order
/// begun after it is refused with `order.retry`.
pub fn next_number(sys: &dyn Host, book: Book, year: u16) -> Result<String, String> {
    let key = format!("{}-{year}", book.key());
    let counter = || -> Result<Option<String>, String> {
        Ok(find(sys, COUNTER, json!({ "key": key }))?
            .into_iter()
            .next())
    };
    let mut existing = counter()?;
    if existing.is_none() {
        hold(sys, &settings::need_config(sys)?)?;
        // another order may have made it while this one waited
        existing = counter()?;
    }
    let number = match existing {
        Some(id) => {
            hold(sys, &id)?;
            let last = attrs(&sys.get(&id)?, COUNTER)
                .and_then(|a| a.get("last")?.as_u64())
                .ok_or("the counter has no last number")?;
            sys.order(
                &json!([{ "op": "update", "id": id, "types": { COUNTER: { "last": last + 1 } } }]),
            )?;
            last + 1
        }
        None => {
            sys.order(
                &json!([{ "op": "create", "ref": local("counter"), "room": ROOM_WORK,
                "types": { COUNTER: { "key": key, "last": 1 } } }]),
            )?;
            1
        }
    };
    Ok(format!("{}-{year}-{number:04}", book.letter()))
}
