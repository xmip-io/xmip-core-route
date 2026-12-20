# xmip-core-route-context

Context route technology: `context:<key>` reads a Message's typed context value as the text a filter compares, the same reading a bare `<key>` gets — a missing key and a null are absent, bytes are refused. A technology of [xmip-core-route](https://github.com/xmip-io/xmip-core-route).

## Verification

Run `cargo test --locked -p xmip-core-route-context` from the Xmip workspace.
