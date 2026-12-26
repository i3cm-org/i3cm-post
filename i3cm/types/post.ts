import { ns, requires, noFreeze, notClonable, movesWithHost, defaultView, indexed, searchable, partOf, unique, Ref, LocalDate, DateTime, Int, Enum, AnyObject } from "@i3cm/lib";
import { Carrier, Person, Company, Room, ModuleConfig } from "@i3cm/base";
import { Document, Channel } from "@i3cm/dms";

/**
 * The correspondence with one person or company: the letters exchanged with it, in both directions.
 * They lie in a room of their own, which only its correspondents read (`members`, kept in step
 * with a group in that room). Authorities, courts and associations are companies. Exactly one of
 * `withPerson` and `withCompany` is set. Made with the first letter, by the module only.
 */
@ns("post") @noFreeze @notClonable @defaultView({ icon: "correspondence.svg", views: ["post:correspondences", "post:myCorrespondences"] })
export class Correspondence {
  /** The name shown, kept by the module: the correspondent's name ("Last, First" for a person) and the topic. */
  @indexed @searchable name!: string;
  withPerson?: Ref<Person, "correspondences">;
  withCompany?: Ref<Company, "correspondences">;
  /** An area of its own when not everyone may read everything, such as "Personnel". */
  @indexed topic?: string;
  /** Correspondent and topic as one key, set by the module: only one correspondence for each. */
  @unique @indexed key!: string;
  /** The people and groups who read this correspondence. At least one. */
  members!: Ref<Carrier, "memberOfCorrespondences">[];
  /** Letters received here have to be confirmed by a correspondent. */
  confirmReceipt?: boolean;
  /** Its letters are confidential: the default readers of the settings never read here. */
  confidential?: boolean;
  /** The room of the correspondence; set by the module only. */
  room!: Ref<Room, "correspondence", "0..1">;
  /** Closed: takes no new letters and stays readable. */
  @indexed closedOn?: LocalDate;
}

/**
 * A line in the book of incoming letters. It stays in the book when the letter itself moves to a
 * correspondence. `number` and `document` never change once set.
 */
@ns("post") @noFreeze @notClonable @defaultView({ icon: "incoming.svg", views: ["post:incoming", "post:toFile", "post:toConfirm"] })
export class Incoming {
  /** Such as `E-2027-0043`, given by the module. */
  @unique @indexed number!: string;
  /** The day the letter arrived; by default the day of the scan. */
  @indexed receivedOn!: LocalDate;
  /** The scanned letter; missing on a line entered by hand. */
  document?: Ref<Document, "incomingLetter", "0..1">;
  /** The sender's name as text, as it was when the letter was filed. */
  @indexed @searchable partyText?: string;
  @searchable subject?: string;
  /** One of our own letters that came back; set and taken off with the filing. */
  returnOf?: Ref<Outgoing, "returns">;
  /** Asks for a confirmation of this letter alone. */
  confirmReceipt?: boolean;
  /** A remark; only on lines without a scan. */
  note?: string;
  /** Where the letter stands, kept by the module. */
  @indexed state!: Enum<"unfiled" | "unconfirmed" | "filed" | "noted" | "voided">;
}

/**
 * One filing of an incoming letter to a correspondence. Written by the module only and never
 * changed, only confirmed or undone; at most one filing of a letter is not undone.
 */
@ns("post") @noFreeze @notClonable
export class Filing {
  @partOf incoming!: Ref<Incoming, "filings">;
  correspondence!: Ref<Correspondence, "filings">;
  /** What the letter is about: a project, a customer or any other object. */
  concerns?: Ref<AnyObject, "letterFilings">[];
  filedAt!: DateTime;
  filedBy!: Ref<Carrier, "filedLetters">;
  confirmedAt?: DateTime;
  confirmedBy?: Ref<Carrier, "confirmedLetters">;
  /** What was done, such as about a letter that came back. The post office reads it, so there is none in a confidential correspondence. */
  confirmedNote?: string;
  @indexed undoneAt?: DateTime;
  undoneBy?: Ref<Carrier, "undoneFilings">;
  undoneReason?: string;
}

/**
 * A line in the book of outgoing letters. Without `sentOn` the letter is still to be sent. Once
 * sent, the line keeps its number, correspondent, address, letter, way of sending and sender.
 */
