/*
 * The client's C functions, which the phone hosts and the desktop host call
 * (docs/vellum-3d.md, "Hosts"). Written by hand to match src/ffi in vellum_client.
 * Every function is called on the platform's main thread, which owns the view and
 * the display's ticks. Only the wake callback in VellumConfig is called from other
 * threads.
 *
 * Every enumerated value is a uint32_t with named constants. A value no constant
 * names is dropped.
 *
 * Versions. vellum_interface_version returns VELLUM_INTERFACE_MAJOR << 16 |
 * VELLUM_INTERFACE_MINOR as the library was built. A host refuses a library whose
 * major differs from its own, and accepts one with a higher minor.
 * - The major rises when a function is removed, or for any change to the layout
 *   of VellumRequest, VellumWake, VellumPointer or VellumKey, or to the arguments or
 *   result of a function.
 * - The minor rises when functions, constants or VellumConfig fields are added. A host
 *   looks up every function added after minor 0 by name, and copes with its absence. A
 *   library learns the host's own version from VellumConfig's host_interface, so it can
 *   tell which functions the host calls and which requests it carries out.
 * - VellumConfig grows at its end without a change of version: the host sets size,
 *   and the library reads only that many bytes and takes later fields as zero.
 *
 * Failure. No function lets a panic in the library unwind into the host. After one,
 * the client has failed: every later call with it does nothing and returns
 * VELLUM_STATUS_FAILED, or false, 0 or NULL where a function has no status, and
 * vellum_client_frame wants no frame.
 */
#ifndef VELLUM_CLIENT_H
#define VELLUM_CLIENT_H

#include <stdbool.h>
#include <stdint.h>

/* The test DLLs define this before including the header so their declarations
 * and definitions both export the functions on Windows. */
#ifndef VELLUM_API
#define VELLUM_API
#endif

#define VELLUM_INTERFACE_MAJOR 2
#define VELLUM_INTERFACE_MINOR 9

enum {
    VELLUM_STATUS_OK = 0,
    VELLUM_STATUS_FAILED = 1,
};

/* VellumConfig's mode: a phone's host (iOS, Android), or a desktop host that loads
 * the library (macOS, Windows). */
enum {
    VELLUM_MODE_MOBILE = 0,
    VELLUM_MODE_COMPUTER = 1,
};

/* The whole app: the client, the replay or session, and the renderer. */
typedef struct VellumClient VellumClient;

typedef struct {
    /* sizeof(VellumConfig) as the host was built. The library reads only this many
     * bytes, which must end at the end of a field. */
    uint32_t size;
    /* The recording to replay: <data_dir>/<fixture>.json is read. UTF-8. NULL
     * plays a live game. */
    const char *fixture;
    /* The app's writable folder, where frame logs, replays, the ledger of games
     * and the player's settings (settings.json) are written. UTF-8. With
     * VELLUM_MODE_COMPUTER it may be NULL, for the installed app's folders, and
     * the frame log goes in the cache. */
    const char *data_dir;
    /* Debug builds only: the name of an agent that answers the person's
     * decisions in a fresh live game, for unattended runs. NULL for a person. */
    const char *stand_in;
    /* Debug builds only: the deck key for stand_in (a key of
     * vellum_protocol::DECKS, or "random"). NULL for the default, "random". */
    const char *stand_in_deck;
    /* Debug builds only: the opponent agent for stand_in. NULL for the default. */
    const char *stand_in_opponent;
    /* Debug builds only: the seed for stand_in's game. 0 for the clock. */
    uint64_t stand_in_seed;
    /* The display's highest refresh rate, in frames a second. */
    float display_hz;
    /* Called with context and wake_generation, from any thread, when an input
     * arrives from another thread while the host may have paused its ticks: ask for
     * a frame soon, hopping to the main thread. May be NULL. wake and context must
     * stay valid until vellum_client_close returns. */
    void (*wake)(void *context, uint64_t generation);
    void *context;
    /* VELLUM_MODE_MOBILE or VELLUM_MODE_COMPUTER. Any other value fails the start.
     * In either mode a live game a person plays loads the player's settings,
     * plays audio at their levels and saves their changes, which are on disk
     * when vellum_client_close returns. VELLUM_MODE_COMPUTER runs the whole
     * desktop app: it also measures the GPU before the first frame. */
    uint32_t mode;
    /* The folder holding this version's files (the card store, audio and optional
     * packs), UTF-8, or NULL for the files built into the library. */
    const char *version_dir;
    /* The bytes vellum_client_handoff gave from the previous version of the library,
     * and their number, or NULL and 0. */
    const uint8_t *handoff;
    uint32_t handoff_len;
    /* Passed to every call of wake, so that a host which has replaced the library
     * can tell a late wake from the one before. */
    uint64_t wake_generation;
    /* The update channel the host follows ("public" or "canary"), UTF-8, or NULL
     * for a build that was not installed by the updater. */
    const char *channel;
    /* Added in minor 6, as were the fields after it. The commit the host was built from,
     * UTF-8, or NULL when its build did not record one. */
    const char *host_commit;
    /* VELLUM_INTERFACE_MAJOR << 16 | VELLUM_INTERFACE_MINOR as the host was built. A host
     * older than minor 6 does not set it, so the library reads 0, which means a host of
     * minor 5 or lower: such a host carries out no request kind added after minor 5 and
     * calls no function added after it. */
    uint32_t host_interface;
    /* The milliseconds from the kernel creating the process to the host's main, which on
     * macOS includes Gatekeeper's checks on a first launch, or 0 when the host does not
     * know. A host sets it only for the first client of a launch, never after a swap.
     * A 64-bit field, so that it starts after the padding that ends a minor 6 config. */
    uint64_t launch_wait_ms;
    /* The milliseconds from the host's main to starting this client, or 0 when the host
     * does not know. Set with launch_wait_ms. */
    uint64_t host_ms;
} VellumConfig;

