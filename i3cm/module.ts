import type { ProfileDef, FilterDef, CarrierDef, OperationDef, HookDef, ScheduleDef } from "@i3cm/lib";

/**
 * Letters on paper: a book of incoming letters, a book of outgoing letters, and the correspondence
 * with each person or company. Rights come from rooms: every correspondence has a room of its own
 * below `post-letters`, read only by its correspondents.
 */
export const module = { name: "post", requires: ["base", "tasks", "dms"], version: "0.1.0-alpha.1", minKernel: "0.13.0" };

/**
 * - `post-in`: the lines of the book of incoming letters;
 * - `post-out`: the lines of the book of outgoing letters;
 * - `post-dispatch`: letters still to be sent, except confidential ones;
 * - `post-directory`: the correspondences with their names and members, without letters;
 * - `post-letters`: the parent of the rooms of the correspondences; nobody is assigned here;
 * - `post-work`: settings and counters.
 */
export const rooms: string[] = ["post-in", "post-out", "post-dispatch", "post-directory", "post-letters", "post-work"];

export const profiles: ProfileDef[] = [
  /**
   * Whoever handles the post. Reads both books and the letters still to be sent, and the persons,
   * companies, accounts and groups to name a correspondent and its readers. `create` on
   * correspondences is what `openCorrespondence` asks for; an order of the caller's own that
   * creates one is refused by `checkCorrespondence`.
   */
  { name: "postOffice", rights: [
    { sign: "+", art: ["read"], types: ["post:Incoming", "post:Filing", "post:Suggestion", "post:Voided"], room: "post-in" },
    { sign: "+", art: ["read", "write"], types: ["tasks:Task"], room: "post-in" },
    { sign: "+", art: ["read"], types: ["post:Outgoing", "post:Proof", "post:Voided"], room: "post-out" },
    { sign: "+", art: ["read"], types: ["dms:Document", "dms:Image"], room: "post-dispatch" },
    { sign: "+", art: ["read", "create"], types: ["post:Correspondence"], room: "post-directory" },
    { sign: "+", art: ["read"], types: ["base:Person", "base:Company", "base:Carrier"], room: "root" } ] },
  /** Reads the letters of one correspondence and sees the task to confirm a receipt. Assigned only by the module, at the room of a correspondence. */
  { name: "correspondent", assign: "data", rights: [
    { sign: "+", art: ["read"], types: ["post:Correspondence", "post:Incoming", "post:Filing", "post:Outgoing", "post:Proof", "post:Voided", "dms:Document", "dms:Image", "tasks:Task"] } ] },
  /**
   * Sets how letters are handled. Reads the books with their history, but no letters. Whoever may
   * write the settings may change the members of every correspondence (`changeMembers`).
   */
  { name: "manager", rights: [
    { sign: "+", art: ["read", "write"], types: ["post:Config", "base:ModuleConfig"], room: "post-work" },
    { sign: "+", art: ["read", "history"], types: ["post:Incoming", "post:Filing", "post:Voided"], room: "post-in" },
    { sign: "+", art: ["read", "history"], types: ["post:Outgoing", "post:Proof", "post:Voided"], room: "post-out" },
    { sign: "+", art: ["read", "history"], types: ["post:Correspondence"], room: "post-directory" },
    { sign: "+", art: ["read"], types: ["base:Carrier"], room: "root" } ] },
  /** For agents: reads the book of incoming letters and the names of the correspondences, and proposes where a letter belongs. */
  { name: "suggester", assign: "account", rights: [
    { sign: "+", art: ["read"], types: ["post:Incoming", "post:Filing"], room: "post-in" },
    { sign: "+", art: ["read", "create", "write"], types: ["post:Suggestion"], room: "post-in" },
    { sign: "+", art: ["read"], types: ["post:Correspondence"], room: "post-directory" } ] },
  /** For the accounts of modules that hand in letters: reads the lines, not the letters. */
  { name: "submitter", assign: "account", rights: [
    { sign: "+", art: ["read"], types: ["post:Outgoing"], room: "post-out" } ] },
  /**
   * Only for the module's account `system`: keeps the correspondences, the settings and the
   * counters, places a correspondence in its own room, and keeps the book of incoming letters with
   * the tasks at its lines. It grants nothing. A letter arrives in the room of any channel and moves
   * to a correspondence, so documents are read, placed and removed from the root down. At the root it reads
   * whom a correspondence is with, who its members are and to which groups the caller belongs.
   */
  { name: "keeper", assign: "account",
    selfService: "held only by the module's account, which acts in operations that check the caller first and in hooks",
    rights: [
    { sign: "+", art: ["read", "create", "write"], types: ["post:Correspondence"], room: "post-directory" },
    { sign: "+", art: ["read", "create", "write"], types: ["post:Incoming", "post:Filing", "post:Voided"], room: "post-in" },
    { sign: "+", art: ["read", "create", "write", "delete"], types: ["tasks:Task"], room: "post-in" },
    { sign: "+", art: ["place"], types: ["post:Correspondence"], room: "post-letters" },
    { sign: "+", art: ["place", "remove"], types: ["post:Incoming", "tasks:Task"], room: "post-letters" },
    { sign: "+", art: ["read"], types: ["dms:Document"], room: "root" },
    { sign: "+", art: ["place", "remove"], types: ["dms:Document", "dms:Rendition", "dms:UnpackAttempt", "dms:UnpackPendingFailure"], room: "root" },
    { sign: "+", art: ["read"], types: ["dms:Channel", "post:PostChannel"], room: "root" },
    { sign: "+", art: ["read", "create", "write"], types: ["post:Config", "post:Counter"], room: "post-work" },
    { sign: "+", art: ["read"], types: ["base:Person", "base:Company", "base:Carrier", "base:GroupMembership", "base:Room"], room: "root" } ] },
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
 * - `noteLetter {from, receivedOn?, subject?, note?}` enters a letter that is not scanned; answers
 *   `{id, number}`.
 * - `fileLetter {incoming, correspondence | withPerson | withCompany, topic?, members?}` moves a
 *   letter to a correspondence, opened if need be; answers `{correspondence, opened, unconfirmed}`.
 * - `confirmReceipt {incoming}` for the members of the correspondence.
 * - `undoFiling {incoming, reason}` takes the letter back: members always, `postOffice` within
 *   `undoDays`.
 * - `correctLine {incoming, receivedOn?, subject?, confirmReceipt?}` for `postOffice`.
 * - `voidLetter {incoming, reason}` marks a line entered by mistake.
 * - `takeIn` (every minute): a line for each new document in a post channel.
 * Hook handlers:
 * - `onCorrespondence`: the room, the group and its assignment for a new correspondence; the
 *   memberships follow `members`.
 * - `checkCorrespondence`: the rules on the end state of each order.
 * - `guardLine`: number, sender, state and scan of a line are written by the module only.
 * - `checkIncoming`: the same for the lines of the book of incoming letters.
 * - `setUp`: the settings with their defaults.
 */
export const operations: OperationDef[] = [
  { name: "openCorrespondence", impersonates: ["system"] },
  { name: "changeMembers", impersonates: ["system"], humanOnly: true },
  { name: "noteLetter", impersonates: ["system"] },
  { name: "fileLetter", impersonates: ["system"] },
  { name: "confirmReceipt", impersonates: ["system"], humanOnly: true },
  { name: "undoFiling", impersonates: ["system"] },
  { name: "correctLine", impersonates: ["system"] },
  { name: "voidLetter", impersonates: ["system"] },
  { name: "takeIn" },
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
  { type: "post:Incoming", on: "update", phase: "before", op: "guardLine" },
  { type: "post:Incoming", on: "link", end: "document", phase: "before", op: "guardLine" },
  { type: "post:Incoming", on: "unlink", end: "document", phase: "before", op: "guardLine" },
  { type: "post:Incoming", phase: "transaction", on: ["create", "attach", "update", "link", "unlink", "part"], op: "checkIncoming" },
  { on: "activate", op: "setUp" },
];

export const schedules: ScheduleDef[] = [
  { op: "takeIn", rrule: "FREQ=MINUTELY" },
];

export const filters: Record<string, FilterDef> = {
  /** Documents of a post channel, from its day on, that have no line in the book yet. */
  toTakeIn: { type: "dms:Document", where: "_createdAt >= channel.from and incomingLetter.empty() and container.empty() and duplicateOf.empty()" },
  /** Letters nobody has filed yet. */
  unfiled: { type: "post:Incoming", where: "state = 'unfiled'" },
  /** Filed letters whose receipt nobody has confirmed yet. */
  unconfirmed: { type: "post:Incoming", where: "state = 'unconfirmed'" },
  /** Letters still to be sent. */
  toSend: { type: "post:Outgoing", where: "state = 'to_send'" },
  /** Letters recorded as sent, those that came back included. */
  sent: { type: "post:Outgoing", where: "state in ('sent', 'returned')" },
  /** Letters the post office gave back. */
  rejected: { type: "post:Outgoing", where: "state = 'rejected'" },
  /** Letters that came back undelivered. */
  returned: { type: "post:Outgoing", where: "state = 'returned'" },
};
