import { aspect } from "@i3cm/lib";

const incomingNode = {
  attributes: { number: "number", receivedOn: "receivedOn", partyText: "partyText", subject: "subject", state: "state", note: "note" },
  tabs: {
    document: { path: "document" },
    filings: { path: "filings", columns: { filedAt: "filedAt", confirmedAt: "confirmedAt", undoneAt: "undoneAt", undoneReason: "undoneReason", confirmedNote: "confirmedNote" } },
  },
};

const outgoingNode = {
  attributes: { number: "number", sentOn: "sentOn", partyText: "partyText", addressText: "addressText", subject: "subject", method: "method", state: "state", rejectedReason: "rejectedReason", returnedOn: "returnedOn" },
  tabs: {
    documents: { path: "enclosures" },
    proofs: { path: "proofs", columns: { expected: "expected", trackingNumber: "trackingNumber", receivedOn: "receivedOn" } },
  },
};

/** The book of incoming letters: by state. */
export const incoming = aspect("incoming", {
  entry: { type: "post:Incoming", groupBy: ["state"] },
  nodes: { "post:Incoming": incomingNode },
});

/** The book of outgoing letters: by state. */
export const outgoing = aspect("outgoing", {
  entry: { type: "post:Outgoing", groupBy: ["state"] },
  nodes: { "post:Outgoing": outgoingNode },
});

/** The correspondences by name, each with its letters in both directions. */
export const correspondences = aspect("correspondences", {
  entry: { type: "post:Correspondence", groupBy: ["name.substring(0, 1)"] },
  nodes: {
    "post:Correspondence": {
      attributes: { name: "name", topic: "topic", confirmReceipt: "confirmReceipt", closedOn: "closedOn" },
      tabs: {
        received: { path: "filings.incoming", columns: { number: "number", receivedOn: "receivedOn", subject: "subject", state: "state" } },
        outgoing: { path: "outgoing", columns: { number: "number", sentOn: "sentOn", subject: "subject", state: "state" } },
        members: { path: "members" },
      },
    },
    "post:Incoming": incomingNode,
    "post:Outgoing": outgoingNode,
  },
});
