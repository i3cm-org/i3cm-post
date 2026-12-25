import { aspect } from "@i3cm/lib";

/** A document as it lies at a line: its file and its text. */
const documentNode = {
  attributes: { title: "title", date: "documentDate" },
  files: { "{_content.filename}": "_content", "text.md": ["_texts.md", "_texts.mdplain"] },
};

/** What a facet of the line says is reached with `ofType`: a path starts with a name of the line itself. */
const incomingNode = {
  attributes: {
    number: "number", receivedOn: "receivedOn", partyText: "partyText", subject: "subject", state: "state", note: "note",
    suggested: "ofType(`post:Suggestion`).suggestedCorrespondence.name", suggestedName: "ofType(`post:Suggestion`).suggestedName", suggestedAddress: "ofType(`post:Suggestion`).suggestedAddress", reason: "ofType(`post:Suggestion`).reason",
    voidedReason: "ofType(`post:Voided`).voidedReason",
  },
  subNodes: { document: { path: "document" } },
  tabs: {
    filings: { path: "filings", columns: { correspondence: "correspondence.name", filedAt: "filedAt", confirmedAt: "confirmedAt", undoneAt: "undoneAt", undoneReason: "undoneReason", confirmedNote: "confirmedNote" } },
    returnOf: { path: "returnOf", columns: { number: "number", sentOn: "sentOn", partyText: "partyText", subject: "subject" } },
  },
};

const outgoingNode = {
  attributes: {
    number: "number", sentOn: "sentOn", partyText: "partyText", addressText: "addressText", subject: "subject", method: "method", state: "state",
    confidential: "confidential", printedAt: "printedAt", rejectedReason: "rejectedReason", withdrawnReason: "withdrawnReason", returnedOn: "returnedOn",
    voidedReason: "ofType(`post:Voided`).voidedReason",
  },
  subNodes: { documents: { path: "enclosures" } },
  tabs: {
    correspondence: { path: "correspondence" },
    proofs: { path: "proofs", columns: { expected: "expected", trackingNumber: "trackingNumber", receivedOn: "receivedOn", waivedReason: "waivedReason" } },
    returns: { path: "returns", columns: { number: "number", receivedOn: "receivedOn", state: "state" } },
    about: { path: "about" },
  },
};

const correspondenceNode = {
  attributes: { name: "name", topic: "topic", confirmReceipt: "confirmReceipt", confidential: "confidential", closedOn: "closedOn" },
  tabs: {
    received: { path: "filings.where(undoneAt.empty()).incoming", columns: { number: "number", receivedOn: "receivedOn", subject: "subject", state: "state" } },
    outgoing: { path: "outgoing", columns: { number: "number", sentOn: "sentOn", subject: "subject", state: "state" } },
    members: { path: "members" },
  },
};

/* ---------- the post today: work lists, each empty when there is nothing to do ---------- */

/** Letters nobody has filed yet, by the day they arrived, with what an agent suggests. */
export const toFile = aspect("toFile", {
  entry: {
    type: "post:Incoming", groupBy: ["receivedOn.toString().substring(0, 10)"], where: "@unfiled",
    groupTabs: [{ letters: { columns: { number: "number", subject: "subject", suggested: "ofType(`post:Suggestion`).suggestedCorrespondence.name", suggestedName: "ofType(`post:Suggestion`).suggestedName", reason: "ofType(`post:Suggestion`).reason" } } }],
  },
  nodes: { "post:Incoming": incomingNode, "dms:Document": documentNode },
});

/** Letters filed in the last 14 days in a correspondence the caller belongs to, by the day of filing. */
export const newLetters = aspect("newLetters", {
  entry: {
    type: "post:Filing", groupBy: ["filedAt.toString().substring(0, 10)"],
    where: "undoneAt.empty() and filedAt >= today() - 14 days and correspondence.members = %me",
    groupTabs: [{ letters: { columns: { number: "incoming.number", receivedOn: "incoming.receivedOn", correspondence: "correspondence.name", subject: "incoming.subject", state: "incoming.state" } } }],
  },
  nodes: {
    "post:Filing": {
      attributes: { correspondence: "correspondence.name", number: "incoming.number", subject: "incoming.subject", filedAt: "filedAt", confirmedAt: "confirmedAt" },
      subNodes: { letter: { path: "incoming" } },
    },
    "post:Incoming": incomingNode,
    "dms:Document": documentNode,
  },
});

/** Letters whose receipt nobody has confirmed yet, by the day they arrived. */
export const toConfirm = aspect("toConfirm", {
  entry: {
    type: "post:Incoming", groupBy: ["receivedOn.toString().substring(0, 10)"], where: "@unconfirmed",
    groupTabs: [{ letters: { columns: { number: "number", partyText: "partyText", subject: "subject" } } }],
  },
  nodes: { "post:Incoming": incomingNode, "dms:Document": documentNode },
});

