# Working in `vellum_update`

This crate owns the update directory, its disk format, version selection and
verification, and the updater that downloads files and assembles versions. The
host and game library link separate copies, and the host builds without the
`updater` feature. They coordinate through files on disk, and every call or
value passed directly between them follows
[`vellum_client.h`](../vellum_client/include/vellum_client.h). Each side owns
its Rust types, allocations and statics. See
[Updates](../../../docs/vellum-3d.md#updates) for the disk and swap contracts.