/* The parts of the surface that system bars or a notch cover, in points. */
typedef struct {
    float top;
    float right;
    float bottom;
    float left;
} VellumInsets;

enum {
    VELLUM_WAKE_NOW = 0,
    VELLUM_WAKE_AT = 1,
    VELLUM_WAKE_NEVER = 2,
};

/* When the next frame is wanted; `at` is the monotonic time in nanoseconds for
 * VELLUM_WAKE_AT. `hz` is the rate to ask the display for from now on. */
typedef struct {
    uint32_t kind;
    uint64_t at;
    float hz;
} VellumWake;

enum {
    VELLUM_SUSPENDED = 0,
    VELLUM_RESUMED = 1,
    VELLUM_LOW_MEMORY = 2,
    VELLUM_UNFOCUSED = 3,
    VELLUM_FOCUSED = 4,
};

enum {
    VELLUM_POINTER_MOUSE = 0,
    VELLUM_POINTER_TOUCH = 1,
    VELLUM_POINTER_PEN = 2,
};

enum {
    VELLUM_PHASE_DOWN = 0,
    VELLUM_PHASE_MOVE = 1,
    VELLUM_PHASE_UP = 2,
    VELLUM_PHASE_CANCEL = 3,
    VELLUM_PHASE_LEAVE = 4,
    VELLUM_PHASE_WHEEL = 5,
    /* Added in minor 7. A trackpad pinch: wheel_x is the change in scale, positive to
     * enlarge. */
    VELLUM_PHASE_MAGNIFY = 6,
    /* Added in minor 7. A trackpad rotation: wheel_x is degrees, counterclockwise
     * positive. For both gestures x and y are the pointer's position. */
    VELLUM_PHASE_ROTATE = 7,
};

enum {
    VELLUM_BUTTON_PRIMARY = 0,
    VELLUM_BUTTON_SECONDARY = 1,
    VELLUM_BUTTON_MIDDLE = 2,
    VELLUM_BUTTON_NONE = 3,
    /* Added in minor 7: the mouse's back and forward side buttons. */
    VELLUM_BUTTON_BACK = 4,
    VELLUM_BUTTON_FORWARD = 5,
};

/* Modifier bits. */
enum {
    VELLUM_SHIFT = 1,
    VELLUM_CONTROL = 2,
    VELLUM_ALT = 4,
    VELLUM_COMMAND = 8,
};

/* A mouse, touch or pen event. id is 0 for the mouse, then one for each finger,
 * and at most 255. The position is in points from the surface's top left. */
typedef struct {
    uint32_t id;
    uint32_t kind;     /* VELLUM_POINTER_ */
    uint32_t phase;    /* VELLUM_PHASE_ */
    float x;
    float y;
    uint32_t button;   /* VELLUM_BUTTON_ */
    float wheel_x;     /* points scrolled, for VELLUM_PHASE_WHEEL */
    float wheel_y;
    uint32_t modifiers;
} VellumPointer;

