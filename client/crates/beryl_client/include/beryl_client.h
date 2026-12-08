/*
 * The client's C functions, which the phone hosts and the desktop host call
 * (docs/beryl-3d.md, "Hosts"). Written by hand to match src/ffi in beryl_client.
 * Every function is called on the platform's main thread, which owns the view and
 * the display's ticks. Only the wake callback in BerylConfig is called from other
 * threads.
 *
 * Every enumerated value is a uint32_t with named constants. A value no constant
 * names is dropped.
 *
 * Versions. beryl_interface_version returns BERYL_INTERFACE_MAJOR << 16 |
 * BERYL_INTERFACE_MINOR as the library was built. A host refuses a library whose
 * major differs from its own, and accepts one with a higher minor.
 * - The major rises when a function is removed, or for any change to the layout
 *   of BerylRequest, BerylWake, BerylPointer or BerylKey, or to the arguments or
 *   result of a function.
 * - The minor rises when functions are added. A host looks up every function added
 *   after minor 0 by name, and copes with its absence.
 * - BerylConfig grows at its end without a change of version: the host sets size,
 *   and the library reads only that many bytes and takes later fields as zero.
 *
 * Failure. No function lets a panic in the library unwind into the host. After one,
 * the client has failed: every later call with it does nothing and returns
 * BERYL_STATUS_FAILED, or false, 0 or NULL where a function has no status, and
 * beryl_client_frame wants no frame.
 */
#ifndef BERYL_CLIENT_H
#define BERYL_CLIENT_H

#include <stdbool.h>
#include <stdint.h>

/* The test DLLs define this before including the header so their declarations
 * and definitions both export the functions on Windows. */
#ifndef BERYL_API
#define BERYL_API
#endif

#define BERYL_INTERFACE_MAJOR 2
#define BERYL_INTERFACE_MINOR 4

enum {
    BERYL_STATUS_OK = 0,
    BERYL_STATUS_FAILED = 1,
};

/* BerylConfig's mode: a phone's host (iOS, Android), or a desktop host that loads
 * the library (macOS, Windows). */
enum {
    BERYL_MODE_MOBILE = 0,
    BERYL_MODE_COMPUTER = 1,
};

/* The whole app: the client, the replay or session, and the renderer. */
typedef struct BerylClient BerylClient;

typedef struct {
    /* sizeof(BerylConfig) as the host was built. The library reads only this many
     * bytes, which must end at the end of a field. */
    uint32_t size;
    /* The recording to replay: <data_dir>/<fixture>.json is read. UTF-8. NULL
     * plays a live game. */
    const char *fixture;
    /* The app's writable folder, where frame logs, replays, the ledger of games
     * and the player's settings (settings.json) are written. UTF-8. With
     * BERYL_MODE_COMPUTER it may be NULL, for the installed app's folders, and
     * the frame log goes in the cache. */
    const char *data_dir;
    /* Debug builds only: the name of an agent that answers the person's
     * decisions in a fresh live game, for unattended runs. NULL for a person. */
    const char *stand_in;
    /* Debug builds only: the deck key for stand_in ("wu-control" or
     * "forgetful-fish"). NULL for the default. */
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
     * stay valid until beryl_client_close returns. */
    void (*wake)(void *context, uint64_t generation);
    void *context;
    /* BERYL_MODE_MOBILE or BERYL_MODE_COMPUTER. Any other value fails the start.
     * In either mode a live game a person plays loads the player's settings,
     * plays audio at their levels and saves their changes, which are on disk
     * when beryl_client_close returns. BERYL_MODE_COMPUTER runs the whole
     * desktop app: it also measures the GPU before the first frame. */
    uint32_t mode;
    /* The folder holding this version's files (the card store, audio and optional
     * packs), UTF-8, or NULL for the files built into the library. */
    const char *version_dir;
    /* The bytes beryl_client_handoff gave from the previous version of the library,
     * and their number, or NULL and 0. */
    const uint8_t *handoff;
    uint32_t handoff_len;
    /* Passed to every call of wake, so that a host which has replaced the library
     * can tell a late wake from the one before. */
    uint64_t wake_generation;
    /* The update channel the host follows ("public" or "canary"), UTF-8, or NULL
     * for a build that was not installed by the updater. */
    const char *channel;
} BerylConfig;

/* The parts of the surface that system bars or a notch cover, in points. */
typedef struct {
    float top;
    float right;
    float bottom;
    float left;
} BerylInsets;

enum {
    BERYL_WAKE_NOW = 0,
    BERYL_WAKE_AT = 1,
    BERYL_WAKE_NEVER = 2,
};

