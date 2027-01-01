# xmip-core-route-regex

Regex route technology: `<name>.regex(r"<pattern>")` applies a pattern, compiled once as xmip-core-path-regex's Pattern, to the text of whatever the name reads and gives the first capture, the whole match or a #name group. A technology of [xmip-core-route](https://github.com/xmip-io/xmip-core-route).

## Verification

Run `cargo test --locked -p xmip-core-route-regex` from the Xmip workspace.
