@0xc03ee885969f3b98;

# The Scribant client–server protocol (spec 5.5). Each Cap'n Proto message travels in one
# WebSocket binary frame, packed, at most 1 MiB.
#
# Methods are numbered in the order they are built (decision 0010): what exists is here, and
# later steps add methods after it. Never renumber or reuse a number.
#
# Conventions:
# - Ids (orgs, objects, principals, devices, grants, mutations) are 16-byte UUIDs as Data.
# - Times are microseconds since the Unix epoch, UTC, as Int64.
# - Bodies and patches are JSON text, valid against the object's type (spec 4.4).
# - An empty Data or Text means "none" where a field is optional.

# ---------------------------------------------------------------------------------------------
# Before sign-in

interface Gate {
  # The only interface before authentication (spec 5.3). Each connection has one Gate, and
  # each challenge's nonce is used at most once.

  challenge @0 (clientNonce :Data)
            -> (nonce :Data, serverTime :Int64, orgId :Data, tlsBinding :Bool,
                orgKey :Data, orgSignature :Data);
  # `tlsBinding` is true when TLS ends at the Scribant server: the signature must then cover
  # this connection's TLS exporter value (signInMessage in scribant-proto). Behind a TLS proxy
  # it is false and the exporter part is empty (decision 0010).
  #
  # The server proves it holds the org's signing key (spec 5.2, decision 0011): `orgSignature`
  # is the org key's ECDSA P-256 signature, DER-encoded, of the server-proof message over
  # `clientNonce` (32 random bytes from the client), `nonce` and the exporter. `orgKey` is the
  # org's public key, which the client compares with the one it pinned at enrolment.

  authenticate @1 (deviceId :Data, signature :Data, client :ClientInfo)
               -> (session :Session, server :ServerInfo);
  # `signature` is the device key's ECDSA P-256 signature, DER-encoded, of the sign-in message
  # for the last challenge. Any failure says only "refused".

  enrol @2 (code :Text, publicKey :Data, name :Text, platform :Text, keyKind :Text,
            signature :Data)
        -> (deviceId :Data, userId :Data, pending :Bool);
  # Enrols a new device with a single-use code (spec 5.3). `publicKey` is the device's P-256
  # key in uncompressed SEC1 form, and `signature` its signature, DER-encoded, of the
  # enrolment message for the last challenge: proof that the device holds the private key.
  # Any failure says only "refused", and counts towards closing the connection. The device
  # then signs in as usual, with a new challenge.
  #
  # `pending` is true where the org approves each new device (spec 10.2) and this one now
  # waits: it may not sign in until an Owner or Admin approves it. It asks how it stands with
  # `waiting`.

  waiting @3 (deviceId :Data, signature :Data) -> (state :Text);
  # How a device that enrolled stands: `pending` while it waits for approval, `active` once it
  # may sign in, which it then does with a new challenge, or `revoked` if it was turned down.
  # `signature` is as for `authenticate`, over the last challenge, so that only the device
  # itself is told. Any failure says only "refused".

  withdraw @4 (deviceId :Data, signature :Data) -> ();
  # A device that waits for approval takes its request back: it is removed from the org's
  # devices, which is audited. `signature` is as for `waiting`. A device that is not waiting
  # is refused.
}

struct ClientInfo {
  platform @0 :Text;   # macos, ios, ipados, windows, linux or android
  version  @1 :Text;   # the client's version
}

struct ServerInfo {
  version  @0 :Text;
  orgId    @1 :Data;
  userId   @2 :Data;
  deviceId @3 :Data;
}

# ---------------------------------------------------------------------------------------------
# The session

interface Session {
  sync    @0 (cursor :UInt64, scopes :List(Scope), listener :SyncListener)
          -> (handle :SyncHandle);
  # Starts keeping the client up to date from `cursor`, the last sequence number it has
  # applied (0 if none), for `scopes` and, always, the directory (spec 5.6). Dropping the
  # handle ends it.

  objects @1 () -> (objects :Objects);

  devices @2 () -> (devices :Devices);
  # The user's devices; Owners and Admins reach everyone's (spec 2.3).

  admin   @3 () -> (admin :Admin);
  # Admin tasks (spec 10.1). Each call checks that the user is an Owner or Admin.

  files   @4 () -> (files :Files);
  # Uploads and downloads (spec 5.9).

  presence @5 (listener :PresenceListener) -> (presence :Presence);
  # Brings this session online until the connection ends or `presence` is dropped, and
  # delivers the presence of watched containers to `listener` (spec 5.8, decision 0032). The
  # app calls it once per connection; scripts do not, so they never show their user online.

  notifications @6 () -> (notifications :Notifications);
  # The user's notifications (spec 8.6, 5.10, decision 0033).

  search @7 (request :SearchRequest) -> (hits :List(SearchHit), next :UInt32, more :Bool);
  # A page of what matches `request` that the user can view now (spec 4.15, decision 0035).
  # When `more` is set, pass `next` as the request's `after` for the next page.

  apps @8 () -> (apps :Apps);
  # Actions of the apps the server runs, such as Chat (spec 7.3, decision 0053).

  previews @9 () -> (previews :Previews);
  # Link previews (spec 8.1, decision 0055).
}

# ---------------------------------------------------------------------------------------------
# Apps

interface Apps {
  act @0 (id :Data, app :Text, name :Text, target :Data, input :Text) -> (result :ActionResult);
  # Asks `app` (such as `coldline.chat`) to do `name` for the user, about `target` (empty for
  # none), with `input` as JSON. `id` is a UUIDv7 the client chose: sent again within seven
  # days, the action does not run again and the same result comes back, so an action may be
  # queued and resent like a mutation (decision 0053).
}

# Link previews

interface Previews {
  external @0 (url :Text) -> (preview :LinkPreview);
  # The preview of an external page, fetched by the server so that the user's address never
  # reaches the site (spec 8.1, decision 0055). `url` is an http or https address of at most
  # 2,048 bytes; one that is not, fails the call. A fetched preview is kept for the org's
  # members for a day, and an address with nothing to show for an hour.

  mailImage @1 (item :Data, url :Text) -> (image :Data, mediaType :Text);
  # A remote image in mail from outside, fetched by the server when the reader asks, so that
  # the sender never learns the reader's address (spec 6.8, decision 0098). `item` is a mail
  # item the user can view, and `url` one of its `remote_images`; anything else fails the
  # call. The image comes back untouched, with `mediaType` image/png, image/jpeg, image/gif
  # or image/webp, read from its bytes; both are empty when there is nothing to show: it is
  # not https at every hop, is inside the network, is over 10 MiB, is not one of those, or
  # did not come in 30 seconds. Nothing is kept.
}