@ns("post") @noFreeze @notClonable @defaultView({ icon: "outgoing.svg", views: ["post:outgoing", "post:toSend", "post:cameBack"] })
export class Outgoing {
  /** Such as `A-2027-0017`, given by the module when the letter is recorded as sent. */
  @unique @indexed number?: string;
  correspondence!: Ref<Correspondence, "outgoing">;
  /** The recipient's name and address as they are on the envelope. */
  @indexed @searchable partyText!: string;
  addressText!: string;
  /** The address as handed in, once the post office corrected it: a repeated call still finds the letter. */
  submittedAddress?: string;
  @searchable subject!: string;
  /** What is in the envelope: copies made for sending, frozen when sent. */
  enclosures!: Ref<Document, "outgoingLetters">[];
  sender?: Ref<Carrier, "sentLetters">;
  @indexed method!: Enum<"letter" | "registered_drop" | "registered_handover" | "registered_receipt" | "courier" | "messenger">;
  printedAt?: DateTime;
  printedBy?: Ref<Carrier, "printedLetters">;
  @indexed sentOn?: LocalDate;
  sentBy?: Ref<Carrier, "dispatchedLetters">;
  /** The day it was recorded as sent; only on that day the post office corrects `sentOn`. */
  recordedOn?: LocalDate;
  /** The day it came back, exactly while `state` is `returned`. */
  @indexed returnedOn?: LocalDate;
  /** Who handed the letter in: a person or the account of a module. */
  submittedBy?: Ref<Carrier, "submittedLetters">;
  /** The post office sees the line only, never the letter. */
  @indexed confidential?: boolean;
  rejectedReason?: string;
  withdrawnReason?: string;
  /** The object the letter belongs to, such as a reminder of another module. */
  about?: Ref<AnyObject, "outgoingPost">[];
  /** Account and key of whoever handed the letter in: the same key never makes a second letter. */
  @unique @indexed submissionKey?: string;
  @indexed state!: Enum<"to_send" | "rejected" | "stop" | "sent" | "returned" | "voided">;
}

/** The proof of sending of an outgoing letter. It proves sending or delivery, not legal receipt. */
@ns("post") @noFreeze @notClonable
export class Proof {
  @partOf outgoing!: Ref<Outgoing, "proofs">;
  @indexed trackingNumber?: string;
  expected!: Enum<"delivery_record" | "return_receipt" | "messenger_protocol">;
  /** Lies in the correspondence beside the letter; frozen when filed. */
  document?: Ref<Document, "proofOfSending">;
  @indexed receivedOn?: LocalDate;
  /** The day from which the post office is asked for the proof; emptied once it was asked. */
  @indexed askOn?: LocalDate;
  /** Why no proof is kept. */
  waivedReason?: string;
}

/** The last number given in a book and year. Written by the module only. */
@ns("post") @noFreeze @notClonable
export class Counter {
  /** Book and year, such as `in-2027`. */
  @unique @indexed key!: string;
  last!: Int;
}

/** The settings of the tenant, changed by the manager. The kernel keeps at most one; the module makes it when it is activated. */
@ns("post") @noFreeze
export class Config extends ModuleConfig {
  /** Who reads a correspondence nobody was named for. Required before letters can be filed or sent. */
  defaultMembers!: Ref<Carrier, "defaultForPost">[];
  /** Days until a missing confirmation is brought up; 2 by default. */
  confirmationDays!: Int;
  /** Days after sending until the proof is asked for; 10 by default. */
  proofDays!: Int;
  /** Days in which the post office may undo a filing; 30 by default. */
  undoDays!: Int;
  /** Years the books and letters are kept; 6 by default. */
  retentionYears!: Int;
}

/** Marks a channel of documents where scanned paper letters arrive. Made by `createChannel`: `dms` lets documents go only from a channel this module made. */
@ns("post") @requires(Channel) @noFreeze
export class PostChannel {
  /** Documents that arrived earlier get no line in the book. */
  from!: LocalDate;
}

/**
 * A proposal where an incoming letter belongs, by an agent or a person: a correspondence or, for a
 * sender not known yet, a name. Only at a letter nobody has filed; taken off when it is filed or voided.
 */
@ns("post") @requires(Incoming) @noFreeze @movesWithHost
export class Suggestion {
  suggestedCorrespondence?: Ref<Correspondence, "suggestions">;
  /** For a sender not known yet. */
  suggestedName?: string;
  suggestedAddress?: string;
  suggestedConcerns?: Ref<AnyObject, "letterSuggestions">[];
  reason?: string;
}

/** A line entered by mistake. Its number stays taken. */
@ns("post") @requires(Incoming, Outgoing) @noFreeze @movesWithHost
export class Voided {
  voidedReason!: string;
  voidedAt!: DateTime;
}
