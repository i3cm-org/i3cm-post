import type { ProfileDef, FilterDef, CarrierDef, OperationDef, HookDef, ScheduleDef } from "@i3cm/lib";

/**
 * Letters on paper: a book of incoming letters, a book of outgoing letters, and the correspondence
 * with each person or company. Rights come from rooms: every correspondence has a room of its own
 * below `post-letters`, read only by its correspondents.
 */
export const module = { name: "post", requires: ["base", "tasks", "dms"], version: "0.1.0-alpha.1", minKernel: "0.13.0-beta.1" };

/**
 * - `post-scans`: the parent of the rooms of the post channels, where scans lie until they are filed;
 * - `post-in`: the lines of the book of incoming letters;
 * - `post-out`: the lines of the book of outgoing letters;
 * - `post-dispatch`: letters still to be sent, except confidential ones;
 * - `post-directory`: the correspondences with their names and members, without letters;
 * - `post-letters`: the parent of the rooms of the correspondences; nobody is assigned here;
 * - `post-work`: settings and counters.
 */
export const rooms: string[] = ["post-scans", "post-in", "post-out", "post-dispatch", "post-directory", "post-letters", "post-work"];

export const profiles: ProfileDef[] = [
  /**
   * Whoever handles the post. Reads both books and the letters still to be sent, and the persons,
   * companies, accounts and groups to name a correspondent and its readers. `create` on
   * correspondences is what `openCorrespondence` asks for; an order of the caller's own that
   * creates one is refused by `checkCorrespondence`.
   */
  { name: "postOffice", rights: [
    { sign: "+", art: ["read"], types: ["dms:Document", "dms:Image", "dms:Channel", "post:PostChannel"], room: "post-scans" },
    { sign: "+", art: ["read"], types: ["post:Incoming", "post:Filing", "post:Suggestion", "post:Voided"], room: "post-in" },
    { sign: "+", art: ["read", "write"], types: ["tasks:Task"], room: "post-in" },
    { sign: "+", art: ["read"], types: ["post:Outgoing", "post:Proof", "post:Voided"], room: "post-out" },
    { sign: "+", art: ["read", "write"], types: ["tasks:Task"], room: "post-out" },
    { sign: "+", art: ["read"], types: ["dms:Document", "dms:Image"], room: "post-dispatch" },
    { sign: "+", art: ["read", "create"], types: ["post:Outgoing"], room: "post-dispatch" },
    { sign: "+", art: ["read", "create"], types: ["post:Correspondence"], room: "post-directory" },
    { sign: "+", art: ["read"], types: ["base:Person", "base:Company", "base:Carrier"], room: "root" } ] },
  /** Reads the letters of one correspondence and sees the task to confirm a receipt. Assigned only by the module, at the room of a correspondence. */
  { name: "correspondent", assign: "data", rights: [
    { sign: "+", art: ["read"], types: ["post:Correspondence", "post:Incoming", "post:Filing", "post:Outgoing", "post:Proof", "post:Voided", "dms:Document", "dms:Image", "tasks:Task"] } ] },
  /**
   * Sets how letters are handled. Reads the books with their history, but no letters. Whoever may
   * write the settings may change the members of every correspondence (`changeMembers`) and make post
   * channels (`createChannel`). Pauses a channel and clears its faults.
   */
  { name: "manager", rights: [
    { sign: "+", art: ["read", "write"], types: ["post:Config", "base:ModuleConfig"], room: "post-work" },
    { sign: "+", art: ["read", "write"], types: ["dms:Channel", "post:PostChannel"], room: "post-scans" },
    { sign: "+", art: ["read"], types: ["dms:ChannelFault"], room: "post-scans" },
    { sign: "+", art: ["read", "write", "delete"], types: ["dms:RejectedCases"], room: "post-scans" },
    { sign: "+", art: ["read", "history"], types: ["post:Incoming", "post:Filing", "post:Voided"], room: "post-in" },
    { sign: "+", art: ["read", "history"], types: ["post:Outgoing", "post:Proof", "post:Voided"], room: "post-out" },
    { sign: "+", art: ["read", "history"], types: ["post:Correspondence"], room: "post-directory" },
    { sign: "+", art: ["read"], types: ["base:Carrier"], room: "root" } ] },
  /** For the account of a scanner: delivers into the post channels and reads nothing. */
  { name: "scanner", assign: "account", rights: [
    { sign: "+", art: ["create"], types: ["dms:Document"], room: "post-scans" } ] },
  /**
   * For agents: reads the scans not filed yet, the lines of the book of incoming letters and the
   * names of the correspondences, and proposes where a letter belongs. Files nothing.
   */
  { name: "suggester", assign: "account", rights: [
    { sign: "+", art: ["read"], types: ["dms:Document", "dms:Image"], room: "post-scans" },
    { sign: "+", art: ["read"], types: ["post:Incoming"], room: "post-in" },
    { sign: "+", art: ["read", "create", "write", "delete"], types: ["post:Suggestion"], room: "post-in" },
    { sign: "+", art: ["read"], types: ["post:Correspondence"], room: "post-directory" } ] },
  /**
   * For everyone who hands in letters. `create` at `post-dispatch`, where no line ever lies, is what
   * `submit` asks for; it shows nothing and makes nothing by itself.
   */
  { name: "member", rights: [
    { sign: "+", art: ["read", "create"], types: ["post:Outgoing"], room: "post-dispatch" } ] },
  /**
   * For the accounts of modules that hand in letters: reads the lines, not the letters. `write` is
   * for `about` at the lines the account handed in; `guardOutgoing` refuses the rest.
   */
  { name: "submitter", assign: "account", rights: [
    { sign: "+", art: ["read", "create"], types: ["post:Outgoing"], room: "post-dispatch" },
    { sign: "+", art: ["read", "write"], types: ["post:Outgoing"], room: "post-out" } ] },
  /**
   * Only for the module's account `system`: keeps the correspondences, the settings and the
   * counters, places a correspondence in its own room, and keeps both books with the tasks at their
   * lines. It makes the copies of the letters to be sent, deletes those withdrawn and freezes those sent. It grants
   * nothing. It makes the post channels; `dms` lets their documents go to a correspondence and back in
   * its name, which takes `place` and `remove` there. Documents to be sent may lie anywhere, so they
   * are read from the root down. At the root it reads
   * whom a correspondence is with, who its members are and to which groups the caller belongs.
   */
  { name: "keeper", assign: "account",
    selfService: "held only by the module's account, which acts in operations that check the caller first and in hooks",
    rights: [
    { sign: "+", art: ["read", "create", "write"], types: ["post:Correspondence"], room: "post-directory" },
    { sign: "+", art: ["read", "create", "write"], types: ["post:Incoming", "post:Filing", "post:Voided"], room: "post-in" },
    { sign: "+", art: ["read", "create", "write", "delete"], types: ["tasks:Task"], room: "post-in" },
    { sign: "+", art: ["read", "write", "delete"], types: ["post:Suggestion"], room: "post-in" },
    { sign: "+", art: ["place"], types: ["post:Correspondence"], room: "post-letters" },
    { sign: "+", art: ["place", "remove"], types: ["post:Incoming", "tasks:Task"], room: "post-letters" },
    { sign: "+", art: ["read", "create", "write", "delete"], types: ["post:Outgoing", "post:Proof", "post:Voided", "tasks:Task"], room: "post-out" },
    { sign: "+", art: ["place", "delete"], types: ["post:Outgoing", "tasks:Task"], room: "post-letters" },
    { sign: "+", art: ["create", "write", "freeze"], types: ["dms:Document"], room: "post-dispatch" },
    { sign: "+", art: ["create", "write", "freeze"], types: ["dms:Document"], room: "post-letters" },
    { sign: "+", art: ["delete"], types: ["dms:Document", "dms:Rendition", "dms:UnpackAttempt", "dms:UnpackPendingFailure"], room: "post-dispatch" },
    { sign: "+", art: ["delete"], types: ["dms:Document", "dms:Rendition", "dms:UnpackAttempt", "dms:UnpackPendingFailure"], room: "post-letters" },
    { sign: "+", art: ["read"], types: ["dms:Document"], room: "root" },
    { sign: "+", art: ["place", "remove"], types: ["dms:Document", "dms:Rendition", "dms:UnpackAttempt", "dms:UnpackPendingFailure"], room: "post-letters" },
    { sign: "+", art: ["place", "remove"], types: ["dms:Document", "dms:Rendition", "dms:UnpackAttempt", "dms:UnpackPendingFailure"], room: "post-dispatch" },
    { sign: "+", art: ["create"], types: ["base:Room", "dms:Channel"], room: "post-scans" },
    { sign: "+", art: ["create", "write"], types: ["post:PostChannel"], room: "post-scans" },
    { sign: "+", art: ["read"], types: ["dms:Channel", "post:PostChannel"], room: "root" },
    { sign: "+", art: ["read", "create", "write"], types: ["post:Config", "post:Counter"], room: "post-work" },
    { sign: "+", art: ["read"], types: ["base:Person", "base:Company", "base:Carrier", "base:PersonAccount", "base:GroupMembership", "base:Room"], room: "root" } ] },
  /**
   * Only for the module's account `access`, which only the hook `onCorrespondence` uses: makes the
   * room and the group of a correspondence and keeps the memberships. It holds the rights of
   * `correspondent` below `post-letters`, because nobody hands on more than they hold.
   */
  { name: "accessKeeper", assign: "account",
    selfService: "held only by the module's account, which grants only the profile correspondent, at the rooms of correspondences, to the members they name",
    rights: [
    { sign: "+", art: ["read", "write"], types: ["post:Correspondence"], room: "post-directory" },
    { sign: "+", art: ["create"], types: ["base:Room"], room: "post-letters" },
    { sign: "+", art: ["grant", "read"], types: ["base:Group", "base:GroupMembership", "base:Assignment"], room: "post-letters" },
    { sign: "+", art: ["read"], types: ["post:Correspondence", "post:Incoming", "post:Filing", "post:Outgoing", "post:Proof", "post:Voided", "dms:Document", "dms:Image", "tasks:Task"], room: "post-letters" },
    { sign: "+", art: ["read"], types: ["base:Carrier", "base:Room"], room: "root" } ] },
];