struct LinkPreview {
  union {
    found @0 :ExternalPreview;
    none  @1 :Void;             # nothing to show: not a page, no title, or not reachable
    off   @2 :Void;             # the org has turned external previews off (spec 10.2)
  }
}

struct ExternalPreview {
  url         @0 :Text;         # the page's address, after redirects
  siteName    @1 :Text;         # empty for none
  title       @2 :Text;
  description @3 :Text;         # empty for none
  image       @4 :Data;         # encoded again by the server; empty for none
  imageType   @5 :Text;         # image/png or image/jpeg
  imageWidth  @6 :UInt32;       # the original image's size, for its shape
  imageHeight @7 :UInt32;
}

struct ActionResult {
  union {
    done       @0 :Outcome;
    notFound   @1 :Void;            # the object does not exist, or the user cannot view it
    denied     @2 :Text;            # the verb or action the user lacks
    outOfScope @3 :Text;            # what the app's manifest does not allow
    invalid    @4 :List(Text);      # what is wrong
    conflict   @5 :Object;          # the object as it is now; unset if the user cannot view it
    refused    @6 :Text;            # why, in words
    failed     @7 :Void;            # the server could not complete it; send it again later
  }
}

struct Outcome {
  message @0 :Text;   # to show the user; empty for none
  open    @1 :Data;   # an object to open; empty for none
  refresh @2 :Bool;   # draw the view again
  data    @3 :Text;   # JSON for the app's own UI; empty for none
  seq     @4 :UInt64; # what the action wrote is at or below this sequence number (decision 0054)
}

struct SearchRequest {
  text           @0  :Text;         # words, all of which must match; the last may be the start of a word
  types          @1  :List(Text);   # only these types, if any
  within         @2  :Data;         # only below this object; empty for anywhere
  author         @3  :Data;         # only created by this person; empty for anyone
  modifiedFrom   @4  :Int64;        # microseconds since the Unix epoch, inclusive; 0 for no bound
  modifiedTo     @5  :Int64;        # exclusive; 0 for no bound
  hasAttachment  @6  :Bool;
  states         @7  :List(Text);   # only in these lifecycle states, if any
  includeTrashed @8  :Bool;
  titlesOnly     @9  :Bool;         # match titles only, as the quick switcher does
  order          @10 :Order;
  after          @11 :UInt32;       # 0, or a previous page's `next`
  limit          @12 :UInt32;       # 1 to 50

  enum Order {
    relevance @0;
    newest    @1;
  }
}

struct SearchHit {
  object  @0 :Object;          # as the user may see it now, without its body: get it with Objects.get
  title   @1 :Text;            # empty if it has none
  snippet @2 :List(Segment);   # where its text matched; empty if only its title did

  struct Segment {
    text        @0 :Text;
    highlighted @1 :Bool;
  }
}

interface Notifications {
  fetch @0 (id :Data) -> (notification :Annotation, object :Object, actorName :Text,
                          unread :UInt32);
  # One notification, by its annotation's id, with the object it is about, as the user may
  # see it now. For a device woken by a content-free push (spec 5.10). Fails as not found
  # unless the user holds it and can still view the object. `actorName` is the name of who
  # caused it, as the directory shows it, or empty if the directory does not show them;
  # `unread` is how many of the user's notifications are unread, for the badge. With them,
  # a phone's extension words the alert without syncing (decision 0144).
}

interface Presence {
  setActive @0 (active :Bool);
  # Whether the user is using this device, or it has been idle (spec 8.6). Starts active.

  watch     @1 (container :Data);
  # Starts delivering `container`'s presence. Needs `view`; only containers have presence.
  # At most 256 per session.

  unwatch   @2 (container :Data);

  typing    @3 (container :Data, typing :Bool) -> (taken :Bool);
  # The user is typing in a watched container, or has stopped. Needs `createChild` there.
  # One signal every 3 seconds is taken; one not renewed lapses after 6.

  cursor    @4 (document :Data, anchor :Data, head :Data) -> (taken :Bool);
  # Places the user's cursor in a watched document, as Yjs relative positions: the selection
  # from `anchor` to `head` (decision 0108). Empty `anchor` takes it away. One every 50 ms is
  # taken; the client sends its latest again after that.
}

interface PresenceListener {
  # Each delivery is the whole of a container's presence; a slow client skips to the latest.

  changed @0 (container :Data, online :List(PresenceEntry), typing :List(Data),
              cursors :List(DocCursor)) -> stream;
  # Everyone online who can view the container, and everyone typing in it. In a document, the
  # cursors of everyone else who has it open (decision 0108).

  ended   @1 (container :Data) -> stream;
  # The watch has ended: the user can no longer view the container, or it is gone.
}

struct PresenceEntry {
  user   @0 :Data;
  active @1 :Bool;
}

struct DocCursor {
  user   @0 :Data;
  anchor @1 :Data;   # Yjs relative positions (decision 0108)
  head   @2 :Data;
}

interface Devices {
  list   @0 (user :Data) -> (devices :List(DeviceInfo));
  # A user's devices, oldest first. Empty `user` means the caller.

  revoke @1 (device :Data);
  # Revokes a device: it can never sign in again, and its live sessions end (spec 5.3).

  offer  @2 () -> (code :Text, expiresAt :Int64);
  # A code with which the caller enrols another device of their own, offered by the device they
  # are signed in on (spec 5.3, decision 0136): no Owner or Admin is needed. It works once and
  # for ten minutes, withdraws their earlier unused code, and is withdrawn if this device is
  # revoked first. `expiresAt` is in microseconds since the epoch.

  registerPush @3 (token :Text, environment :Text);
  # Keeps the push token of the device signed in, as Apple's lower-case hex, for `environment`,
  # `production` or `development`, replacing any it had; an empty token forgets it (decision
  # 0144). A device registers only itself.
}

struct DeviceInfo {
  id         @0 :Data;
  user       @1 :Data;
  name       @2 :Text;
  platform   @3 :Text;
  keyKind    @4 :Text;    # hardware or software
  state      @5 :Text;    # pending, active or revoked
  addedAt    @6 :Int64;
  lastSeenAt @7 :Int64;   # 0 if never
  revokedAt  @8 :Int64;   # 0 if not revoked
}

interface Admin {
  invite    @0 (name :Text) -> (user :Data, code :Text, expiresAt :Int64);
  # Adds a person and issues their enrolment code, valid 72 hours (spec 10.3). The code is
  # shown once and given to them outside Scribant.

