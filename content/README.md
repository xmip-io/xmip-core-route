# xmip-core-route-content

Content route technology: `message.<language>("<path>")` follows a path, compiled once through the xmip-core-path engine in whichever language it carries, into the first section's content, or `message.section[1]`'s, parsed once per Xmip Message, and reads the scalar it finds. A technology of [xmip-core-route](https://github.com/xmip-io/xmip-core-route).

`ContentSource::linked` is the source over every path language a build
links, each by a feature of this crate. There is one so far, `edi`: a
segment, element and component of a UN/EDIFACT (the United Nations' EDI
standard) or ASC X12 (the Accredited Standards Committee X12's) interchange,
EDI being electronic data interchange. It is the one place the list is made:
`xmip-service` hands it to the node it starts, and a reader that predicts a
node's routes, the System Tests', calls it too (ADR-0046, amendment
2026-11-11).

## Verification

Run `cargo test --locked -p xmip-core-route-content` from the Xmip workspace.
