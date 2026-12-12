/*
 * The test of include/vellum_client.h, as a C program would use it: it calls every
 * function the header declares, with the header's own types and constants, and
 * checks what each returns. tests/all/ffi.rs runs it and reads the frame log the
 * app wrote to check which inputs arrived.
 */
#include <stddef.h>

#include "vellum_client.h"

/* A sixtieth of a second, in nanoseconds. */
#define TICK 16666667ull

/* Whether wake is one the header names, with a rate to ask for. */
static int valid_wake(VellumWake wake) {
    int kind = wake.kind == VELLUM_WAKE_NOW || wake.kind == VELLUM_WAKE_AT ||
               wake.kind == VELLUM_WAKE_NEVER;
    return kind && wake.hz > 0.0f;
}

/* Fields are assigned one by one: C89 compilers, MSVC's among them, warn of an
 * initializer that is not constant. */
static VellumPointer pointer(uint32_t id, uint32_t kind, uint32_t phase, float x) {
    VellumPointer event;
    event.id = id;
    event.kind = kind;
    event.phase = phase;
    event.x = x;
    event.y = 300.0f;
    event.button = VELLUM_BUTTON_PRIMARY;
    event.wheel_x = 0.0f;
    event.wheel_y = 0.0f;
    event.modifiers = 0;
    return event;
}

/* The mouse's wheel, turned by wheel_y in whatever unit it is sent with. */
static VellumPointer wheel(float wheel_y) {
    VellumPointer event = pointer(0, VELLUM_POINTER_MOUSE, VELLUM_PHASE_WHEEL, 400.0f);
    event.button = VELLUM_BUTTON_NONE;
    event.wheel_y = wheel_y;
    return event;
}

static VellumKey key(uint32_t code, uint32_t phase) {
    VellumKey event;
    event.code = code;
    event.phase = phase;
    event.modifiers = 0;
    return event;
}

/* A whole config for a phone replaying the recording verbs-zones from data_dir. The config
 * starts zeroed, so a field this function does not name (the host's commit, interface and
 * launch times, as a host of an older minor leaves them) reads as unset rather than as whatever
 * the stack held: a stray host_commit pointer made the app fault in strlen. */
static VellumConfig config_for(const char *data_dir) {
    VellumConfig config = {0};
    config.size = sizeof(VellumConfig);
    config.fixture = "verbs-zones";
    config.data_dir = data_dir;
    config.stand_in = NULL;
    config.stand_in_deck = NULL;
    config.stand_in_opponent = NULL;
    config.stand_in_seed = 0;
    config.display_hz = 120.0f;
    config.wake = NULL;
    config.context = NULL;
    config.mode = VELLUM_MODE_MOBILE;
    config.version_dir = NULL;
    config.handoff = NULL;
    config.handoff_len = 0;
    config.wake_generation = 0;
    config.channel = NULL;
    return config;
}

/* Returns 0 when the version, build facts and starting checks return what the header
 * says, else the number of the first check that failed. A config whose size ends
 * before mode, as a host built before mode existed would fill it, starts the app in
 * short_dir even though the bytes after it name no mode. */
static int test_start(const char *short_dir) {
    VellumConfig config = config_for(short_dir);
    VellumClient *app;
    char handoff[16];
    if (vellum_interface_version() !=
        (((uint32_t)VELLUM_INTERFACE_MAJOR << 16) | VELLUM_INTERFACE_MINOR)) {
        return 20;
    }
    if (vellum_build_info() == NULL || vellum_build_info()[0] != '{') {
        return 21;
    }
    if (vellum_threads_running() > 1000) {
        return 22;
    }
    if (vellum_client_new(NULL) != NULL) {
        return 23;
    }
    config.mode = 99;
    if (vellum_client_new(&config) != NULL) {
        return 24; /* the whole config is read, so its mode names nothing */
    }
    config.size = (uint32_t)offsetof(VellumConfig, mode);
    app = vellum_client_new(&config);
    if (app == NULL) {
        return 25; /* a short config leaves mode unread */
    }
    handoff[0] = '\0';
    if (vellum_client_status(app) != VELLUM_STATUS_OK ||
        vellum_client_handoff(app, NULL, 0) <= sizeof handoff ||
        vellum_client_handoff(app, handoff, sizeof handoff) <= sizeof handoff ||
        handoff[0] != '\0') {
        return 26; /* the handoff is a JSON object too long for the buffer, so none is written */
    }
    vellum_client_close(app);
    return 0;
}

/* Returns 0 when every call returned what the header says, else the number of the
 * first check that failed. */