  issueCode @1 (user :Data) -> (code :Text, expiresAt :Int64);
  # Issues a new code for an existing person, withdrawing any earlier unused one: for another
  # device, or to recover an account (spec 2.3).

  orgRoles @2 () -> (holders :List(OrgRoleHolder));
  # Everyone who holds an org role (spec 4.11). The directory names everyone else.

  setActive @3 (user :Data, active :Bool);
  # Disables a person, revoking every device of theirs, or enables them again; their devices
  # then enrol again (spec 10.3). Only an Owner disables an Owner, and the last active Owner
  # stays.

  assignOrgRole @4 (user :Data, role :Text);
  # Gives a person an org role: owner, admin or auditor. Only Owners do this (spec 4.11).

  removeOrgRole @5 (user :Data, role :Text);
  # Takes an org role away. The org keeps at least one active Owner.

  createGroup @6 (name :Text) -> (group :Data);

  groupMembers @7 (group :Data) -> (members :List(Data));
  # A group's direct members, people and groups.

  addToGroup @8 (group :Data, member :Data);
  # Adds a person or a group. Groups nest at most 8 levels, never inside themselves (spec 4.8).

  removeFromGroup @9 (group :Data, member :Data);

  parkedJobs @10 () -> (jobs :List(ParkedJob));
  # The org's background jobs that failed too often and stopped (spec 6.4, decision 0026).

  retryJob @11 (id :Data);
  # Runs a parked job again from its first attempt. Audited.

  addMailDomain @12 (name :Text) -> (domain :MailDomain);
  # Adds a mail domain, unique on the instance, with a new DKIM key sealed under the org key,
  # and returns the DNS records it needs (spec 6.8).

  mailDomains @13 () -> (domains :List(MailDomain));
  # The org's mail domains, by name, each with its records and what its last check found.

  checkMailDomain @14 (name :Text) -> (domain :MailDomain);
  # Asks DNS for a domain's records, records what was found, and returns it. The domain is
  # verified when every record works.

  removeMailDomain @15 (name :Text);
  # Removes a domain and its DKIM key. Refused while any address is on it.

  addMailAddress @16 (address :Text, target :AddressTarget) -> (added :MailAddress);
  # Gives a person or a mailbox an external address, local@domain, on one of the org's
  # domains. A person's own mailbox is made if they have none.

  mailAddresses @17 () -> (addresses :List(MailAddress));
  # The org's external addresses, by domain and local part.

  removeMailAddress @18 (address :Text);
  # Takes an external address away. Its mailbox stays.

  mobilePush @19 () -> (on :Bool);
  # Whether the org sends mobile push (spec 10.2).

  setMobilePush @20 (on :Bool);
  # Turns mobile push on or off for the org (spec 10.2, decision 0144). Off, no push is sent
  # for anyone in it; notifications still sync and alert in the apps.

  serverVersion @21 () -> (version :Text, waiting :Release, hasWaiting :Bool, readAt :Int64,
    canUpgrade :Bool, hasUpgrade :Bool, upgrade :UpgradeRun);
  # The server's version, and the newest release after it that its signed feed names, if the
  # feed has been read and has one (spec 6.9, decision 0189). `readAt` is when the feed was
  # last read, or 0 if it has not been: an instance may not read it at all. For Owners and
  # Admins. `canUpgrade` says that the helper that upgrades the server runs, so that an Owner
  # may ask for it with `upgradeServer`; `upgrade` is the newest one asked for, if there is one
  # (decision 0200).

  backups @22 () -> (status :BackupStatus);
  # The instance's own backups (spec 6.9, decision 0190): when they are taken, where they go,
  # how long they are kept, the newest ones, and what the backup service last saw. For Owners
  # and Admins, on an instance whose backups its orgs set; refused on any other.

  setBackups @23 (settings :BackupSettings, secret :Text) -> ();
  # Sets them. `secret` is the bucket's secret access key, which the server keeps sealed and
  # never sends back; empty keeps the one it has, which it does only while the bucket's
  # service and key id stay the same. Audited, without the secret.

  backUpNow @24 () -> ();
  # Asks the backup service for a backup now. `backups` says when it began and how it ended.

  people @25 () -> (people :List(ConsolePerson));
  # Everyone in the org, by name, as the console's People lists them (spec 10.1): with their
  # roles, groups and devices, when they were last seen, and the code that still works for
  # them. The directory names people for everyone; this is for Owners and Admins.

  allDevices @26 () -> (devices :List(DeviceInfo));
  # Every device of the org, by its person and then oldest first, revoked ones too (spec 10.1).
  # For Owners and Admins. `Devices.list` answers for one person.

  withdrawCode @27 (user :Data) -> (withdrawn :Bool);
  # Withdraws a person's unused enrolment codes: an invitation sent to the wrong place, or a
  # recovery code no longer wanted (spec 10.3). Says whether there was one. Audited.

  spaces @28 () -> (spaces :List(ConsoleSpace));
  # Every space of the org, by name, as the console's Spaces lists them (spec 4.11, 10.1): what
  # is known about each, and nothing in it, also for a space the caller could not open. For
  # Owners and Admins. The directory names the spaces a person can see.

  health @29 () -> (jobs :List(JobBacklog), contents :UInt64, contentBytes :UInt64,
                    databaseBytes :UInt64, indexed :UInt64, indexHead :UInt64);
  # The org's health in numbers (spec 10.1): its jobs that are due or running, by kind, the
  # longest list first; the file content it keeps, content that files share counted once, and
  # the bytes of the whole database, every org of the instance together; and how far the search
  # index has got, as the last event it reflects beside the org's latest. For Owners and
  # Admins. `serverVersion`, `backups` and `parkedJobs` say the rest.

  policies @30 () -> (policies :Policies);
  # The org's policies (spec 10.2), with who last changed each. For Owners and Admins.

  approveDevice @32 (device :Data) -> ();
  # Approves a device that waits (spec 5.3, 10.2): it may then sign in. Audited. Turning one
  # down is `Devices.revoke`.

  setPolicy @31 (policy :PolicyValue) -> ();
  # Sets one policy, records who did, and audits it. Requiring approval, refusing software keys
  # and limiting devices bear on devices that enrol from now on. Turning link previews off
  # forgets those kept.

  appointManager @33 (space :Data, principal :Data) -> ();
  # Makes a person or group a Manager of a space (spec 4.11, 10.1), also one the caller cannot
  # open: then never themselves, nor a group they are in. Audited.

  dismissManager @34 (space :Data, principal :Data) -> ();
  # Takes the Manager role on a space from a person or group. Audited.