/* The keys Vellum binds, and Back for Android's back button. */
enum {
    VELLUM_KEY_A = 0,
    VELLUM_KEY_B = 1,
    VELLUM_KEY_C = 2,
    VELLUM_KEY_D = 3,
    VELLUM_KEY_E = 4,
    VELLUM_KEY_F = 5,
    VELLUM_KEY_G = 6,
    VELLUM_KEY_H = 7,
    VELLUM_KEY_I = 8,
    VELLUM_KEY_J = 9,
    VELLUM_KEY_K = 10,
    VELLUM_KEY_L = 11,
    VELLUM_KEY_M = 12,
    VELLUM_KEY_N = 13,
    VELLUM_KEY_O = 14,
    VELLUM_KEY_P = 15,
    VELLUM_KEY_Q = 16,
    VELLUM_KEY_R = 17,
    VELLUM_KEY_S = 18,
    VELLUM_KEY_T = 19,
    VELLUM_KEY_U = 20,
    VELLUM_KEY_V = 21,
    VELLUM_KEY_W = 22,
    VELLUM_KEY_X = 23,
    VELLUM_KEY_Y = 24,
    VELLUM_KEY_Z = 25,
    VELLUM_KEY_DIGIT0 = 26,
    VELLUM_KEY_DIGIT1 = 27,
    VELLUM_KEY_DIGIT2 = 28,
    VELLUM_KEY_DIGIT3 = 29,
    VELLUM_KEY_DIGIT4 = 30,
    VELLUM_KEY_DIGIT5 = 31,
    VELLUM_KEY_DIGIT6 = 32,
    VELLUM_KEY_DIGIT7 = 33,
    VELLUM_KEY_DIGIT8 = 34,
    VELLUM_KEY_DIGIT9 = 35,
    VELLUM_KEY_ENTER = 36,
    VELLUM_KEY_ESCAPE = 37,
    VELLUM_KEY_SPACE = 38,
    VELLUM_KEY_TAB = 39,
    VELLUM_KEY_BACKSPACE = 40,
    VELLUM_KEY_DELETE = 41,
    VELLUM_KEY_ARROW_UP = 42,
    VELLUM_KEY_ARROW_DOWN = 43,
    VELLUM_KEY_ARROW_LEFT = 44,
    VELLUM_KEY_ARROW_RIGHT = 45,
    VELLUM_KEY_BACK = 46,
    /* Added in minor 5. Older libraries drop these codes. F11 has no code: a host
     * keeps it for fullscreen. A host sends either Control key as VELLUM_KEY_CONTROL. */
    VELLUM_KEY_HOME = 47,
    VELLUM_KEY_END = 48,
    VELLUM_KEY_PAGE_UP = 49,
    VELLUM_KEY_PAGE_DOWN = 50,
    VELLUM_KEY_F1 = 51,
    VELLUM_KEY_F2 = 52,
    VELLUM_KEY_F3 = 53,
    VELLUM_KEY_F4 = 54,
    VELLUM_KEY_F5 = 55,
    VELLUM_KEY_F6 = 56,
    VELLUM_KEY_F7 = 57,
    VELLUM_KEY_F8 = 58,
    VELLUM_KEY_F9 = 59,
    VELLUM_KEY_F10 = 60,
    VELLUM_KEY_F12 = 61,
    VELLUM_KEY_MINUS = 62,
    VELLUM_KEY_EQUAL = 63,
    VELLUM_KEY_COMMA = 64,
    VELLUM_KEY_PERIOD = 65,
    VELLUM_KEY_SLASH = 66,
    VELLUM_KEY_BRACKET_LEFT = 67,
    VELLUM_KEY_BRACKET_RIGHT = 68,
    VELLUM_KEY_BACKSLASH = 69,
    VELLUM_KEY_CONTROL = 70,
};

enum {
    VELLUM_KEY_DOWN = 0,
    VELLUM_KEY_REPEAT = 1,
    VELLUM_KEY_UP = 2,
};

typedef struct {
    uint32_t code;     /* VELLUM_KEY_A to VELLUM_KEY_CONTROL */
    uint32_t phase;    /* VELLUM_KEY_DOWN, REPEAT or UP */
    uint32_t modifiers;
} VellumKey;

