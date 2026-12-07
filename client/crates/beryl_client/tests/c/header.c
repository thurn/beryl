/*
 * The test of include/beryl_client.h, as a C program would use it: it calls every
 * function the header declares, with the header's own types and constants, and
 * checks what each returns. tests/all/ffi.rs runs it and reads the frame log the
 * app wrote to check which inputs arrived.
 */
#include <stddef.h>

#include "beryl_client.h"

/* A sixtieth of a second, in nanoseconds. */
#define TICK 16666667ull

/* Whether wake is one the header names, with a rate to ask for. */
static int valid_wake(BerylWake wake) {
    int kind = wake.kind == BERYL_WAKE_NOW || wake.kind == BERYL_WAKE_AT ||
               wake.kind == BERYL_WAKE_NEVER;
    return kind && wake.hz > 0.0f;
}

/* Fields are assigned one by one: C89 compilers, MSVC's among them, warn of an
 * initializer that is not constant. */
static BerylPointer pointer(uint32_t id, uint32_t kind, uint32_t phase, float x) {
    BerylPointer event;
    event.id = id;
    event.kind = kind;
    event.phase = phase;
    event.x = x;
    event.y = 300.0f;
    event.button = BERYL_BUTTON_PRIMARY;
    event.wheel_x = 0.0f;
    event.wheel_y = 0.0f;
    event.modifiers = 0;
    return event;
}

/* The mouse's wheel, turned by wheel_y in whatever unit it is sent with. */
static BerylPointer wheel(float wheel_y) {
    BerylPointer event = pointer(0, BERYL_POINTER_MOUSE, BERYL_PHASE_WHEEL, 400.0f);
    event.button = BERYL_BUTTON_NONE;
    event.wheel_y = wheel_y;
    return event;
}

static BerylKey key(uint32_t code, uint32_t phase) {
    BerylKey event;
    event.code = code;
    event.phase = phase;
    event.modifiers = 0;
    return event;
}

/* A whole config for a phone replaying the recording verbs-zones from data_dir. */
static BerylConfig config_for(const char *data_dir) {
    BerylConfig config;
    config.size = sizeof(BerylConfig);
    config.fixture = "verbs-zones";
    config.data_dir = data_dir;
    config.stand_in = NULL;
    config.stand_in_deck = NULL;
    config.stand_in_opponent = NULL;
    config.stand_in_seed = 0;
    config.display_hz = 120.0f;
    config.wake = NULL;
    config.context = NULL;
    config.mode = BERYL_MODE_MOBILE;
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
    BerylConfig config = config_for(short_dir);
    BerylClient *app;
    char handoff[16];
    if (beryl_interface_version() !=
        (((uint32_t)BERYL_INTERFACE_MAJOR << 16) | BERYL_INTERFACE_MINOR)) {
        return 20;
    }
    if (beryl_build_info() == NULL || beryl_build_info()[0] != '{') {
        return 21;
    }
    if (beryl_threads_running() > 1000) {
        return 22;
    }
    if (beryl_client_new(NULL) != NULL) {
        return 23;
    }
    config.mode = 99;
    if (beryl_client_new(&config) != NULL) {
        return 24; /* the whole config is read, so its mode names nothing */
    }
    config.size = (uint32_t)offsetof(BerylConfig, mode);
    app = beryl_client_new(&config);
    if (app == NULL) {
        return 25; /* a short config leaves mode unread */
    }
    handoff[0] = '\0';
    if (beryl_client_status(app) != BERYL_STATUS_OK ||
        beryl_client_handoff(app, NULL, 0) <= sizeof handoff ||
        beryl_client_handoff(app, handoff, sizeof handoff) <= sizeof handoff ||
        handoff[0] != '\0') {
        return 26; /* the handoff is a JSON object too long for the buffer, so none is written */
    }
    beryl_client_close(app);
    return 0;
}

/* Returns 0 when every call returned what the header says, else the number of the
 * first check that failed. */