  archiveSpace @35 (space :Data, archived :Bool) -> ();
  # Archives a space, or brings it back (spec 10.1): archived, it and everything in it can be
  # read and not changed. Never the org's home. Audited.

  auditLog @36 (query :AuditQuery) -> (entries :List(AuditEntry));
  # The org's audit log, newest first, a page at a time (spec 6.12, 10.1). For Owners, Admins
  # and Auditors. The first page of an export is itself audited.

  auditChain @37 () -> (rows :UInt64, head :Data, brokenAt :UInt64);
  # Walks the org's audit chain: how many rows it has, the newest one's hash (empty if there
  # are none), and the first row that does not hold, 0 if all do. For Owners, Admins and
  # Auditors.

  requestEmergency @38 (object :Data, reason :Text, hours :UInt32) -> (request :EmergencyRequest);
  # Asks for emergency access to an object (spec 4.11): Viewer on it for `hours`, 24 if 0 and
  # 168 at most. It opens at once, or waits for a second Owner or Admin where the org asks
  # for one. Whoever manages the object and the others who run the org are told. Audited.

  decideEmergency @39 (request :Data, approve :Bool) -> (request :EmergencyRequest);
  # Approves or refuses a request that waits. Never by who asked. Audited.

  endEmergency @40 (request :Data) -> (request :EmergencyRequest);
  # Takes back a request that waits, or closes open access now. Audited.

  emergencyRequests @41 () -> (requests :List(EmergencyRequest));
  # The org's requests, newest first, with what became of each.

  offboard @42 (person :Data, successor :Data, handOver :Bool)
           -> (reowned :UInt64, claimsHanded :UInt64, claimsReleased :UInt64);
  # Offboards someone (spec 10.3): disables them and revokes their devices. With a successor,
  # who becomes the owner of what they owned in the org's spaces, but for what they said, and
  # takes up the mail they had claimed in role mailboxes where the successor reads them. With
  # `handOver`, the successor also reads their personal mailbox and views their My files.
  # `successor` is empty for none. Audited. Safe to do again.

  upgradeServer @43 (version :Text) -> ();
  # Asks the helper to upgrade the server to `version`, the one the asker read about (spec 6.9,
  # decision 0200). For Owners, while the helper runs and no upgrade is under way. Audited.
  # `serverVersion` says how it goes, and how it ended.

  sendMailFrom @44 (address :Text) -> (chosen :MailAddress);
  # Chooses an external address as the one its mailbox's mail goes out from (spec 8.3). Its
  # domain must be verified. Audited.

  renameOrg @45 (name :Text) -> ();
  # Changes the org's name, which everyone sees (spec 10.1), and that of its home's space with
  # it, unless that was named otherwise. For Owners. Audited.
}

struct EmergencyRequest {
  id          @0 :Data;
  object      @1 :Data;
  objectType  @2 :Text;
  spaceName   @3 :Text;    # the object's name if it is a space; empty otherwise
  requester   @4 :Data;
  reason      @5 :Text;
  hours       @6 :UInt32;
  state       @7 :Text;    # waiting, granted, refused, withdrawn or ended
  requestedAt @8 :Int64;
  decidedBy   @9 :Data;    # who approved, refused or ended it; empty if nobody has
  decidedAt   @10 :Int64;  # 0 if nobody has
  expiresAt   @11 :Int64;  # when access ends or ended; 0 if it never opened
}

struct AuditQuery {
  before @0 :UInt64;     # only rows before this one; 0 for the newest
  limit  @1 :UInt32;     # at most this many, never more than 1000; 0 for 100
  actor  @2 :Data;       # only what this person did; empty for anyone
  action @3 :Text;       # only this action; empty for any
  object @4 :Data;       # only what was done to this object; empty for any
  from   @5 :Int64;      # only rows at or after this time; 0 for none
  to     @6 :Int64;      # only rows before this time; 0 for none
  text   @7 :Text;       # only rows whose action or details hold this
  export @8 :Bool;       # the rows are taken out of the org: audited
}

struct AuditEntry {
  seq     @0 :UInt64;
  at      @1 :Int64;
  actor   @2 :Data;      # empty for what the server did itself
  action  @3 :Text;
  object  @4 :Data;      # empty if it was not done to an object
  details @5 :Text;      # JSON; never content
  hash    @6 :Data;
}

struct Policies {
  deviceApproval    @0 :Bool;    # a new device waits for an Owner or Admin to approve it
  softwareKeys      @1 :Bool;    # a device may keep its key in software, as the command line does
  maxDevices        @2 :UInt32;  # the most devices one person may have enrolled; 0 is no limit
  spaceCreation     @3 :Text;    # who may create spaces: members or admins
  externalMail      @4 :Text;    # who may send mail outside the org: members, admins or nobody
  externalPreviews  @5 :Bool;    # previews of links from outside the org
  mailReceipts      @6 :Bool;    # senders see when their mail inside the org was read
  emergencyApproval @7 :Bool;    # emergency access waits for a second Owner or Admin
  mobilePush        @8 :Bool;    # alerts reach iPhones and iPads through the relay
  changed           @9 :List(PolicyChanged);  # who last changed each policy that has been changed
  trashDays         @10 :UInt32; # how long the trash is kept before it is purged: 7, 30 or 90
  wipeDays          @11 :UInt32; # days away after which a device wipes itself: 30, 60, 90; 0 is never
  startedHidden     @12 :Bool;   # the console's Getting Started is hidden
}

struct PolicyChanged {
  policy @0 :Text;    # its name, as the audit log has it: device_approval, max_devices
  by     @1 :Data;
  at     @2 :Int64;
}

struct PolicyValue {
  union {
    deviceApproval    @0 :Bool;
    softwareKeys      @1 :Bool;
    maxDevices        @2 :UInt32;  # 0 is no limit
    spaceCreation     @3 :Text;
    externalMail      @4 :Text;
    externalPreviews  @5 :Bool;
    mailReceipts      @6 :Bool;
    emergencyApproval @7 :Bool;
    mobilePush        @8 :Bool;
    trashDays         @9 :UInt32;
    wipeDays          @10 :UInt32; # 0 is never
    startedHidden     @11 :Bool;
  }
}