int vellum_client_header_test(const char *data_dir, const char *short_dir) {
    VellumConfig config = config_for(data_dir);
    VellumRequest request;
    VellumClient *app;
    VellumInsets insets;
    int requests = 0;
    int started = test_start(short_dir);
    if (started != 0) {
        return started;
    }
    app = vellum_client_new(&config);
    if (app == NULL) {
        return 1;
    }
    if (vellum_client_next_request(app, &request)) {
        return 2; /* no surface yet, so nothing to ask */
    }
    if (vellum_client_reduce_motion(app, false) != VELLUM_STATUS_OK) {
        return 27; /* the preference may be passed before the first surface */
    }
    if (vellum_client_language(app, "fr-CA") != VELLUM_STATUS_OK ||
        vellum_client_language(app, NULL) != VELLUM_STATUS_OK) {
        return 17; /* language may be passed before the first surface */
    }
    insets.top = 0.0f;
    insets.right = 0.0f;
    insets.bottom = 0.0f;
    insets.left = 0.0f;
    if (vellum_client_surface(app, NULL, 800, 600, 1.0f, insets) != VELLUM_STATUS_FAILED) {
        return 8;
    }
    if (vellum_client_surface_window(app, VELLUM_WINDOW_APPKIT_VIEW, NULL, NULL, 800, 600,
                                    1.0f, insets) != VELLUM_STATUS_FAILED) {
        return 9; /* a NULL layer is no window */
    }
    if (vellum_client_surface_window(app, 99, &insets, &insets, 800, 600, 1.0f, insets) !=
        VELLUM_STATUS_FAILED) {
        return 16; /* the kind names nothing */
    }
    if (vellum_client_surface_window(app, VELLUM_WINDOW_XLIB, NULL, &insets, 800, 600, 1.0f,
                                    insets) != VELLUM_STATUS_FAILED) {
        return 40; /* an X11 window ID of zero is no window */
    }
    if (vellum_client_surface_window(app, VELLUM_WINDOW_WAYLAND, &insets, NULL, 800, 600, 1.0f,
                                    insets) != VELLUM_STATUS_FAILED) {
        return 41; /* a Wayland surface needs its display */
    }
    if (vellum_client_surface_window(app, VELLUM_WINDOW_WAYLAND, NULL, &insets, 800, 600, 1.0f,
                                    insets) != VELLUM_STATUS_FAILED) {
        return 42; /* a NULL Wayland surface is no window */
    }
    if (vellum_client_offscreen(app, 800, 600) != VELLUM_STATUS_OK) {
        return 10;
    }
    vellum_client_pointer(app, pointer(1, VELLUM_POINTER_TOUCH, VELLUM_PHASE_DOWN, 400.0f));
    vellum_client_pointer(app, pointer(1, VELLUM_POINTER_TOUCH, VELLUM_PHASE_MOVE, 410.0f));
    vellum_client_pointer(app, pointer(1, VELLUM_POINTER_TOUCH, VELLUM_PHASE_UP, 410.0f));
    if (vellum_client_pointer_wheel(app, wheel(3.0f), VELLUM_WHEEL_PIXELS) != VELLUM_STATUS_OK ||
        vellum_client_pointer_wheel(app, wheel(2.0f), VELLUM_WHEEL_LINES) != VELLUM_STATUS_OK ||
        vellum_client_pointer_wheel(app, wheel(1.0f), 99) != VELLUM_STATUS_FAILED) {
        return 11;
    }
    /* The key going down was stamped by the system 20 ms ago; the one going up has no stamp. */
    if (vellum_client_input_age(app, 20000000u) != VELLUM_STATUS_OK) {
        return 50;
    }
    vellum_client_key(app, key(VELLUM_KEY_BACK, VELLUM_KEY_DOWN));
    vellum_client_key(app, key(VELLUM_KEY_BACK, VELLUM_KEY_UP));
    if (vellum_client_text(app, "h\xc3\xa9llo") != VELLUM_STATUS_OK ||
        vellum_client_text_insert(app, "ab") != VELLUM_STATUS_OK ||
        vellum_client_text_preedit(app, "") != VELLUM_STATUS_OK ||
        vellum_client_paste(app, "pasted") != VELLUM_STATUS_OK ||
        vellum_client_language(app, "ja") != VELLUM_STATUS_OK) {
        return 12;
    }
    if (vellum_client_lifecycle(app, VELLUM_LOW_MEMORY) != VELLUM_STATUS_OK) {
        return 13;
    }
    /* Neither names anything, so both are dropped. */
    vellum_client_pointer(app, pointer(2, 99, VELLUM_PHASE_DOWN, 400.0f));
    vellum_client_key(app, key(999, VELLUM_KEY_DOWN));
    if (!valid_wake(vellum_client_frame(app, 1000 * TICK))) {
        return 3;
    }
    if (!valid_wake(vellum_client_frame(app, 1001 * TICK))) {
        return 4;
    }
    if (vellum_client_status(app) != VELLUM_STATUS_OK) {
        return 14;
    }
    while (vellum_client_next_request(app, &request)) {
        if (request.kind > VELLUM_REQUEST_RELOAD || ++requests > 100) {
            return 5;
        }
    }
    if (vellum_client_surface_lost(app) != VELLUM_STATUS_OK) {
        return 15;
    }
    vellum_client_close(app);
    return 0;
}
