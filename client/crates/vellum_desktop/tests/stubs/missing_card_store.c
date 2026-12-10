/* Stub library whose vellum_client_new returns NULL with the error the real library gives when
 * the seed folder has no card store. */
#define STUB_NEW_RETURNS_NULL 1
#define STUB_START_ERROR \
    "could not read card store /Applications/Vellum.app/Contents/Resources/seed/card-store.tsv: " \
    "No such file or directory (os error 2)"
#include "stub_common.h"