struct ConsoleSpace {
  id          @0 :Data;
  name        @1 :Text;
  description @2 :Text;         # empty if none
  open        @3 :Bool;         # every member is in it; false is restricted
  home        @4 :Bool;         # the org's home, which is never trashed, moved or closed
  createdAt   @5 :Int64;
  managers    @6 :List(Data);   # the people and groups made Manager of it
  people      @7 :UInt32;       # how many people who may sign in it reaches
  items       @8 :UInt64;       # what is in it and not trashed
  bytes       @9 :UInt64;       # its files' content, every version kept, shared content once
  changedAt   @10 :Int64;       # when it, or anything in it, last changed
  archived    @11 :Bool;        # read-only, with everything in it, until it is brought back
}

struct JobBacklog {
  kind        @0 :Text;         # as the queue names it: send_mail, thumbnail
  waiting     @1 :UInt64;       # how many are due or running
  oldestDueAt @2 :Int64;        # when the one that has waited longest was due
}

struct ConsolePerson {
  id            @0 :Data;
  name          @1 :Text;
  active        @2 :Bool;         # false once disabled: they have left, and their work stays
  addedAt       @3 :Int64;
  roles         @4 :List(Text);   # owner, admin or auditor; none is a Member
  groups        @5 :List(Data);   # those they were put in; All Members, which holds everyone, is left out
  devices       @6 :UInt32;       # how many may sign in
  enrolled      @7 :Bool;         # whether a device of theirs ever enrolled; false is invited
  lastSeenAt    @8 :Int64;        # 0 if never
  codeIssuedAt  @9 :Int64;        # the code an Owner or Admin issued that still works; 0 if none
  codeExpiresAt @10 :Int64;       # 0 if none
}

struct BackupSettings {
  everyHours  @0 :UInt8;      # a backup every 1, 2, 3, 4, 6, 8, 12 or 24 hours; 0 is no schedule
  atHour      @1 :UInt8;      # the hour of the day the schedule counts from, in `timeZone`
  timeZone    @2 :Text;       # as America/Toronto
  keepDays    @3 :UInt16;     # older backups are removed, never the newest good one
  place       @4 :Text;       # "folder", the install's own, or "s3"
  bucket      @5 :Text;       # for "s3": the bucket, its region, its service's address if it
  region      @6 :Text;       # is not AWS, and the access key's id
  endpoint    @7 :Text;
  accessKeyId @8 :Text;
}

struct BackupRun {
  asked      @0 :Bool;        # by a person, not the schedule
  place      @1 :Text;        # "folder" or "s3"
  startedAt  @2 :Int64;
  finishedAt @3 :Int64;
  good       @4 :Bool;        # made, checked and found whole
  name       @5 :Text;        # empty if none was made
  bytes      @6 :UInt64;
  error      @7 :Text;        # why it failed; empty if it did not
}

struct BackupStatus {
  settings      @0 :BackupSettings;
  now           @1 :Int64;    # the server's clock, to tell how long ago the rest was
  askedAt       @2 :Int64;    # when a backup was asked for that has not begun; 0 if none
  serviceSeenAt @3 :Int64;    # when the backup service last looked; 0 if it never has
  runningSince  @4 :Int64;    # when the backup being taken began; 0 if none is
  hasKept       @5 :Bool;     # whether the place has been listed
  keptCount     @6 :UInt32;   # the complete backups it holds, and their bytes
  keptBytes     @7 :UInt64;
  keptAt        @8 :Int64;
  placeError    @9 :Text;     # why the place could not be listed or tidied; empty if it could
  hasLastGood   @10 :Bool;
  lastGood      @11 :BackupRun;
  hasLast       @12 :Bool;
  last          @13 :BackupRun;
}

struct UpgradeRun {
  askedBy    @0 :Data;         # empty if someone of another org on this server
  askedAt    @1 :Int64;
  from       @2 :Text;         # the version that ran
  version    @3 :Text;         # the version asked for
  startedAt  @4 :Int64;        # 0 until the helper begins
  step       @5 :Text;         # backup, fetch, start or back; empty until it begins
  backupAt   @6 :Int64;        # when the backup taken first was made; 0 if none was
  awayFrom   @7 :Int64;        # from when the server was away; 0 if it was not
  finishedAt @8 :Int64;        # 0 while it is under way
  outcome    @9 :Text;         # done, stopped, undone or stuck; empty while it is under way
  error      @10 :Text;        # why it failed; empty if it did not
}

struct Release {
  version   @0 :Text;         # as 1.4.0
  published @1 :Text;         # the day, as 2026-12-23
  summary   @2 :Text;
  changes   @3 :List(Text);   # what changed, a line each
  notes     @4 :Text;         # where its notes are in full; empty if nowhere
  apps      @5 :Text;         # the oldest Mac and iPhone apps that work with it; empty if any do
}

struct MailDomain {
  id         @0 :Data;
  name       @1 :Text;
  createdAt  @2 :Int64;
  checkedAt  @3 :Int64;   # 0 if never checked
  verifiedAt @4 :Int64;   # 0 unless the last check found every record working
  records    @5 :List(DnsRecord);
}

struct DnsRecord {
  kind       @0 :Text;         # mx, spf, dkim or dmarc
  name       @1 :Text;         # where it is published, without a final dot
  recordType @2 :Text;         # MX or TXT
  value      @3 :Text;         # what to publish
  status     @4 :Text;         # from the last check: unchecked, ok, warning, missing, wrong or failed
  found      @5 :List(Text);   # what the last check found there
  note       @6 :Text;         # why, when it is not simply ok
}

struct AddressTarget {
  union {
    user    @0 :Data;   # a person, whose own mailbox it reaches
    mailbox @1 :Data;   # a mailbox, such as a role mailbox
  }
}

struct MailAddress {
  address     @0 :Text;   # local@domain
  mailbox     @1 :Data;
  user        @2 :Data;   # for a personal mailbox, its user; empty otherwise
  roleAddress @3 :Text;   # for a role mailbox, its internal address without the @; empty otherwise
  createdAt   @4 :Int64;
  verified    @5 :Bool;   # its domain is verified, so mail can go out from it
  sends       @6 :Bool;   # its mailbox's mail goes out from it
}

struct OrgRoleHolder {
  user @0 :Data;
  role @1 :Text;   # owner, admin or auditor
}

struct ParkedJob {
  id        @0 :Data;
  kind      @1 :Text;
  attempts  @2 :UInt32;
  lastError @3 :Text;    # empty if none was recorded
  createdAt @4 :Int64;
}

struct Scope {
  union {
    container @0 :Data;   # a container and everything below it, live or in the trash
    object    @1 :Data;   # one object
    own       @2 :Void;   # each object the user holds an annotation on, wherever it is
                          # (decision 0184)
  }
}

interface SyncHandle {
  addScope    @0 (scope :Scope);
  removeScope @1 (scope :Scope);
}

