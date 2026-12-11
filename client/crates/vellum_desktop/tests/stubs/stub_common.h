/*
 * Shared implementation for the tiny C stub libraries that exercise the
 * desktop host's loader, version check, startup failure path and launch guard.
 * Each stub defines one of the STUB_* macros below before including this file.
 */
#ifndef VELLUM_STUB_COMMON_H
#define VELLUM_STUB_COMMON_H

#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>

#ifdef _WIN32
#define VELLUM_API __declspec(dllexport)
#else
#define VELLUM_API __attribute__((visibility("default")))
#endif

#include "vellum_client.h"

#ifndef STUB_INTERFACE_MAJOR
#define STUB_INTERFACE_MAJOR VELLUM_INTERFACE_MAJOR
#endif

#ifndef STUB_NEW_RETURNS_NULL
#define STUB_NEW_RETURNS_NULL 0
#endif

/* The commit `vellum_build_info` reports. */
#ifndef STUB_COMMIT
#define STUB_COMMIT "0000000000000000000000000000000000000000"
#endif

/* Export vellum_client_key_code, which is optional since interface minor 7. */
#ifndef STUB_KEY_CODE
#define STUB_KEY_CODE 0
#endif

/* The text `vellum_client_start_error` reports, or NULL for none. */
#ifndef STUB_START_ERROR
#define STUB_START_ERROR NULL
#endif

#ifndef STUB_ABORT_ON_FRAME
#define STUB_ABORT_ON_FRAME 0
#endif

struct VellumClient {
    int unused;
};

static struct VellumClient stub_client = {0};

VELLUM_API uint32_t vellum_interface_version(void) {
    return ((uint32_t)STUB_INTERFACE_MAJOR << 16) | VELLUM_INTERFACE_MINOR;
}

/* Records that the host reached the library's monitor, by creating a file beside the socket. */
VELLUM_API uint32_t vellum_crash_monitor(const char *socket) {
    char marker[4096];
    snprintf(marker, sizeof marker, "%s.served", socket);
    FILE *file = fopen(marker, "w");
    if (file == NULL) {
        return VELLUM_STATUS_FAILED;
    }
    fclose(file);
    return 0;
}

/* Passes a save whose text begins with "ok", and says why it fails any other. */
VELLUM_API uint32_t vellum_check_resume(const char *save, const char *version_dir) {
    (void)version_dir;
    char head[3] = {0};
    FILE *file = fopen(save, "r");
    if (file == NULL) {
        fprintf(stderr, "no save\n");
        return VELLUM_STATUS_FAILED;
    }
    size_t read = fread(head, 1, 2, file);
    fclose(file);
    if (read == 2 && head[0] == 'o' && head[1] == 'k') {
        return 0;
    }
    fprintf(stderr, "the stub's board differs\n");
    return VELLUM_STATUS_FAILED;
}

VELLUM_API const char *vellum_build_info(void) {
    return "{\"commit\":\"" STUB_COMMIT "\","
           "\"save_format\":1,\"table_format\":1,\"settings_version\":1}";
}

VELLUM_API uint32_t vellum_threads_running(void) {
    return 0;
}

VELLUM_API VellumClient *vellum_client_new(const VellumConfig *config) {
    (void)config;
    if (STUB_NEW_RETURNS_NULL) {
        return NULL;
    }
    return &stub_client;
}

VELLUM_API const char *vellum_client_start_error(void) {
    return STUB_START_ERROR;
}

VELLUM_API uint32_t vellum_client_status(VellumClient *app) {
    (void)app;
    return VELLUM_STATUS_OK;
}

VELLUM_API uint32_t vellum_client_surface(VellumClient *app, void *native_surface, uint32_t width,
                                          uint32_t height, float scale, VellumInsets safe_area) {
    (void)app;
    (void)native_surface;
    (void)width;
    (void)height;
    (void)scale;
    (void)safe_area;
    return VELLUM_STATUS_OK;
}

VELLUM_API uint32_t vellum_client_surface_window(VellumClient *app, uint32_t kind, void *handle,
                                                 void *handle2, uint32_t width, uint32_t height,
                                                 float scale, VellumInsets insets) {
    (void)app;
    (void)kind;
    (void)handle;
    (void)handle2;
    (void)width;
    (void)height;
    (void)scale;
    (void)insets;
    return VELLUM_STATUS_OK;
}