/* When the next frame is wanted; `at` is the monotonic time in nanoseconds for
 * BERYL_WAKE_AT. `hz` is the rate to ask the display for from now on. */
typedef struct {
    uint32_t kind;
    uint64_t at;
    float hz;
} BerylWake;

enum {
    BERYL_SUSPENDED = 0,
    BERYL_RESUMED = 1,
    BERYL_LOW_MEMORY = 2,
    BERYL_UNFOCUSED = 3,
    BERYL_FOCUSED = 4,
};

enum {
    BERYL_POINTER_MOUSE = 0,
    BERYL_POINTER_TOUCH = 1,
    BERYL_POINTER_PEN = 2,
};

enum {
    BERYL_PHASE_DOWN = 0,
    BERYL_PHASE_MOVE = 1,
    BERYL_PHASE_UP = 2,
    BERYL_PHASE_CANCEL = 3,
    BERYL_PHASE_LEAVE = 4,
    BERYL_PHASE_WHEEL = 5,
};

enum {
    BERYL_BUTTON_PRIMARY = 0,
    BERYL_BUTTON_SECONDARY = 1,
    BERYL_BUTTON_MIDDLE = 2,
    BERYL_BUTTON_NONE = 3,
};

/* Modifier bits. */
enum {
    BERYL_SHIFT = 1,
    BERYL_CONTROL = 2,
    BERYL_ALT = 4,
    BERYL_COMMAND = 8,
};

/* A mouse, touch or pen event. id is 0 for the mouse, then one for each finger,
 * and at most 255. The position is in points from the surface's top left. */
typedef struct {
    uint32_t id;
    uint32_t kind;     /* BERYL_POINTER_ */
    uint32_t phase;    /* BERYL_PHASE_ */
    float x;
    float y;
    uint32_t button;   /* BERYL_BUTTON_ */
    float wheel_x;     /* points scrolled, for BERYL_PHASE_WHEEL */
    float wheel_y;
    uint32_t modifiers;
} BerylPointer;

/* The keys Beryl binds, and Back for Android's back button. */
enum {
    BERYL_KEY_A = 0,
    BERYL_KEY_B = 1,
    BERYL_KEY_C = 2,
    BERYL_KEY_D = 3,
    BERYL_KEY_E = 4,
    BERYL_KEY_F = 5,
    BERYL_KEY_G = 6,
    BERYL_KEY_H = 7,
    BERYL_KEY_I = 8,
    BERYL_KEY_J = 9,
    BERYL_KEY_K = 10,
    BERYL_KEY_L = 11,
    BERYL_KEY_M = 12,
    BERYL_KEY_N = 13,
    BERYL_KEY_O = 14,
    BERYL_KEY_P = 15,
    BERYL_KEY_Q = 16,
    BERYL_KEY_R = 17,
    BERYL_KEY_S = 18,
    BERYL_KEY_T = 19,
    BERYL_KEY_U = 20,
    BERYL_KEY_V = 21,
    BERYL_KEY_W = 22,
    BERYL_KEY_X = 23,
    BERYL_KEY_Y = 24,
    BERYL_KEY_Z = 25,
    BERYL_KEY_DIGIT0 = 26,
    BERYL_KEY_DIGIT1 = 27,
    BERYL_KEY_DIGIT2 = 28,
    BERYL_KEY_DIGIT3 = 29,
    BERYL_KEY_DIGIT4 = 30,
    BERYL_KEY_DIGIT5 = 31,
    BERYL_KEY_DIGIT6 = 32,
    BERYL_KEY_DIGIT7 = 33,
    BERYL_KEY_DIGIT8 = 34,
    BERYL_KEY_DIGIT9 = 35,
    BERYL_KEY_ENTER = 36,
    BERYL_KEY_ESCAPE = 37,
    BERYL_KEY_SPACE = 38,
    BERYL_KEY_TAB = 39,
    BERYL_KEY_BACKSPACE = 40,
    BERYL_KEY_DELETE = 41,
    BERYL_KEY_ARROW_UP = 42,
    BERYL_KEY_ARROW_DOWN = 43,
    BERYL_KEY_ARROW_LEFT = 44,
    BERYL_KEY_ARROW_RIGHT = 45,
    BERYL_KEY_BACK = 46,
};

enum {
    BERYL_KEY_DOWN = 0,
    BERYL_KEY_REPEAT = 1,
    BERYL_KEY_UP = 2,
};