interface SyncListener {
  # Deliveries arrive in order. Every stream method applies backpressure (spec 5.5).

  directory     @0 (seq :UInt64, directory :Directory) -> stream;
  # Replace the directory with this one, as it was at `seq`.

  resync        @1 (scope :Scope, seq :UInt64, objects :List(Object), more :Bool,
                    annotations :List(Annotation), total :UInt32) -> stream;
  # Replace what is held for `scope` with the scope as it was at `seq`. A large snapshot comes
  # in several parts; all but the last have `more` set. `annotations` are those on this part's
  # objects, or an earlier part's, that the user may see (decision 0028). Each object comes
  # after those it is in, and among objects as deep, the newest first; `total` is how many
  # objects the whole snapshot holds, the same in every part, or 0 from a server that does
  # not say (decision 0172).

  events        @2 (events :List(Event), upTo :UInt64) -> stream;
  # Events the user may see, and the sequence number the client has now seen everything up
  # to, even when every event was left out.

  accessChanged @3 (seq :UInt64, gained :List(Data), lost :List(Data)) -> stream;
  # Fetch `gained`; delete `lost` at once, with cached bodies and files (spec 5.6).

  caughtUp      @4 (seq :UInt64);
  # Catch-up is done; what follows is live.

  ended         @5 (reason :Text);
  # The subscription has ended; sync again from the cursor.

  deviceRevoked @6 ();
  # This device has been revoked: wipe this account's local data and key (spec 5.3). The
  # connection then closes.

  held          @7 (roots :List(Data)) -> (objects :List(HeldObject));
  # The objects the client holds at or below `roots`, each with its ancestors as it holds
  # them. Asked before the events after the cursor when access may have changed since only
  # there; a client that cannot answer is sent a snapshot instead (decision 0183).
}

struct HeldObject {
  id   @0 :Data;
  path @1 :List(Data);
  # Its ancestors, the org root first.
}

struct Event {
  seq        @0 :UInt64;
  kind       @1 :Text;
  actor      @2 :Data;
  object     @3 :Object;
  # Unset for an event about an annotation: the object did not change.
  annotation @4 :AnnotationChange;
  # Set for an event about an annotation on an object the client holds (decision 0028).
}

struct Annotation {
  # A small record attached to an object (spec 8.1, decision 0028). Apply by id and version.
  id      @0 :Data;
  object  @1 :Data;
  kind    @2 :Text;
  holder  @3 :Data;    # empty for a kind with one per object
  key     @4 :Text;
  shared  @5 :Bool;
  value   @6 :Text;    # JSON, valid against the kind
  version @7 :UInt64;
  setAt   @8 :Int64;
  setBy   @9 :Data;
}

struct AnnotationChange {
  union {
    set     @0 :Annotation;
    cleared @1 :Data;   # the annotation's id: delete it
  }
}

struct Object {
  id              @0  :Data;
  type            @1  :Text;
  typeVersion     @2  :UInt32;
  parent          @3  :Data;
  path            @4  :List(Data);
  version         @5  :UInt64;
  createdAt       @6  :Int64;
  createdBy       @7  :Data;
  modifiedAt      @8  :Int64;
  modifiedBy      @9  :Data;
  owner           @10 :Data;
  inherits        @11 :Bool;
  inheritsCapped  @20 :Bool;   # what it inherits is capped at Commenter (decision 0052)
  retentionClass  @12 :Text;
  classification  @13 :Text;
  state           @14 :State;
  trash           @15 :Trash;
  lifecycleState  @16 :Text;
  legalHold       @17 :Bool;
  body            @18 :Text;
  bodyOmitted     @19 :Bool;
  # Set when the body is too large to send inline; `body` is then empty and the client reads
  # it with Objects.readBody (spec 5.6: "changed to version n").

  enum State {
    live    @0;
    trashed @1;
    purged  @2;
  }

  struct Trash {
    at   @0 :Int64;   # 0 when not trashed
    by   @1 :Data;
    root @2 :Data;
  }
}

struct Directory {
  orgId      @0 :Data;
  orgName    @1 :Text;
  people     @2 :List(Person);
  groups     @3 :List(Group);
  myGroups   @4 :List(Data);
  myOrgRoles @5 :List(Text);   # owner, admin or auditor
  navigation @6 :List(NavEntry);
  homeSpace   @7 :Data;        # the org's home space and #home channel; empty until made
  homeChannel @8 :Data;        # (decision 0061)
  wipeDays    @9 :UInt32;      # days without connecting after which a device wipes what it
                               # holds of the org (spec 5.11); 0 is never
  endsAt      @10 :Int64;      # when this server ends, and every device wipes what it holds of
                               # the org: a demo (decision 0198); 0 is never
  address     @11 :Text;       # the org's main host name, with no port: a device that uses
                               # another moves to it (decision 0199); empty says nothing

  struct Person {
    id     @0 :Data;
    name   @1 :Text;
    active @2 :Bool;
  }

  struct Group {
    id       @0 :Data;
    name     @1 :Text;
    everyone @2 :Bool;   # All Members, which holds everyone in the org (decision 0061)
    mailbox  @3 :Mailbox; # set when it is a mailbox's audience: an address (decision 0065)
  }

  # The mailbox a group is the audience of. Group lists leave such groups out.
  struct Mailbox {
    id      @0 :Data;    # the mailbox object; empty when the group is not an audience
    user    @1 :Data;    # a personal mailbox's user; empty for a role mailbox
    address @2 :Text;    # a role mailbox's address, without the "@"
    name    @3 :Text;    # a role mailbox's display name
    group   @4 :Data;    # a role mailbox's linked group; empty for a personal mailbox
    delegates @5 :List(Data); # the reader's own mailbox's delegates; empty for any other
                              # (decision 0069)
    ticketKey @6 :Text;  # a support mailbox's ticket key, such as SUPPORT; empty while
                         # support is off (decision 0103)
  }

  struct NavEntry {
    id        @0 :Data;
    parent    @1 :Data;
    type      @2 :Text;
    name      @3 :Text;
    version   @4 :UInt64;
    kind      @5 :Text;   # its `kind` field, such as a channel's; empty if none (decision 0184)
    lifecycle @6 :Text;   # its lifecycle state, such as `archived`; empty if none
  }
}

# ---------------------------------------------------------------------------------------------
# Objects