/* Added in minor 7. A physical key, as a USB HID usage on the keyboard page (0x07):
 * for example 0x04 for A, 0x33 for semicolon, 0x54 for keypad slash, and 0xE0 to
 * 0xE7 for the left and right Control, Shift, Alt and GUI keys. A host whose library
 * exports vellum_client_key_code sends every key press, release and repeat through
 * it, except the keys the host keeps (F11 and the macOS fullscreen chord), and stops
 * calling vellum_client_key. */
typedef struct {
    uint32_t usage;
    uint32_t phase;    /* VELLUM_KEY_DOWN, REPEAT or UP */
    uint32_t modifiers;
} VellumKeyCode;

enum {
    VELLUM_REQUEST_BEGIN_TEXT_ENTRY = 0,
    VELLUM_REQUEST_END_TEXT_ENTRY = 1,
    VELLUM_REQUEST_SHARE = 2,
    VELLUM_REQUEST_HAPTIC = 3,
    VELLUM_REQUEST_OPEN_URL = 4,
    VELLUM_REQUEST_QUIT = 6,
    VELLUM_REQUEST_COPY = 7,
    VELLUM_REQUEST_PASTE = 8,
    VELLUM_REQUEST_SWAP = 9,
    VELLUM_REQUEST_RELOAD = 10,
    /* Added in minor 7. */
    VELLUM_REQUEST_SET_CURSOR = 11,
    VELLUM_REQUEST_ATTENTION = 12,
    VELLUM_REQUEST_SET_TITLE = 13,
};

enum {
    VELLUM_WINDOW_APPKIT_VIEW = 0,
    VELLUM_WINDOW_WIN32 = 1,
    VELLUM_WINDOW_XLIB = 2,
    VELLUM_WINDOW_WAYLAND = 3,
};

enum {
    VELLUM_WHEEL_PIXELS = 0,
    VELLUM_WHEEL_LINES = 1,
};

enum {
    VELLUM_HAPTIC_LIGHT = 0,
    VELLUM_HAPTIC_MEDIUM = 1,
};

/* Added in minor 7: the pointer's shape, for VELLUM_REQUEST_SET_CURSOR. */
enum {
    VELLUM_CURSOR_DEFAULT = 0,
    /* A hand. */
    VELLUM_CURSOR_POINTER = 1,
    VELLUM_CURSOR_TEXT = 2,
    VELLUM_CURSOR_GRAB = 3,
    VELLUM_CURSOR_GRABBING = 4,
    VELLUM_CURSOR_NOT_ALLOWED = 5,
    VELLUM_CURSOR_HIDDEN = 6,
};

/* Something the app asks of the platform. For BEGIN_TEXT_ENTRY, the rectangle is
 * the edited field's, in points, and one field is edited at a time. `text` is the
 * field's contents, the path to share, the URL, the text to put on the clipboard
 * (COPY), or the commit to swap to (SWAP), else NULL: UTF-8
 * the app owns, valid until the next call of vellum_client_next_request or
 * vellum_client_frame. QUIT ends the app. PASTE asks for the clipboard's text, which
 * the host gives with vellum_client_paste. SWAP stops this version of the library and
 * starts the one built from the commit; RELOAD starts this version again. Added in
 * minor 7: SET_CURSOR sets the pointer's shape to the VELLUM_CURSOR_ value in
 * `haptic`; ATTENTION bounces the dock icon or flashes the taskbar button once,
 * informational, while the window is not focused; SET_TITLE sets the window's title
 * to `text`. A library sends these three only to a host whose host_interface is at
 * least 2 << 16 | 7. A phone's host never receives QUIT, COPY, PASTE, SWAP, RELOAD,
 * SET_CURSOR, ATTENTION or SET_TITLE. */
typedef struct {
    uint32_t kind;     /* VELLUM_REQUEST_ */
    uint32_t haptic;   /* VELLUM_HAPTIC_ for HAPTIC, VELLUM_CURSOR_ for SET_CURSOR */
    float x;
    float y;
    float width;
    float height;
    const char *text;
} VellumRequest;

/* VELLUM_INTERFACE_MAJOR << 16 | VELLUM_INTERFACE_MINOR, as the library was built.
 * Takes no struct, so a host can call it before anything whose layout might differ. */
VELLUM_API uint32_t vellum_interface_version(void);