typedef struct {
    uint32_t code;     /* BERYL_KEY_A to BERYL_KEY_BACK */
    uint32_t phase;    /* BERYL_KEY_DOWN, REPEAT or UP */
    uint32_t modifiers;
} BerylKey;

enum {
    BERYL_REQUEST_BEGIN_TEXT_ENTRY = 0,
    BERYL_REQUEST_END_TEXT_ENTRY = 1,
    BERYL_REQUEST_SHARE = 2,
    BERYL_REQUEST_HAPTIC = 3,
    BERYL_REQUEST_OPEN_URL = 4,
    BERYL_REQUEST_QUIT = 6,
    BERYL_REQUEST_COPY = 7,
    BERYL_REQUEST_PASTE = 8,
    BERYL_REQUEST_SWAP = 9,
    BERYL_REQUEST_RELOAD = 10,
};

enum {
    BERYL_WINDOW_APPKIT_VIEW = 0,
    BERYL_WINDOW_WIN32 = 1,
    BERYL_WINDOW_XLIB = 2,
    BERYL_WINDOW_WAYLAND = 3,
};

enum {
    BERYL_WHEEL_PIXELS = 0,
    BERYL_WHEEL_LINES = 1,
};

enum {
    BERYL_HAPTIC_LIGHT = 0,
    BERYL_HAPTIC_MEDIUM = 1,
};

/* Something the app asks of the platform. For BEGIN_TEXT_ENTRY, the rectangle is
 * the edited field's, in points, and one field is edited at a time. `text` is the
 * field's contents, the path to share, the URL, the text to put on the clipboard
 * (COPY), or the commit to swap to (SWAP), else NULL: UTF-8
 * the app owns, valid until the next call of beryl_client_next_request or
 * beryl_client_frame. QUIT ends the app. PASTE asks for the clipboard's text, which
 * the host gives with beryl_client_paste. SWAP stops this version of the library and
 * starts the one built from the commit; RELOAD starts this version again. A phone's
 * host never receives QUIT, COPY, PASTE, SWAP or RELOAD. */
typedef struct {
    uint32_t kind;     /* BERYL_REQUEST_ */
    uint32_t haptic;   /* BERYL_HAPTIC_, for BERYL_REQUEST_HAPTIC */
    float x;
    float y;
    float width;
    float height;
    const char *text;
} BerylRequest;

/* BERYL_INTERFACE_MAJOR << 16 | BERYL_INTERFACE_MINOR, as the library was built.
 * Takes no struct, so a host can call it before anything whose layout might differ. */
BERYL_API uint32_t beryl_interface_version(void);

/* A static JSON object, UTF-8: {"commit": "<the build's commit>", "save_format": <n>,
 * "table_format": <n>, "settings_version": <n>}. May be called before
 * beryl_client_new and after beryl_client_close. */
BERYL_API const char *beryl_build_info(void);

/* The number of threads this library started that still run. Threads the system's
 * audio and graphics frameworks start are not counted. May be called after
 * beryl_client_close. */
BERYL_API uint32_t beryl_threads_running(void);

/* Starts the app replaying config->fixture, or playing a live game when it is
 * NULL. NULL, after writing why to the error log, when config is NULL, its mode
 * names nothing, the recording cannot be read, or starting fails. */
BERYL_API BerylClient *beryl_client_new(const BerylConfig *config);

/* BERYL_STATUS_FAILED once the client has failed, else BERYL_STATUS_OK. Call it
 * after beryl_client_frame, which returns no status. */
BERYL_API uint32_t beryl_client_status(BerylClient *app);

/* The host has a surface: on iOS a CAMetalLayer, kept until beryl_client_surface_lost.
 * width and height are physical pixels; scale is pixels per point. A scale that is
 * not a positive number is taken as 1, and an inset that is negative or not a
 * number as 0. BERYL_STATUS_FAILED when native_surface is NULL or cannot be used. */
BERYL_API uint32_t beryl_client_surface(BerylClient *app, void *native_surface, uint32_t width,
                                        uint32_t height, float scale, BerylInsets safe_area);

/* A desktop host's window to draw in: for BERYL_WINDOW_APPKIT_VIEW, handle is the
 * CAMetalLayer the host made for its layer-backed view; for BERYL_WINDOW_WIN32,
 * handle is the HWND and handle2 its HINSTANCE; for BERYL_WINDOW_XLIB, handle is
 * the X11 Window XID cast to void * and handle2 the Display *, or NULL for the
 * default display; for BERYL_WINDOW_WAYLAND, handle is the struct wl_surface * and
 * handle2 the struct wl_display *. Both are kept until
 * beryl_client_surface_lost or beryl_client_close. Call it again with the surface
 * attached for a new size, scale or insets, and after beryl_client_surface_lost to
 * attach the window again. Otherwise as beryl_client_surface. BERYL_STATUS_FAILED
 * when kind names nothing, a handle it needs is NULL, or the window cannot be used. */