int beryl_client_header_test(const char *data_dir, const char *short_dir) {
    BerylConfig config = config_for(data_dir);
    BerylRequest request;
    BerylClient *app;
    BerylInsets insets;
    int requests = 0;
    int started = test_start(short_dir);
    if (started != 0) {
        return started;
    }
    app = beryl_client_new(&config);
    if (app == NULL) {
        return 1;
    }
    if (beryl_client_next_request(app, &request)) {
        return 2; /* no surface yet, so nothing to ask */
    }
    if (beryl_client_reduce_motion(app, false) != BERYL_STATUS_OK) {
        return 27; /* the preference may be passed before the first surface */
    }
    if (beryl_client_language(app, "fr-CA") != BERYL_STATUS_OK ||
        beryl_client_language(app, NULL) != BERYL_STATUS_OK) {
        return 17; /* language may be passed before the first surface */
    }
    insets.top = 0.0f;
    insets.right = 0.0f;
    insets.bottom = 0.0f;
    insets.left = 0.0f;
    if (beryl_client_surface(app, NULL, 800, 600, 1.0f, insets) != BERYL_STATUS_FAILED) {
        return 8;
    }
    if (beryl_client_surface_window(app, BERYL_WINDOW_APPKIT_VIEW, NULL, NULL, 800, 600,
                                    1.0f, insets) != BERYL_STATUS_FAILED) {
        return 9; /* a NULL layer is no window */
    }
    if (beryl_client_surface_window(app, 99, &insets, &insets, 800, 600, 1.0f, insets) !=
        BERYL_STATUS_FAILED) {
        return 16; /* the kind names nothing */
    }
    if (beryl_client_surface_window(app, BERYL_WINDOW_XLIB, NULL, &insets, 800, 600, 1.0f,
                                    insets) != BERYL_STATUS_FAILED) {
        return 40; /* an X11 window ID of zero is no window */
    }
    if (beryl_client_surface_window(app, BERYL_WINDOW_WAYLAND, &insets, NULL, 800, 600, 1.0f,
                                    insets) != BERYL_STATUS_FAILED) {
        return 41; /* a Wayland surface needs its display */
    }
    if (beryl_client_surface_window(app, BERYL_WINDOW_WAYLAND, NULL, &insets, 800, 600, 1.0f,
                                    insets) != BERYL_STATUS_FAILED) {
        return 42; /* a NULL Wayland surface is no window */
    }
    if (beryl_client_offscreen(app, 800, 600) != BERYL_STATUS_OK) {
        return 10;
    }
    beryl_client_pointer(app, pointer(1, BERYL_POINTER_TOUCH, BERYL_PHASE_DOWN, 400.0f));
    beryl_client_pointer(app, pointer(1, BERYL_POINTER_TOUCH, BERYL_PHASE_MOVE, 410.0f));
    beryl_client_pointer(app, pointer(1, BERYL_POINTER_TOUCH, BERYL_PHASE_UP, 410.0f));
    if (beryl_client_pointer_wheel(app, wheel(3.0f), BERYL_WHEEL_PIXELS) != BERYL_STATUS_OK ||
        beryl_client_pointer_wheel(app, wheel(2.0f), BERYL_WHEEL_LINES) != BERYL_STATUS_OK ||
        beryl_client_pointer_wheel(app, wheel(1.0f), 99) != BERYL_STATUS_FAILED) {
        return 11;
    }
    beryl_client_key(app, key(BERYL_KEY_BACK, BERYL_KEY_DOWN));
    beryl_client_key(app, key(BERYL_KEY_BACK, BERYL_KEY_UP));
    if (beryl_client_text(app, "h\xc3\xa9llo") != BERYL_STATUS_OK ||
        beryl_client_text_insert(app, "ab") != BERYL_STATUS_OK ||
        beryl_client_text_preedit(app, "") != BERYL_STATUS_OK ||
        beryl_client_paste(app, "pasted") != BERYL_STATUS_OK ||
        beryl_client_language(app, "ja") != BERYL_STATUS_OK) {
        return 12;
    }
    if (beryl_client_lifecycle(app, BERYL_LOW_MEMORY) != BERYL_STATUS_OK) {
        return 13;
    }
    /* Neither names anything, so both are dropped. */
    beryl_client_pointer(app, pointer(2, 99, BERYL_PHASE_DOWN, 400.0f));
    beryl_client_key(app, key(999, BERYL_KEY_DOWN));
    if (!valid_wake(beryl_client_frame(app, 1000 * TICK))) {
        return 3;
    }
    if (!valid_wake(beryl_client_frame(app, 1001 * TICK))) {
        return 4;
    }
    if (beryl_client_status(app) != BERYL_STATUS_OK) {
        return 14;
    }
    while (beryl_client_next_request(app, &request)) {
        if (request.kind > BERYL_REQUEST_RELOAD || ++requests > 100) {
            return 5;
        }
    }
    if (beryl_client_surface_lost(app) != BERYL_STATUS_OK) {
        return 15;
    }
    beryl_client_close(app);
    return 0;
}