/* A static JSON object, UTF-8: {"commit": "<the build's commit>", "save_format": <n>,
 * "table_format": <n>, "settings_version": <n>}. May be called before
 * vellum_client_new and after vellum_client_close. */
VELLUM_API const char *vellum_build_info(void);

/* The number of threads this library started that still run. Threads the system's
 * audio and graphics frameworks start are not counted. May be called after
 * vellum_client_close. */
VELLUM_API uint32_t vellum_threads_running(void);

/* Starts the app replaying config->fixture, or playing a live game when it is
 * NULL. NULL, after writing why to the error log, when config is NULL, its mode
 * names nothing, the recording cannot be read, or starting fails. */
VELLUM_API VellumClient *vellum_client_new(const VellumConfig *config);

/* VELLUM_STATUS_FAILED once the client has failed, else VELLUM_STATUS_OK. Call it
 * after vellum_client_frame, which returns no status. */
VELLUM_API uint32_t vellum_client_status(VellumClient *app);

/* The host has a surface: on iOS a CAMetalLayer, kept until vellum_client_surface_lost.
 * width and height are physical pixels; scale is pixels per point. A scale that is
 * not a positive number is taken as 1, and an inset that is negative or not a
 * number as 0. VELLUM_STATUS_FAILED when native_surface is NULL or cannot be used. */
VELLUM_API uint32_t vellum_client_surface(VellumClient *app, void *native_surface, uint32_t width,
                                        uint32_t height, float scale, VellumInsets safe_area);

/* A desktop host's window to draw in: for VELLUM_WINDOW_APPKIT_VIEW, handle is the
 * CAMetalLayer the host made for its layer-backed view; for VELLUM_WINDOW_WIN32,
 * handle is the HWND and handle2 its HINSTANCE; for VELLUM_WINDOW_XLIB, handle is
 * the X11 Window XID cast to void * and handle2 the Display *, or NULL for the
 * default display; for VELLUM_WINDOW_WAYLAND, handle is the struct wl_surface * and
 * handle2 the struct wl_display *. Both are kept until
 * vellum_client_surface_lost or vellum_client_close. Call it again with the surface
 * attached for a new size, scale or insets, and after vellum_client_surface_lost to
 * attach the window again. Otherwise as vellum_client_surface. VELLUM_STATUS_FAILED
 * when kind names nothing, a handle it needs is NULL, or the window cannot be used. */
VELLUM_API uint32_t vellum_client_surface_window(VellumClient *app, uint32_t kind, void *handle,
                                               void *handle2, uint32_t width, uint32_t height,
                                               float scale, VellumInsets insets);

/* Draws into an offscreen target of width by height pixels at one pixel per point,
 * in place of a surface, for a host or test with no view. VELLUM_STATUS_FAILED when
 * there is no GPU. */
VELLUM_API uint32_t vellum_client_offscreen(VellumClient *app, uint32_t width, uint32_t height);

/* The host lost its surface, or may no longer draw in it. */
VELLUM_API uint32_t vellum_client_surface_lost(VellumClient *app);

/* A pointer event. Dropped before the first surface, and when its position or
 * wheel is not a finite number. */
VELLUM_API void vellum_client_pointer(VellumClient *app, VellumPointer event);

/* A pointer event whose wheel_x and wheel_y are in unit: VELLUM_WHEEL_PIXELS
 * (points) or VELLUM_WHEEL_LINES, which the library turns into points.
 * VELLUM_STATUS_FAILED for any other unit. */
VELLUM_API uint32_t vellum_client_pointer_wheel(VellumClient *app, VellumPointer event, uint32_t unit);

/* A key event. Dropped before the first surface. */
VELLUM_API void vellum_client_key(VellumClient *app, VellumKey event);

/* The edited field's whole new contents, UTF-8. Dropped before the first surface. */
VELLUM_API uint32_t vellum_client_text(VellumClient *app, const char *utf8);

/* Characters typed or committed by an input method, UTF-8, inserted at the caret
 * of the field the library edits in place. Dropped before the first surface. */
VELLUM_API uint32_t vellum_client_text_insert(VellumClient *app, const char *utf8);

/* The text an input method is composing, UTF-8, shown at the caret and not yet
 * part of the field. An empty string ends the composing. */
VELLUM_API uint32_t vellum_client_text_preedit(VellumClient *app, const char *utf8);

/* The clipboard's text, UTF-8, the answer to VELLUM_REQUEST_PASTE. */
VELLUM_API uint32_t vellum_client_paste(VellumClient *app, const char *utf8);