BERYL_API uint32_t beryl_client_surface_window(BerylClient *app, uint32_t kind, void *handle,
                                               void *handle2, uint32_t width, uint32_t height,
                                               float scale, BerylInsets insets);

/* Draws into an offscreen target of width by height pixels at one pixel per point,
 * in place of a surface, for a host or test with no view. BERYL_STATUS_FAILED when
 * there is no GPU. */
BERYL_API uint32_t beryl_client_offscreen(BerylClient *app, uint32_t width, uint32_t height);

/* The host lost its surface, or may no longer draw in it. */
BERYL_API uint32_t beryl_client_surface_lost(BerylClient *app);

/* A pointer event. Dropped before the first surface, and when its position or
 * wheel is not a finite number. */
BERYL_API void beryl_client_pointer(BerylClient *app, BerylPointer event);

/* A pointer event whose wheel_x and wheel_y are in unit: BERYL_WHEEL_PIXELS
 * (points) or BERYL_WHEEL_LINES, which the library turns into points.
 * BERYL_STATUS_FAILED for any other unit. */
BERYL_API uint32_t beryl_client_pointer_wheel(BerylClient *app, BerylPointer event, uint32_t unit);

/* A key event. Dropped before the first surface. */
BERYL_API void beryl_client_key(BerylClient *app, BerylKey event);

/* The edited field's whole new contents, UTF-8. Dropped before the first surface. */
BERYL_API uint32_t beryl_client_text(BerylClient *app, const char *utf8);

/* Characters typed or committed by an input method, UTF-8, inserted at the caret
 * of the field the library edits in place. Dropped before the first surface. */
BERYL_API uint32_t beryl_client_text_insert(BerylClient *app, const char *utf8);

/* The text an input method is composing, UTF-8, shown at the caret and not yet
 * part of the field. An empty string ends the composing. */
BERYL_API uint32_t beryl_client_text_preedit(BerylClient *app, const char *utf8);

/* The clipboard's text, UTF-8, the answer to BERYL_REQUEST_PASTE. */
BERYL_API uint32_t beryl_client_paste(BerylClient *app, const char *utf8);

/* BERYL_SUSPENDED, BERYL_RESUMED or BERYL_LOW_MEMORY. Desktop window focus
 * is BERYL_UNFOCUSED or BERYL_FOCUSED, added in interface 2.3. */
BERYL_API uint32_t beryl_client_lifecycle(BerylClient *app, uint32_t event);

/* Draws one frame if one is wanted at now_nanoseconds, the monotonic clock's time.
 * Returns when the next is wanted: now, at a time, never. */
BERYL_API BerylWake beryl_client_frame(BerylClient *app, uint64_t now_nanoseconds);

/* Writes the next thing the app asks of the platform into *out and returns true,
 * or returns false when there is none. Call after each frame until false. */
BERYL_API bool beryl_client_next_request(BerylClient *app, BerylRequest *out);

/* The bytes to pass as the next version's BerylConfig handoff: a UTF-8 JSON object
 * with no NUL at its end. Returns how many there are, and writes them into buffer
 * only when buffer is not NULL and capacity holds them all. */
BERYL_API uint32_t beryl_client_handoff(BerylClient *app, char *buffer, uint32_t capacity);

/* Ends the app; its frame log and the last settings it was asked to save are
 * written before this returns. A failed client is not freed. app is not used
 * again. */
BERYL_API void beryl_client_close(BerylClient *app);

/* The system accessibility preference. May be sent before the first surface. */
BERYL_API uint32_t beryl_client_reduce_motion(BerylClient *app, bool reduced);

/* The operating system's preferred language as a BCP 47 language tag (such as
 * "fr-CA" or "ja"), UTF-8. May be called before or after the first surface; NULL
 * is ignored. When the player has no saved Locale, the client picks the matching
 * language if it is one of the six, else English. */
BERYL_API uint32_t beryl_client_language(BerylClient *app, const char *tag);

/* Optional desktop functions, added in interface 2.3. */

typedef struct {
    uint32_t width;
    uint32_t height;
    bool fullscreen;
} BerylWindowSettings;

typedef struct {
    float dead_zone;
    float hysteresis;
    uint64_t repeat_delay_ms;
    uint64_t repeat_interval_ms;
} BerylPadTuning;