/** Letters to go out, and those stopped after they were printed. */
export const toSend = aspect("toSend", {
  entry: {
    type: "post:Outgoing", groupBy: ["state"], where: "state in ('to_send', 'stop')",
    groupTabs: [{ letters: { columns: { partyText: "partyText", subject: "subject", method: "method", confidential: "confidential", printedAt: "printedAt", withdrawnReason: "withdrawnReason" } } }],
  },
  nodes: { "post:Outgoing": outgoingNode, "dms:Document": documentNode },
});

/** Letters somebody has to see to: given back by the post office, or come back and not dealt with yet. */
export const cameBack = aspect("cameBack", {
  entry: {
    type: "post:Outgoing", groupBy: ["state"], where: "@rejected or (@returned and returns.state = 'unconfirmed')",
    groupTabs: [{ letters: { columns: { number: "number", partyText: "partyText", subject: "subject", rejectedReason: "rejectedReason", returnedOn: "returnedOn" } } }],
  },
  nodes: { "post:Outgoing": outgoingNode, "dms:Document": documentNode },
});

/** Proofs of sending still missing, by kind. */
export const missingProofs = aspect("missingProofs", {
  entry: {
    type: "post:Proof", groupBy: ["expected"], where: "receivedOn.empty() and waivedReason.empty() and outgoing.state in ('sent', 'returned')",
    groupTabs: [{ letters: { columns: { number: "outgoing.number", sentOn: "outgoing.sentOn", partyText: "outgoing.partyText", subject: "outgoing.subject", trackingNumber: "trackingNumber" } } }],
  },
  nodes: {
    "post:Proof": {
      attributes: { expected: "expected", trackingNumber: "trackingNumber", number: "outgoing.number", sentOn: "outgoing.sentOn", partyText: "outgoing.partyText", subject: "outgoing.subject" },
      subNodes: { letter: { path: "outgoing" } },
    },
    "post:Outgoing": outgoingNode,
    "dms:Document": documentNode,
  },
});

/** Scans that should have had a line in the book for a while: the schedule `takeIn` does not get to them. */
export const scansWithoutLine = aspect("scansWithoutLine", {
  entry: { type: "dms:Document", where: "@toTakeIn and _createdAt < now() - 15 minutes" },
  nodes: { "dms:Document": documentNode },
});

/* ---------- my correspondences ---------- */

/** Open correspondences the caller belongs to, by first letter. */
export const myCorrespondences = aspect("myCorrespondences", {
  entry: { type: "post:Correspondence", groupBy: ["name.substring(0, 1).upper()"], where: "closedOn.empty() and members = %me" },
  nodes: { "post:Correspondence": correspondenceNode, "post:Incoming": incomingNode, "post:Outgoing": outgoingNode, "dms:Document": documentNode },
});

/* ---------- the books ---------- */

/** The book of incoming letters by year and month; the tab of a year or month exports as a file. */
export const incoming = aspect("incoming", {
  entry: {
    type: "post:Incoming", groupBy: ["receivedOn.toString().substring(0, 4)", "receivedOn.toString().substring(0, 7)"],
    groupTabs: [
      { letters: { columns: { number: "number", receivedOn: "receivedOn", partyText: "partyText", subject: "subject", state: "state", note: "note", voidedReason: "ofType(`post:Voided`).voidedReason" } } },
      { letters: { columns: { number: "number", receivedOn: "receivedOn", partyText: "partyText", subject: "subject", state: "state", note: "note", voidedReason: "ofType(`post:Voided`).voidedReason" } } },
    ],
  },
  nodes: { "post:Incoming": incomingNode, "dms:Document": documentNode },
});

/**
 * The book of outgoing letters by the year in the number, then by month of sending. So a voided letter,
 * which has no day of sending, stays among the numbers of its year; letters not sent yet have no number.
 */
export const outgoing = aspect("outgoing", {
  entry: {
    type: "post:Outgoing", groupBy: ["number.substring(0, 6)", "sentOn.toString().substring(0, 7)"],
    groupTabs: [
      { letters: { columns: { number: "number", sentOn: "sentOn", partyText: "partyText", addressText: "addressText", subject: "subject", method: "method", state: "state", returnedOn: "returnedOn", voidedReason: "ofType(`post:Voided`).voidedReason" } } },
      { letters: { columns: { number: "number", sentOn: "sentOn", partyText: "partyText", addressText: "addressText", subject: "subject", method: "method", state: "state", returnedOn: "returnedOn", voidedReason: "ofType(`post:Voided`).voidedReason" } } },
    ],
  },
  nodes: { "post:Outgoing": outgoingNode, "dms:Document": documentNode },
});

/** All correspondences by first letter, each with its letters in both directions. */
export const correspondences = aspect("correspondences", {
  entry: { type: "post:Correspondence", groupBy: ["name.substring(0, 1).upper()"] },
  nodes: { "post:Correspondence": correspondenceNode, "post:Incoming": incomingNode, "post:Outgoing": outgoingNode, "dms:Document": documentNode },
});