/** The module's own accounts. The first one also runs the placement rule, the transaction hook and the setup. */
export const carriers: CarrierDef[] = [
  { name: "system", profiles: ["keeper"] },
  { name: "access", profiles: ["accessKeeper"] },
];

/**
 * A correspondence, created in `post-directory`, lies in its own room as well. The rule also
 * reserves `room`: the kernel lets only the module's accounts link or unlink it.
 */
export const placements = [
  { name: "inOwnRoom", type: "post:Correspondence", on: "room", action: "place", target: "room" },
];

/**
 * Code in ops/.
 * - `openCorrespondence {withPerson | withCompany, topic?, members?}` finds the correspondence or
 *   makes it, for whoever may create correspondences (`postOffice`); answers `{id, created}`. An
 *   existing one keeps its members.
 * - `changeMembers {correspondence, add?, remove?}` for the members of the correspondence and for
 *   whoever may write the settings (`manager`); answers `{members}`. Only on a person's own request,
 *   because it decides who reads letters.
 * - `createChannel {name, from?, description?}` makes a channel where scanned letters arrive, with a room
 *   of its own, for whoever may write the settings (`manager`); answers `{id, room}`.
 * - `noteLetter {from | returnOf, receivedOn?, subject?, note?}` enters a letter that is not scanned;
 *   answers `{id, number}`. With `returnOf` it is filed at once, as below.
 * - `fileLetter {incoming, correspondence | withPerson | withCompany, topic?, members?}` moves a
 *   letter to a correspondence, opened if need be; answers `{correspondence, opened, unconfirmed}`.
 *   With `returnOf` in place of the correspondence it is a sent letter that came back: it goes to the
 *   correspondence it was sent from, the sent letter becomes `returned`, and its sender is asked.
 * - `confirmReceipt {incoming, note?}` for the members of the correspondence.
 * - `undoFiling {incoming, reason}` takes the letter back: members always, `postOffice` within
 *   `undoDays`.
 * - `correctLine {incoming, receivedOn?, subject?, confirmReceipt?}` for `postOffice`.
 * - `voidLetter {incoming, reason}` marks a line entered by mistake.
 * - `takeIn` (every minute): a line for each new document in a post channel.
 * - `submit {letters: [{documents, recipient, addressText, subject, concerns?, submissionKey?, topic?,
 *   members?, method?, confidential?, sender?}]}`, or one such letter by itself, at most 20: hands in
 *   letters to be sent on paper, for whoever has the profile `member` or `submitter`; answers
 *   `{letters: [{id, created, state, correspondence, opened}]}`. Copies are made; the documents stay as they
 *   are. An account that is no person names `concerns` and `submissionKey`.
 * - `withdraw {outgoing, reason?}` for whoever handed it in or sends it; answers `{state}`:
 *   `withdrawn`, or `stop` once it is printed.
 * - `markPrinted {outgoing, again?}` for `postOffice`, for a confidential letter its sender.
 * - `recordSent {outgoing, method?, sentOn?, trackingNumber?}` for `postOffice`; answers
 *   `{number, correspondence}`.
 * - `rejectLetter {outgoing, reason}` gives a letter back; `sortOut {outgoing}` ends a stopped one.
 * - `correctLetter {outgoing, addressText?, method?, sentOn?}`: address and way before it is sent,
 *   the day of sending on the day it was recorded.
 * - `fileProof {outgoing, document | waivedReason, receivedOn?, trackingNumber?}`.
 * - `voidSent {outgoing, reason}` marks a letter recorded as sent by mistake, on the same day.
 * - `myLetters {handedIn?, offset?}`: the letters the caller sends, or with `handedIn` those the caller
 *   handed in, newest first, 50 at a time; answers `{letters, total}`. Whoever hands in a letter need not
 *   be able to read its line.
 * - `tend` (every hour): freezes sent letters `dms` was still working on, asks for proofs.
 * Hook handlers:
 * - `onCorrespondence`: the room, the group and its assignment for a new correspondence; the
 *   memberships follow `members`.
 * - `checkCorrespondence`: the rules on the end state of each order.
 * - `guardChannel`: only `createChannel` makes a post channel.
 * - `guardDelete`: a right on a part, such as a suggestion, does not delete the whole object.
 * - `guardLine`: number, sender, state, scan and `returnOf` of a line are written by the module only.
 * - `checkIncoming`: the same for the lines of the book of incoming letters, and the form of a suggestion.
 * - `guardOutgoing`, `checkOutgoing`: the same for the book of outgoing letters.
 * - `setUp`: the settings with their defaults.
 */