enum {
    BERYL_PAD_CONNECTED = 0,
    BERYL_PAD_DISCONNECTED = 1,
    BERYL_PAD_BUTTON_DOWN = 2,
    BERYL_PAD_BUTTON_UP = 3,
    BERYL_PAD_DIRECTION = 4,
    BERYL_PAD_SCROLL = 5,
};

enum {
    BERYL_PAD_BUTTON_SOUTH = 0,
    BERYL_PAD_BUTTON_EAST = 1,
    BERYL_PAD_BUTTON_WEST = 2,
    BERYL_PAD_BUTTON_NORTH = 3,
    BERYL_PAD_BUTTON_LEFT_SHOULDER = 4,
    BERYL_PAD_BUTTON_RIGHT_SHOULDER = 5,
    BERYL_PAD_BUTTON_LEFT_TRIGGER = 6,
    BERYL_PAD_BUTTON_RIGHT_TRIGGER = 7,
    BERYL_PAD_BUTTON_START = 8,
    BERYL_PAD_BUTTON_SELECT = 9,
    BERYL_PAD_BUTTON_DPAD_UP = 10,
    BERYL_PAD_BUTTON_DPAD_DOWN = 11,
    BERYL_PAD_BUTTON_DPAD_LEFT = 12,
    BERYL_PAD_BUTTON_DPAD_RIGHT = 13,
    BERYL_PAD_BUTTON_LEFT_STICK = 14,
    BERYL_PAD_BUTTON_RIGHT_STICK = 15,
};

enum {
    BERYL_PAD_STICK_DPAD = 0,
    BERYL_PAD_STICK_LEFT = 1,
};

enum {
    BERYL_PAD_DIRECTION_UP = 0,
    BERYL_PAD_DIRECTION_DOWN = 1,
    BERYL_PAD_DIRECTION_LEFT = 2,
    BERYL_PAD_DIRECTION_RIGHT = 3,
};

enum {
    BERYL_PAD_PHASE_DOWN = 0,
    BERYL_PAD_PHASE_REPEAT = 1,
    BERYL_PAD_PHASE_UP = 2,
};

/* Unused fields are zero. For button events, control is a BERYL_PAD_BUTTON_.
 * For directions, control is a BERYL_PAD_DIRECTION_, and stick and phase are
 * BERYL_PAD_STICK_ and BERYL_PAD_PHASE_ values. Scroll uses points alone. */
typedef struct {
    uint32_t kind;
    uint32_t control;
    uint32_t stick;
    uint32_t phase;
    float points;
} BerylPadEvent;

/* Starts the desktop client, applying the UTF-8 system language (or NULL)
 * before settings and startup services. For an installed version, it can
 * start a crash monitor by invoking the host again with --crash-monitor. */
BERYL_API BerylClient *beryl_client_new_with_language(const BerylConfig *config, const char *language);

/* The latest startup or surface error on this thread, as UTF-8, or NULL. The
 * pointer is valid until the next startup or surface call on this thread. */
BERYL_API const char *beryl_client_start_error(void);

/* Reads the current window settings, including before attaching a surface.
 * The windowed size is in logical points even when fullscreen is selected. */
BERYL_API uint32_t beryl_client_window_settings(BerylClient *app, BerylWindowSettings *out);

/* A fullscreen shortcut or a settled, player-resized window. */
BERYL_API uint32_t beryl_client_fullscreen(BerylClient *app, bool fullscreen);
BERYL_API uint32_t beryl_client_window_size(BerylClient *app, uint32_t width, uint32_t height);

/* The window moved to a display with a different refresh rate. */
BERYL_API uint32_t beryl_client_display_hz(BerylClient *app, float hz);

/* The desktop host applies the library's tuning before sending pad events. */
BERYL_API uint32_t beryl_client_pad_tuning(BerylClient *app, BerylPadTuning *out);
BERYL_API uint32_t beryl_client_pad(BerylClient *app, BerylPadEvent event);

/* Runs the crash monitor to completion in the child process, without a client
 * or window. socket is a NUL-terminated UTF-8 path. */
BERYL_API uint32_t beryl_crash_monitor(const char *socket);

/* Optional since 2.4. Draws as beryl_client_frame, using the desktop window's
 * actual fullscreen state to apply the saved render scale. The window surface
 * stays at the size and display scale given to beryl_client_surface_window. */
BERYL_API BerylWake beryl_client_frame_window(BerylClient *app, uint64_t now_nanoseconds,
                                             bool fullscreen);

#endif