/* VELLUM_SUSPENDED, VELLUM_RESUMED or VELLUM_LOW_MEMORY. Desktop window focus
 * is VELLUM_UNFOCUSED or VELLUM_FOCUSED, added in interface 2.3. */
VELLUM_API uint32_t vellum_client_lifecycle(VellumClient *app, uint32_t event);

/* Draws one frame if one is wanted at now_nanoseconds, the monotonic clock's time.
 * Returns when the next is wanted: now, at a time, never. */
VELLUM_API VellumWake vellum_client_frame(VellumClient *app, uint64_t now_nanoseconds);

/* Writes the next thing the app asks of the platform into *out and returns true,
 * or returns false when there is none. Call after each frame until false. */
VELLUM_API bool vellum_client_next_request(VellumClient *app, VellumRequest *out);

/* The bytes to pass as the next version's VellumConfig handoff: a UTF-8 JSON object
 * with no NUL at its end. Returns how many there are, and writes them into buffer
 * only when buffer is not NULL and capacity holds them all. */
VELLUM_API uint32_t vellum_client_handoff(VellumClient *app, char *buffer, uint32_t capacity);

/* Ends the app; its frame log and the last settings it was asked to save are
 * written before this returns. A client that has not failed also does its exit
 * work first: it saves match time, writes the waiting analytics batch to the
 * telemetry spool and removes the marker that records an unclean exit, so a host
 * needs no other call when it quits. A failed client is not freed. app is not
 * used again. */
VELLUM_API void vellum_client_close(VellumClient *app);

/* The system accessibility preference. May be sent before the first surface. */
VELLUM_API uint32_t vellum_client_reduce_motion(VellumClient *app, bool reduced);

/* The operating system's preferred language as a BCP 47 language tag (such as
 * "fr-CA" or "ja"), UTF-8. May be called before or after the first surface; NULL
 * is ignored. When the player has no saved Locale, the client picks the matching
 * language if it is one of the six, else English. */
VELLUM_API uint32_t vellum_client_language(VellumClient *app, const char *tag);

/* Optional desktop functions, added in interface 2.3. */

typedef struct {
    uint32_t width;
    uint32_t height;
    bool fullscreen;
} VellumWindowSettings;

typedef struct {
    float dead_zone;
    float hysteresis;
    uint64_t repeat_delay_ms;
    uint64_t repeat_interval_ms;
} VellumPadTuning;

enum {
    VELLUM_PAD_CONNECTED = 0,
    VELLUM_PAD_DISCONNECTED = 1,
    VELLUM_PAD_BUTTON_DOWN = 2,
    VELLUM_PAD_BUTTON_UP = 3,
    VELLUM_PAD_DIRECTION = 4,
    VELLUM_PAD_SCROLL = 5,
};

enum {
    VELLUM_PAD_BUTTON_SOUTH = 0,
    VELLUM_PAD_BUTTON_EAST = 1,
    VELLUM_PAD_BUTTON_WEST = 2,
    VELLUM_PAD_BUTTON_NORTH = 3,
    VELLUM_PAD_BUTTON_LEFT_SHOULDER = 4,
    VELLUM_PAD_BUTTON_RIGHT_SHOULDER = 5,
    VELLUM_PAD_BUTTON_LEFT_TRIGGER = 6,
    VELLUM_PAD_BUTTON_RIGHT_TRIGGER = 7,
    VELLUM_PAD_BUTTON_START = 8,
    VELLUM_PAD_BUTTON_SELECT = 9,
    VELLUM_PAD_BUTTON_DPAD_UP = 10,
    VELLUM_PAD_BUTTON_DPAD_DOWN = 11,
    VELLUM_PAD_BUTTON_DPAD_LEFT = 12,
    VELLUM_PAD_BUTTON_DPAD_RIGHT = 13,
    VELLUM_PAD_BUTTON_LEFT_STICK = 14,
    VELLUM_PAD_BUTTON_RIGHT_STICK = 15,
};

enum {
    VELLUM_PAD_STICK_DPAD = 0,
    VELLUM_PAD_STICK_LEFT = 1,
};

enum {
    VELLUM_PAD_DIRECTION_UP = 0,
    VELLUM_PAD_DIRECTION_DOWN = 1,
    VELLUM_PAD_DIRECTION_LEFT = 2,
    VELLUM_PAD_DIRECTION_RIGHT = 3,
};

