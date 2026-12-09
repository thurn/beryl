# Working in `vellum_desktop`

This crate owns the installed desktop app's window, platform input and requests,
frame scheduling, and library loading, swaps and crash recovery. Use
`vellum_update` for the shared disk format and verification. Keep every call and
value exchanged with the game library within the contract in
[`vellum_client.h`](../vellum_client/include/vellum_client.h). Each side owns
its Rust types, allocations and statics. The
[update flow](../../../docs/vellum-3d.md#updates) describes how the host and
library work together.
