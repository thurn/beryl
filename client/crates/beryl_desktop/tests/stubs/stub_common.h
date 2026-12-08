/*
 * Shared implementation for the four tiny C stub libraries that exercise the
 * desktop host's loader, version check, startup failure path and launch guard.
 * Each stub defines one of the STUB_* macros below before including this file.
 */
#ifndef BERYL_STUB_COMMON_H
#define BERYL_STUB_COMMON_H

#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>

#ifdef _WIN32
#define BERYL_API __declspec(dllexport)
#else
#define BERYL_API __attribute__((visibility("default")))
#endif

#include "beryl_client.h"

#ifndef STUB_INTERFACE_MAJOR
#define STUB_INTERFACE_MAJOR BERYL_INTERFACE_MAJOR
#endif

#ifndef STUB_NEW_RETURNS_NULL
#define STUB_NEW_RETURNS_NULL 0
#endif

#ifndef STUB_ABORT_ON_FRAME
#define STUB_ABORT_ON_FRAME 0
#endif

struct BerylClient {
    int unused;
};

static struct BerylClient stub_client = {0};

BERYL_API uint32_t beryl_interface_version(void) {
    return ((uint32_t)STUB_INTERFACE_MAJOR << 16) | BERYL_INTERFACE_MINOR;
}

/* Records that the host reached the library's monitor, by creating a file beside the socket. */
BERYL_API uint32_t beryl_crash_monitor(const char *socket) {
    char marker[4096];
    snprintf(marker, sizeof marker, "%s.served", socket);
    FILE *file = fopen(marker, "w");
    if (file == NULL) {
        return BERYL_STATUS_FAILED;
    }
    fclose(file);
    return 0;
}

BERYL_API const char *beryl_build_info(void) {
    return "{\"commit\":\"0000000000000000000000000000000000000000\","
           "\"save_format\":1,\"table_format\":1,\"settings_version\":1}";
}

BERYL_API uint32_t beryl_threads_running(void) {
    return 0;
}

BERYL_API BerylClient *beryl_client_new(const BerylConfig *config) {
    (void)config;
    if (STUB_NEW_RETURNS_NULL) {
        return NULL;
    }
    return &stub_client;
}

BERYL_API uint32_t beryl_client_status(BerylClient *app) {
    (void)app;
    return BERYL_STATUS_OK;
}

BERYL_API uint32_t beryl_client_surface(BerylClient *app, void *native_surface, uint32_t width,
                                          uint32_t height, float scale, BerylInsets safe_area) {
    (void)app;
    (void)native_surface;
    (void)width;
    (void)height;
    (void)scale;
    (void)safe_area;
    return BERYL_STATUS_OK;
}

BERYL_API uint32_t beryl_client_surface_window(BerylClient *app, uint32_t kind, void *handle,
                                                 void *handle2, uint32_t width, uint32_t height,
                                                 float scale, BerylInsets insets) {
    (void)app;
    (void)kind;
    (void)handle;
    (void)handle2;
    (void)width;
    (void)height;
    (void)scale;
    (void)insets;
    return BERYL_STATUS_OK;
}

BERYL_API uint32_t beryl_client_offscreen(BerylClient *app, uint32_t width, uint32_t height) {
    (void)app;
    (void)width;
    (void)height;
    return BERYL_STATUS_OK;
}

BERYL_API uint32_t beryl_client_surface_lost(BerylClient *app) {
    (void)app;
    return BERYL_STATUS_OK;
}

BERYL_API void beryl_client_pointer(BerylClient *app, BerylPointer event) {
    (void)app;
    (void)event;
}

BERYL_API uint32_t beryl_client_pointer_wheel(BerylClient *app, BerylPointer event,
                                                uint32_t unit) {
    (void)app;
    (void)event;
    (void)unit;
    return BERYL_STATUS_OK;
}

BERYL_API void beryl_client_key(BerylClient *app, BerylKey event) {
    (void)app;
    (void)event;
}

BERYL_API uint32_t beryl_client_text(BerylClient *app, const char *utf8) {
    (void)app;
    (void)utf8;
    return BERYL_STATUS_OK;
}

BERYL_API uint32_t beryl_client_text_insert(BerylClient *app, const char *utf8) {
    (void)app;
    (void)utf8;
    return BERYL_STATUS_OK;
}

BERYL_API uint32_t beryl_client_text_preedit(BerylClient *app, const char *utf8) {
    (void)app;
    (void)utf8;
    return BERYL_STATUS_OK;
}

BERYL_API uint32_t beryl_client_paste(BerylClient *app, const char *utf8) {
    (void)app;
    (void)utf8;
    return BERYL_STATUS_OK;
}

BERYL_API uint32_t beryl_client_lifecycle(BerylClient *app, uint32_t event) {
    (void)app;
    (void)event;
    return BERYL_STATUS_OK;
}

BERYL_API BerylWake beryl_client_frame(BerylClient *app, uint64_t now_nanoseconds) {
    BerylWake wake;
    (void)app;
    (void)now_nanoseconds;
    if (STUB_ABORT_ON_FRAME) {
#ifdef _WIN32
        _set_abort_behavior(0, _WRITE_ABORT_MSG | _CALL_REPORTFAULT);
#endif
        abort();
    }
    wake.kind = BERYL_WAKE_NEVER;
    wake.at = 0;
    wake.hz = 60.0f;
    return wake;
}

BERYL_API bool beryl_client_next_request(BerylClient *app, BerylRequest *out) {
    (void)app;
    (void)out;
    return false;
}

BERYL_API uint32_t beryl_client_handoff(BerylClient *app, char *buffer, uint32_t capacity) {
    (void)app;
    (void)buffer;
    (void)capacity;
    return 0;
}

BERYL_API void beryl_client_close(BerylClient *app) {
    (void)app;
}

BERYL_API uint32_t beryl_client_language(BerylClient *app, const char *tag) {
    (void)app;
    (void)tag;
    return BERYL_STATUS_OK;
}

#endif