enum {
    VELLUM_PAD_PHASE_DOWN = 0,
    VELLUM_PAD_PHASE_REPEAT = 1,
    VELLUM_PAD_PHASE_UP = 2,
};

/* Unused fields are zero. For button events, control is a VELLUM_PAD_BUTTON_.
 * For directions, control is a VELLUM_PAD_DIRECTION_, and stick and phase are
 * VELLUM_PAD_STICK_ and VELLUM_PAD_PHASE_ values. Scroll uses points alone. */
typedef struct {
    uint32_t kind;
    uint32_t control;
    uint32_t stick;
    uint32_t phase;
    float points;
} VellumPadEvent;

/* Starts the desktop client, applying the UTF-8 system language (or NULL)
 * before settings and startup services. For an installed version, it can
 * start a crash monitor by invoking the host again with --crash-monitor. */
VELLUM_API VellumClient *vellum_client_new_with_language(const VellumConfig *config, const char *language);

/* The latest startup or surface error on this thread, as UTF-8, or NULL. The
 * pointer is valid until the next startup or surface call on this thread. */
VELLUM_API const char *vellum_client_start_error(void);

/* Reads the current window settings, including before attaching a surface.
 * The windowed size is in logical points even when fullscreen is selected. */
VELLUM_API uint32_t vellum_client_window_settings(VellumClient *app, VellumWindowSettings *out);

/* A fullscreen shortcut or a settled, player-resized window. */
VELLUM_API uint32_t vellum_client_fullscreen(VellumClient *app, bool fullscreen);
VELLUM_API uint32_t vellum_client_window_size(VellumClient *app, uint32_t width, uint32_t height);

/* The window moved to a display with a different refresh rate. */
VELLUM_API uint32_t vellum_client_display_hz(VellumClient *app, float hz);

/* The desktop host applies the library's tuning before sending pad events. */
VELLUM_API uint32_t vellum_client_pad_tuning(VellumClient *app, VellumPadTuning *out);
VELLUM_API uint32_t vellum_client_pad(VellumClient *app, VellumPadEvent event);

/* Runs the crash monitor to completion in the child process, without a client
 * or window. socket is a NUL-terminated UTF-8 path. */
VELLUM_API uint32_t vellum_crash_monitor(const char *socket);

/* Optional since 2.4. Draws as vellum_client_frame, using the desktop window's
 * actual fullscreen state to apply the saved render scale. The window surface
 * stays at the size and display scale given to vellum_client_surface_window. */
VELLUM_API VellumWake vellum_client_frame_window(VellumClient *app, uint64_t now_nanoseconds,
                                             bool fullscreen);

/* Optional since 2.5. How many frames the client has drawn and presented since it
 * started; 0 for a failed client. A frame call that drew nothing, or whose present
 * the system skipped, leaves it unchanged, so a host compares it before and after
 * vellum_client_frame to learn whether that call put a frame on screen. */
VELLUM_API uint64_t vellum_client_frames_shown(VellumClient *app);

/* Optional since 2.7. A physical key event; see VellumKeyCode. Dropped before the
 * first surface. */
VELLUM_API uint32_t vellum_client_key_code(VellumClient *app, VellumKeyCode event);

/* Optional since 2.7. A file dropped on the window: its UTF-8 path and the pointer's
 * position in points. Called once for each file. */
VELLUM_API uint32_t vellum_client_file_dropped(VellumClient *app, const char *path, float x,
                                             float y);

/* Optional since 2.8. The operating system stamped the event behind the next pointer or
 * key event the host sends age_ns nanoseconds before this call. The frame log keeps the
 * stamp beside the time the client took the event. */
VELLUM_API uint32_t vellum_client_input_age(VellumClient *app, uint64_t age_ns);

/* Optional since 2.9. Runs in a child process the library starts through the host,
 * without a client or window: whether this build resumes the saved game at save, a
 * NUL-terminated UTF-8 path, exactly as it was played, with the card store of the
 * version folder version_dir. VELLUM_STATUS_OK when it does; VELLUM_STATUS_FAILED,
 * after writing why to standard error, when it does not. Writes nothing. A library
 * starts the host to run it only when the host's host_interface is at least
 * 2 << 16 | 9. */
VELLUM_API uint32_t vellum_check_resume(const char *save, const char *version_dir);

#endif