interface Objects {
  get      @0 (id :Data) -> (object :Object);
  list     @1 (parent :Data, includeTrashed :Bool, after :Data, older :Bool, before :Data,
               deep :Bool, withAnnotations :Bool)
           -> (objects :List(Object), more :Bool, annotations :List(Annotation));
  # The children of `parent` the user can view, oldest first, a page at a time: pass the last
  # id of one page as `after` to get the next. With `older` set, it reads back instead: the
  # page just older than `before`, or the newest page if `before` is empty, still oldest first,
  # and `more` says whether older ones remain (decision 0054). With `deep`, the page is
  # smaller, and everything below each child that the user can view follows the children, so
  # that messages come with their replies; the next cursor is still the page's last or first
  # child of `parent`. With `withAnnotations`, the annotations the user may see on all of them
  # come too.
  mutate   @2 (batch :List(Mutation)) -> (results :List(MutationResult));
  history  @3 (id :Data) -> (versions :List(Version));
  readBody @4 (id :Data, version :UInt64, offset :UInt64) -> (chunk :Data, total :UInt64);
  # Part of a large body, as JSON bytes, from `offset`. Fails if the object is no longer at
  # `version`.
  grants   @5 (id :Data) -> (grants :List(GrantRecord));
  # The grants made on the object itself, oldest first; inherited ones are on its ancestors.
  # Needs `view` on it (decision 0018).
  annotations @6 (id :Data) -> (annotations :List(Annotation));
  # The annotations on the object the user may see: shared ones, and their own private ones.
  # For objects gained after an access change (decision 0028).
  verbs    @7 (id :Data) -> (verbs :List(Text));
  # The user's verbs on the object, by name: core verbs such as `edit` and the type's own
  # (spec 4.9). Needs `view` on it. So that a screen offers only what the user may do; every
  # change is still checked when it is made (decision 0059).
  contacts @8 (ids :List(Data)) -> (contacts :List(Contact));
  # Of the external contacts `ids` names, those the user may read: each one they found by its
  # address, or that is named on an object they can view (spec 4.8). Any other id is left out,
  # as if it did not exist. At most 1,500 at once. So that mail can name its senders and
  # recipients from outside (decision 0100).
  openDoc  @9 (id :Data, stateVector :Data, listener :DocListener)
           -> (session :DocSession, stateVector :Data, editable :Bool, commentable :Bool);
  # Opens a collaborative document's live session (spec 5.8, decision 0107). Needs `view`.
  # `stateVector` is the Yjs v1 state vector of what the client holds, empty for nothing. The
  # listener is sent what the client lacks, then every update anyone else makes while the
  # session is open. The result is the server's state vector, which the client answers with
  # an update of what the server lacks, and whether the user may send updates: they hold
  # `edit` and the document is live. `commentable` says someone who may not edit may still
  # send updates that only add comment marks and suggest words of their own (decision 0108).
  # Dropping the session ends it.
  access   @10 (id :Data) -> (grants :List(AccessGrant));
  # Everyone with access to the object through a grant, for the sharing dialog (spec 4.10,
  # decision 0109): the grants on each container it inherits from, outermost first, up to the
  # first that does not inherit, then its own. Each grant's `object` says where it comes from.
  # The owner holds everything besides. Hidden grants are shown as `grants` shows them, and
  # lapsed ones are left out. Needs `view`.
  shared   @11 (types :List(Text), after :Data) -> (objects :List(Object), more :Bool);
  # Docs' Shared with me (decision 0184): the live objects of `types` the user can view whose
  # container they cannot, by id, 100 at a time: pass the last id of one page as `after` to
  # get the next. Empty for no types.
}

struct AccessGrant {
  grant  @0 :GrantRecord;
  capped @1 :Bool;   # held to `view` and `comment` by a container capping what it inherits
}

interface DocSession {
  update @0 (part :Data, more :Bool);
  # Part of a Yjs v1 update the user made, in order. An update over 512 KiB goes in parts,
  # all but the last with `more` set, and the last part's call returns once the whole update
  # is stored. Needs `edit` on a live document, checked for every update; at most 8 MiB.
  # Someone with `comment` but not `edit` may send only comment marks and suggestions of
  # their own, which the server checks (decision 0108).
}

interface DocListener {
  updated @0 (part :Data, more :Bool) -> stream;
  # Part of a Yjs v1 update to apply, in order, as `DocSession.update` sends them.

  ended   @1 () -> stream;
  # The session has ended: the user can no longer view the document, or it is gone.
}

struct Contact {
  # Someone outside the org that mail is addressed to or comes from (spec 4.8).
  id      @0 :Data;
  address @1 :Text;
  name    @2 :Text;   # empty if it was given none
}

struct GrantRecord {
  id        @0 :Data;
  object    @1 :Data;
  principal @2 :Data;
  role      @3 :Text;
  grantedBy @4 :Data;
  grantedAt @5 :Int64;   # microseconds since the Unix epoch
  expiresAt @6 :Int64;   # 0 for never
  reason    @7 :Text;
  field     @8 :Text;    # for an implicit grant, the field it comes from; empty otherwise (decision 0030)
  via       @9 :Data;    # for a grant from an attachment, the object attached to; empty otherwise (decision 0031)
}

struct Version {
  version @0 :UInt64;
  change  @1 :Text;
  changes @2 :Text;   # JSON
  at      @3 :Int64;  # when it was made (decision 0104)
  by      @4 :Data;   # who made it
}

struct Mutation {
  id @0 :Data;   # a UUIDv7 chosen by the client
  union {
    create        @1 :Create;
    update        @2 :Update;
    move          @3 :Move;
    trash         @4 :Based;
    restore       @5 :Based;
    transition    @6 :Transition;
    grant         @7 :Grant;
    revoke        @8 :Data;   # the grant id
    setInherits   @9 :SetInherits;
    transferOwner @10 :TransferOwner;
    annotate      @11 :Annotate;
    clearAnnotation @12 :ClearAnnotation;
  }

  struct Create {
    id             @0 :Data;   # a UUIDv7 chosen by the client
    type           @1 :Text;
    parent         @2 :Data;
    body           @3 :Text;
    owner          @4 :Data;
    inherits       @5 :Bool = true;
    classification @6 :Text;
    retentionClass @7 :Text;
  }

  struct Based {
    object @0 :Data;
    base   @1 :UInt64;
  }

  struct Update {
    object @0 :Data;
    base   @1 :UInt64;
    patch  @2 :Text;   # a JSON object; a null value removes the field
  }

  struct Move {
    object @0 :Data;
    base   @1 :UInt64;
    parent @2 :Data;
  }

  struct Transition {
    object @0 :Data;
    base   @1 :UInt64;
    to     @2 :Text;
  }