export const operations: OperationDef[] = [
  { name: "openCorrespondence", impersonates: ["system"] },
  { name: "changeMembers", impersonates: ["system"], humanOnly: true },
  { name: "createChannel", impersonates: ["system"] },
  { name: "noteLetter", impersonates: ["system"] },
  { name: "fileLetter", impersonates: ["system"] },
  { name: "confirmReceipt", impersonates: ["system"], humanOnly: true },
  { name: "undoFiling", impersonates: ["system"] },
  { name: "correctLine", impersonates: ["system"] },
  { name: "voidLetter", impersonates: ["system"] },
  { name: "takeIn" },
  { name: "submit", impersonates: ["system"] },
  { name: "withdraw", impersonates: ["system"] },
  { name: "markPrinted", impersonates: ["system"] },
  { name: "recordSent", impersonates: ["system"] },
  { name: "rejectLetter", impersonates: ["system"] },
  { name: "sortOut", impersonates: ["system"] },
  { name: "correctLetter", impersonates: ["system"] },
  { name: "fileProof", impersonates: ["system"] },
  { name: "voidSent", impersonates: ["system"] },
  { name: "myLetters", impersonates: ["system"], dataSource: true },
  { name: "tend" },
  { name: "guardOutgoing", impersonates: ["system"], hookOnly: true },
  { name: "checkOutgoing", hookOnly: true },
  { name: "guardChannel", impersonates: ["system"], hookOnly: true },
  { name: "guardDelete", hookOnly: true },
  { name: "guardLine", impersonates: ["system"], hookOnly: true },
  { name: "checkIncoming", hookOnly: true },
  { name: "onCorrespondence", impersonates: ["access"], hookOnly: true },
  { name: "checkCorrespondence", hookOnly: true },
  { name: "setUp", hookOnly: true },
];
export const hooks: HookDef[] = [
  { type: "post:Correspondence", on: "create", phase: "after", op: "onCorrespondence" },
  { type: "post:Correspondence", on: "link", end: "members", phase: "after", op: "onCorrespondence" },
  { type: "post:Correspondence", on: "unlink", end: "members", phase: "after", op: "onCorrespondence" },
  { type: "post:Correspondence", phase: "transaction", on: ["create", "attach", "update", "link", "unlink"], op: "checkCorrespondence" },
  { type: "post:PostChannel", on: "create", phase: "before", op: "guardChannel" },
  { type: "post:Incoming", on: "update", phase: "before", op: "guardLine" },
  { type: "post:Incoming", on: "link", end: "document", phase: "before", op: "guardLine" },
  { type: "post:Incoming", on: "unlink", end: "document", phase: "before", op: "guardLine" },
  { type: "post:Incoming", on: "link", end: "returnOf", phase: "before", op: "guardLine" },
  { type: "post:Incoming", on: "unlink", end: "returnOf", phase: "before", op: "guardLine" },
  { type: "post:Incoming", phase: "transaction", on: ["create", "attach", "update", "link", "unlink", "part"], op: "checkIncoming" },
  { type: "post:Outgoing", on: "update", phase: "before", op: "guardOutgoing" },
  { type: "post:Outgoing", on: "link", end: "correspondence", phase: "before", op: "guardOutgoing" },
  { type: "post:Outgoing", on: "unlink", end: "correspondence", phase: "before", op: "guardOutgoing" },
  { type: "post:Outgoing", on: "link", end: "enclosures", phase: "before", op: "guardOutgoing" },
  { type: "post:Outgoing", on: "unlink", end: "enclosures", phase: "before", op: "guardOutgoing" },
  { type: "post:Outgoing", on: "link", end: "sender", phase: "before", op: "guardOutgoing" },
  { type: "post:Outgoing", on: "unlink", end: "sender", phase: "before", op: "guardOutgoing" },
  { type: "post:Outgoing", on: "link", end: "submittedBy", phase: "before", op: "guardOutgoing" },
  { type: "post:Outgoing", on: "unlink", end: "submittedBy", phase: "before", op: "guardOutgoing" },
  { type: "post:Outgoing", on: "link", end: "about", phase: "before", op: "guardOutgoing" },
  { type: "post:Outgoing", on: "unlink", end: "about", phase: "before", op: "guardOutgoing" },
  { type: "post:Outgoing", on: "link", end: "printedBy", phase: "before", op: "guardOutgoing" },
  { type: "post:Outgoing", on: "unlink", end: "printedBy", phase: "before", op: "guardOutgoing" },
  { type: "post:Outgoing", on: "link", end: "sentBy", phase: "before", op: "guardOutgoing" },
  { type: "post:Outgoing", on: "unlink", end: "sentBy", phase: "before", op: "guardOutgoing" },
  { type: "post:Proof", on: "update", phase: "before", op: "guardOutgoing" },
  { type: "post:Proof", on: "link", end: "outgoing", phase: "before", op: "guardOutgoing" },
  { type: "post:Proof", on: "unlink", end: "outgoing", phase: "before", op: "guardOutgoing" },
  { type: "post:Proof", on: "link", end: "document", phase: "before", op: "guardOutgoing" },
  { type: "post:Proof", on: "unlink", end: "document", phase: "before", op: "guardOutgoing" },
  { type: "post:Outgoing", phase: "transaction", on: ["create", "attach", "update", "link", "unlink"], op: "checkOutgoing" },
  { type: "post:Correspondence", on: "delete", phase: "before", op: "guardDelete" },
  { type: "post:PostChannel", on: "delete", phase: "before", op: "guardDelete" },
  { type: "post:Incoming", on: "delete", phase: "before", op: "guardDelete" },
  { type: "post:Outgoing", on: "delete", phase: "before", op: "guardDelete" },
  { on: "activate", op: "setUp" },
];

