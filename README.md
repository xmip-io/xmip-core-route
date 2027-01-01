# xmip-core-route

Publication, subscription and dispatch — what BizTalk called the MessageBox.
A Message is published once; zero or more Subscriptions match it, matching is
a pure function over context rather than a query, and every match names a
destination. A Xmip Journey is created for each match: that is routing. It is
created with the context properties the Subscription declares,
`journey = { Region = "EU" }`, which a Work Process and a Correlation's key
read as `journey.Region`.

Routing creates no new Message. Zero matches means no Journey and the Message
goes to the Dead Message Queue; a re-publication is a new Publication, so a
Journey stays a line. Subscriptions are written in TOML (Tom's Obvious,
Minimal Language) in a Xmip Application (ADR-0064) and read by
`xmip-core-configure`; this crate reads no configuration, and a node routes
only what it received: Subscriptions shared across the cluster through Xmip
Storage are
[decided, not built](../../../../doc/architecture/estate-map.md#shared-subscriptions).
Decision logic is not routing (ADR-0043). A correlation set's keys — a
value the Xmip Message or its Xmip Stream has, at a Receive Location, a Receive Port, a Work Process
or a Send Port — are read through the same `Gathering` as a filter's names,
compiled with them as the node starts (`xmip-core-runtime`'s `sequence`;
ADR-0066, amendment 2026-10-22).

A Subscription's filter is one line of Xmip's expression language
(`xmip-core-expression`, a capability routing uses directly; ADR-0066,
amendment 2026-11-28), written as Rust writes it (ADR-0046, amendment
2026-12-31):

```toml
filter = 'message.MessageType == "Order" && !(message.Amount > 1000) && stream.http.header["x-channel"] == "web"'
```

It is compiled as the Application is read and decided from the compiled tree for every Xmip Message;
this crate never parses it. The literal's spelling is the kind a promoted
value is read as, and a value that is not there is *unknown* with its reason,
never a silent false: only a filter that is true matches, and a
Message nothing matched says why each declined.

The route technologies are `content`, `context`, `contract`, `header`,
`metadata`, `party` and `regex`, each reading the names it knows (ADR-0046).

**Compiled once, read per Message.** A `Gathering` is built once from the
Subscriptions and the route technologies loaded (`Gathering::of`): it takes
the names every filter uses, each once, and has each `Source` compile its
name into a `Reading` — a pattern, a path through the path engine, a context
key built. `Gathering::promote` then reads each compiled name from a Message
into the `Promoted` set routing decides over, with the first section's
content parsed at most once per form for all of them; nothing else of the
Message is read, and no context value no filter names is rendered. A name
that cannot be compiled — one no loaded technology reads, a name its
technology refuses — is kept as that refusal: `Gathering::refusals` says each
before any Message is read, and a node refuses to start while there is one
(ADR-0066 clause 1); a gathering used without asking refuses each Message at
arrival with the same reason (ADR-0046, amended 2026-09-27). The tests hold
it: a name compiles once and ten thousand Messages are read from it, each well under a
millisecond on a debug build.

**A large Message is never read whole.** A `Source` says whether its
reading holds the Message whole (`Source::holds_whole`): a path into the
content does, a header, a context key, metadata and a regular expression
over what a Message carries beside its content do not. A large Message —
over its node's ceiling, taken at a Location that takes large Messages — is
promoted by `Gathering::promote_large`, which reads every other name and
leaves each that would hold it whole unread, saying why in the `Promoted`
set, so a filter on it declines in those words and the Message is a Dead
Message where nothing else matches (ADR-0018, amendment 2026-12-03; open
problem 256).

A filter reads every value through one function, `routable`: a property the
Xmip Message does not hold and a `Null` are absent, so `.is_some()` fails and no
comparison matches, not even with empty text; bytes are refused (ADR-0046,
amended 2026-09-24).

`doc/architecture/runtime-model.md` section 9 and ADR-0013 govern it;
`architecture.toml` carries the maturity.

## Verification

The seven routing sources share this repository and keep separate Rust packages.
Run `cargo test --locked -p 'xmip-core-route*'` from the Xmip workspace
to test all eight packages. Select a single package by its full name.
The Xmip workspace workflow runs the group on main and on pull requests.