  struct Grant {
    object    @0 :Data;
    principal @1 :Data;
    role      @2 :Text;
    expiresAt @3 :Int64;   # 0 for never
    reason    @4 :Text;
  }

  struct SetInherits {
    object        @0 :Data;
    base          @1 :UInt64;
    inherits      @2 :Bool;
    copyInherited @3 :Bool;
    capped        @4 :Bool;   # cap what it inherits at Commenter; needs inherits (decision 0052)
  }

  struct TransferOwner {
    object @0 :Data;
    base   @1 :UInt64;
    owner  @2 :Data;
  }

  struct Annotate {
    # Sets the user's annotation, or the object's for a kind with one per object. No base
    # version: the last one set wins (decision 0028).
    object @0 :Data;
    kind   @1 :Text;
    key    @2 :Text;
    value  @3 :Text;   # JSON
  }

  struct ClearAnnotation {
    object @0 :Data;
    kind   @1 :Text;
    key    @2 :Text;
    holder @3 :Data;   # empty for the user's own, or the object's
  }
}

struct MutationResult {
  union {
    committed  @0 :Committed;
    conflict   @1 :Conflict;
    denied     @2 :Text;          # the verb
    notFound   @3 :Void;
    invalid    @4 :List(Text);    # what is wrong
    notApplied @5 :Data;          # the refused mutation that blocked it
  }

  struct Committed {
    object  @0 :Data;
    version @1 :UInt64;
    seq     @2 :UInt64;   # 0 if it changed nothing
    grant   @3 :Data;     # the new grant, for a grant
    annotation        @4 :Data;     # the annotation set or cleared, if any
    annotationVersion @5 :UInt64;   # its version once set; 0 when cleared
  }

  struct Conflict {
    object  @0 :Data;
    current @1 :Object;   # unset if the user cannot view it
  }
}

# ---------------------------------------------------------------------------------------------
# Files

interface Files {
  # File content travels over HTTPS, not this connection (spec 5.9, decision 0031): these
  # calls issue tickets, and the client sends and fetches the bytes at the paths they name, on
  # the same host. A ticket is a secret: it is shown once, and the server keeps only its hash.

  beginUpload  @0 (parent :Data, file :Data, name :Text, mediaType :Text, size :UInt64,
                   sha256 :Data, newFile :Data)
               -> (upload :Upload, ticket :Text);
  # Begins an upload of `size` bytes whose SHA-256 is `sha256`: a new file in `parent`, or, if
  # `file` is set instead, a new version of that file. Each part `n` is sent with
  # `PUT /files/upload/<ticket>/<n>`, every part `partSize` bytes but the last. Sending a part
  # again replaces it. The ticket lasts until `expiresAt`, while the device and user are active.
  # With `newFile`, the id the client chose for the new file, which it is made with, so that a
  # message can name it before it arrives (decision 0076): a v7 id that no object has and no
  # other upload claims.

  upload       @1 (id :Data) -> (upload :Upload);
  # One of the user's uploads, with the parts that have arrived, to resume it.

  finishUpload @2 (id :Data) -> (file :Object, deduplicated :Bool);
  # Checks the content against its size and SHA-256 and makes the file or its new version.
  # Content that does not match ends the upload.

  cancelUpload @3 (id :Data);

  download     @4 (file :Data, version :UInt32, thumbnail :Bool, preview :Bool)
               -> (ticket :Text, content :Content, expiresAt :Int64);
  # A ticket for `GET /files/download/<ticket>`, which answers ranges. `version` 0 means the
  # current one. The ticket is bound to this session, lasts five minutes at most, and each use
  # checks again that the user can view the file. `thumbnail` asks for the version's thumbnail
  # and `preview` for its preview, a PDF of an Office file (decision 0110); asking for both is
  # refused.

  attachments  @5 () -> (container :Object);
  # The org's Attachments container, made now if the org has none (decision 0076): where files
  # to attach to messages and mail are uploaded. Any active member may ask.

  myFiles      @6 () -> (container :Object);
  # The user's My files, made now if they have none (spec 8.4, decision 0109): theirs alone
  # until they share what is in it.

  versions     @7 (file :Data) -> (versions :List(FileVersion));
  # The file's versions, newest first. Needs `view`.

  restore      @8 (file :Data, version :UInt32) -> (file :Object);
  # Makes an earlier version current again, as a new version with its content; the file keeps
  # its name. Needs `edit`, and nobody else holding the file checked out.

  checkOut     @9 (file :Data) -> (file :Object);
  # Checks the file out to the user, so only they add versions until it is checked in. Needs
  # `edit`, and nobody else holding it.

  checkIn      @10 (file :Data) -> (file :Object);
  # Checks the file in: its holder may, and so may anyone who may manage it.

  templates    @11 (space :Data) -> (container :Object);
  # The space's templates, made now if it has none (spec 8.4, decision 0111): the documents
  # offered under New from template. Needs `view` on the space; adding to it needs `edit`.

  exportPdf    @12 (document :Data, sink :ByteSink) -> (size :UInt64);
  # The document as a PDF, made by the preview converter from it as a Word file (decision
  # 0111), sent to `sink` in parts of at most 512 KiB, in order; the call returns once all are
  # sent, with the PDF's size. Needs `view`; an image is shown only if the user may view its
  # file. Refused if the server has no converter.
}

interface ByteSink {
  part @0 (bytes :Data) -> stream;
  # The next part of what is sent.
}

struct FileVersion {
  version      @0 :UInt32;
  name         @1 :Text;
  mediaType    @2 :Text;
  size         @3 :UInt64;
  sha256       @4 :Data;
  by           @5 :Data;     # who made it, by uploading or restoring
  at           @6 :Int64;    # microseconds since the Unix epoch
  restoredFrom @7 :UInt32;   # the version it restored; 0 if it was uploaded
  thumbnail    @8 :Bool;
}

struct Upload {
  id        @0 :Data;
  name      @1 :Text;
  mediaType @2 :Text;
  size      @3 :UInt64;
  sha256    @4 :Data;
  partSize  @5 :UInt64;
  parts     @6 :List(UInt32);   # the parts that have arrived, in order
  expiresAt @7 :Int64;
  parent    @8 :Data;           # for a new file
  file      @9 :Data;           # for a new version
  newFile   @10 :Data;          # the id chosen for a new file, if one was
}

struct Content {
  file      @0 :Data;
  version   @1 :UInt32;
  name      @2 :Text;
  mediaType @3 :Text;   # of what is served: the thumbnail's own for a thumbnail
  size      @4 :UInt64;
  sha256    @5 :Data;     # of what is served, for the client to check
}