VELLUM_API uint32_t vellum_client_offscreen(VellumClient *app, uint32_t width, uint32_t height) {
    (void)app;
    (void)width;
    (void)height;
    return VELLUM_STATUS_OK;
}

VELLUM_API uint32_t vellum_client_surface_lost(VellumClient *app) {
    (void)app;
    return VELLUM_STATUS_OK;
}

VELLUM_API void vellum_client_pointer(VellumClient *app, VellumPointer event) {
    (void)app;
    (void)event;
}

VELLUM_API uint32_t vellum_client_pointer_wheel(VellumClient *app, VellumPointer event,
                                                uint32_t unit) {
    (void)app;
    (void)event;
    (void)unit;
    return VELLUM_STATUS_OK;
}

/* What the host sent through the key functions, for a test to read with vellum_stub_*. */
static uint32_t stub_key_calls = 0;
static uint32_t stub_key_code_calls = 0;
static uint32_t stub_last_usage = 0;
static uint32_t stub_last_phase = 0;

VELLUM_API void vellum_client_key(VellumClient *app, VellumKey event) {
    (void)app;
    (void)event;
    stub_key_calls++;
}

#if STUB_KEY_CODE
VELLUM_API uint32_t vellum_client_key_code(VellumClient *app, VellumKeyCode event) {
    (void)app;
    stub_key_code_calls++;
    stub_last_usage = event.usage;
    stub_last_phase = event.phase;
    return VELLUM_STATUS_OK;
}
#endif

VELLUM_API uint32_t vellum_stub_key_calls(void) { return stub_key_calls; }
VELLUM_API uint32_t vellum_stub_key_code_calls(void) { return stub_key_code_calls; }
VELLUM_API uint32_t vellum_stub_last_usage(void) { return stub_last_usage; }
VELLUM_API uint32_t vellum_stub_last_phase(void) { return stub_last_phase; }

VELLUM_API uint32_t vellum_client_text(VellumClient *app, const char *utf8) {
    (void)app;
    (void)utf8;
    return VELLUM_STATUS_OK;
}

VELLUM_API uint32_t vellum_client_text_insert(VellumClient *app, const char *utf8) {
    (void)app;
    (void)utf8;
    return VELLUM_STATUS_OK;
}

VELLUM_API uint32_t vellum_client_text_preedit(VellumClient *app, const char *utf8) {
    (void)app;
    (void)utf8;
    return VELLUM_STATUS_OK;
}

VELLUM_API uint32_t vellum_client_paste(VellumClient *app, const char *utf8) {
    (void)app;
    (void)utf8;
    return VELLUM_STATUS_OK;
}

VELLUM_API uint32_t vellum_client_lifecycle(VellumClient *app, uint32_t event) {
    (void)app;
    (void)event;
    return VELLUM_STATUS_OK;
}

VELLUM_API VellumWake vellum_client_frame(VellumClient *app, uint64_t now_nanoseconds) {
    VellumWake wake;
    (void)app;
    (void)now_nanoseconds;
    if (STUB_ABORT_ON_FRAME) {
#ifdef _WIN32
        _set_abort_behavior(0, _WRITE_ABORT_MSG | _CALL_REPORTFAULT);
#endif
        abort();
    }
    wake.kind = VELLUM_WAKE_NEVER;
    wake.at = 0;
    wake.hz = 60.0f;
    return wake;
}

VELLUM_API bool vellum_client_next_request(VellumClient *app, VellumRequest *out) {
    (void)app;
    (void)out;
    return false;
}

VELLUM_API uint32_t vellum_client_handoff(VellumClient *app, char *buffer, uint32_t capacity) {
    (void)app;
    (void)buffer;
    (void)capacity;
    return 0;
}

VELLUM_API void vellum_client_close(VellumClient *app) {
    (void)app;
}

VELLUM_API uint32_t vellum_client_language(VellumClient *app, const char *tag) {
    (void)app;
    (void)tag;
    return VELLUM_STATUS_OK;
}

#endif