export const schedules: ScheduleDef[] = [
  { op: "takeIn", rrule: "FREQ=MINUTELY" },
  { op: "tend", rrule: "FREQ=HOURLY" },
];

export const filters: Record<string, FilterDef> = {
  /** Documents of a post channel, from its day on, that have no line in the book yet. A clone of a scan never arrived by post. */
  toTakeIn: { type: "dms:Document", where: "_createdAt >= channel.from and incomingLetter.empty() and container.empty() and duplicateOf.empty() and clonedFrom.empty()" },
  /** Letters nobody has filed yet. */
  unfiled: { type: "post:Incoming", where: "state = 'unfiled'" },
  /** Scans to suggest a filing for: their line is not filed, their text is there, and nothing is suggested yet. */
  toSuggest: { type: "dms:Document", where: "_texts.md.exists() and incomingLetter.state = 'unfiled' and incomingLetter.suggestedCorrespondence.empty() and incomingLetter.suggestedName.empty()" },
  /** Filed letters whose receipt nobody has confirmed yet. */
  unconfirmed: { type: "post:Incoming", where: "state = 'unconfirmed'" },
  /** Sent letters and filed proofs not frozen yet that no work holds open any more. */
  toFreeze: { type: "dms:Document", where: "_frozen = false and _freezable = true and (outgoingLetters.sentOn.exists() or proofOfSending.receivedOn.exists())" },
  /** Proofs of sending it is time to ask for. */
  proofDue: { type: "post:Proof", where: "askOn <= today()" },
  /** Letters still to be sent. */
  toSend: { type: "post:Outgoing", where: "state = 'to_send'" },
  /** Letters recorded as sent, those that came back included. */
  sent: { type: "post:Outgoing", where: "state in ('sent', 'returned')" },
  /** Letters the post office gave back. */
  rejected: { type: "post:Outgoing", where: "state = 'rejected'" },
  /** Letters that came back undelivered. */
  returned: { type: "post:Outgoing", where: "state = 'returned'" },
};
