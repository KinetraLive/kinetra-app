/*
 * Kinetra's DeckLink shim: the few DeckLink API calls Kinetra makes, behind a small C ABI for
 * Rust (src/decklink/ffi.rs mirrors this file). Copyright Rørvik Medieteknikk, AGPL-3.0-only
 * (see LICENSE and LICENSE-EXCEPTION.md "Blackmagic Design DeckLink").
 *
 * Everything is loaded at run time from Blackmagic Desktop Video (Windows: COM; macOS: the
 * DeckLinkAPI framework; Linux: libDeckLinkAPI.so, through the SDK's dispatch file). Without it
 * every call returns KDL_E_MISSING and nothing else happens.
 *
 * Threads: device calls may come from any thread. A port's calls (acquire, schedule, start,
 * buffered, reference, close) come from the one thread that opened it. Callbacks run on the
 * driver's threads; none runs after kdl_close / kdl_watch_stop has returned.
 */
#ifndef KINETRA_DECKLINK_SHIM_H
#define KINETRA_DECKLINK_SHIM_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define KDL_OK 0
/* Blackmagic Desktop Video (the DeckLink API) isn't installed. */
#define KDL_E_MISSING (-1)
/* No such device, or it has no output. */
#define KDL_E_NOT_FOUND (-2)
/* The device can't play this mode or keying. */
#define KDL_E_UNSUPPORTED (-3)
/* Another failure; the error text says which call. */
#define KDL_E_FAILED (-4)
/* No free frame (every pooled frame is queued on the card). */
#define KDL_E_BUSY (-5)

#define KDL_ID_MAX 64
#define KDL_NAME_MAX 256

/* Frame completion results (BMDOutputFrameCompletionResult). */
#define KDL_COMPLETED 0
#define KDL_LATE 1
#define KDL_DROPPED 2
#define KDL_FLUSHED 3

/* Reference (genlock) status. */
#define KDL_REF_NONE 0
#define KDL_REF_LOCKED 1
#define KDL_REF_NOT_LOCKED 2

/* Keying. */
#define KDL_KEY_NONE 0
#define KDL_KEY_EXTERNAL 1
#define KDL_KEY_INTERNAL 2

typedef struct kdl_device {
    /* Stable across restarts when the card has a persistent id ("p…"), else its place
     * ("t…" topological id + sub-device, "i…" index). */
    char id[KDL_ID_MAX];
    char name[KDL_NAME_MAX];
    char model[KDL_NAME_MAX];
    int32_t internal_keying;
    int32_t external_keying;
} kdl_device;

typedef struct kdl_port kdl_port;
typedef struct kdl_watch kdl_watch;

typedef void (*kdl_completed_fn)(void *ctx, int32_t result);
typedef void (*kdl_changed_fn)(void *ctx);

/* The DeckLink API's version as "12.4.1" into `out` (NUL-terminated). */
int32_t kdl_api_version(char *out, int32_t cap);

/* Devices that can play out, up to `cap` of them into `out`. For each device d and mode code
 * i < n_codes: fill_ok[d * n_codes + i] / key_ok[...] = 1 when it plays that mode in 8-bit BGRA
 * without / with its keyer. Returns the number of devices or an error. */
int32_t kdl_list(kdl_device *out, int32_t cap, const uint32_t *codes, int32_t n_codes,
                 uint8_t *fill_ok, uint8_t *key_ok);

/* Opens a device's output in `mode` (a BMDDisplayMode code) with the keyer as `keying`
 * (KDL_KEY_*, level 0-255 for internal keying) and up to `frames_max` pooled frames.
 * `upper_first`: 1 when the mode's first field is the upper one (interlaced), else 0.
 * `completed` is called for every frame the card is done with. On failure `err` holds why. */
int32_t kdl_open(const char *id, uint32_t mode, int32_t keying, uint8_t level, int32_t frames_max,
                 kdl_completed_fn completed, void *ctx, kdl_port **out, int32_t *width,
                 int32_t *height, int32_t *upper_first, char *err, int32_t err_cap);

/* A free pooled frame, held by the caller until kdl_release: its handle, bytes and row bytes.
 * KDL_E_BUSY when every frame is held or queued. */
int32_t kdl_acquire(kdl_port *p, void **frame, uint8_t **data, int32_t *row_bytes);
/* Schedules a held frame right after the previous one. A frame may be scheduled again (a repeat);
 * it is free once released and every scheduling of it has completed. */
int32_t kdl_schedule(kdl_port *p, void *frame);
/* The caller is done with a held frame. */
void kdl_release(kdl_port *p, void *frame);
/* After an underrun: the next frame goes `ahead` frames past the card's playback position. */
int32_t kdl_resync(kdl_port *p, int32_t ahead);
/* Starts playback (after the pre-roll is scheduled). */
int32_t kdl_start(kdl_port *p);
/* Frames queued on the card. */
int32_t kdl_buffered(kdl_port *p, uint32_t *n);
/* KDL_REF_*. */
int32_t kdl_reference(kdl_port *p);
/* Stops playback, turns the keyer and output off and frees everything. No callback after it. */
void kdl_close(kdl_port *p);

/* Device arrival / removal notifications. */
int32_t kdl_watch_start(kdl_changed_fn changed, void *ctx, kdl_watch **out);
void kdl_watch_stop(kdl_watch *w);

#ifdef __cplusplus
}
#endif

#endif
