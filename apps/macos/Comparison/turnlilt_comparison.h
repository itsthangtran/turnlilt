// Thin C ABI of core/crates/turnlilt-bindings/src/comparison.rs (feature `comparison`).
// run.sh lists this after the generated UniFFI header in one module, which supplies RustBuffer.
#pragma once
#include <stdbool.h>
#include <stdint.h>

typedef struct TurnliltCmpCore TurnliltCmpCore;

typedef struct {
    bool keep_suggestions_floating;
    uint64_t revision;
} TurnliltCmpState;

// Rust-owned; release with turnlilt_cmp_error_free.
typedef struct {
    char *_Nullable code;
    char *_Nullable request_id;
} TurnliltCmpError;

// Each returns 0 on success, otherwise fills out_error.
int32_t turnlilt_cmp_open(const char *_Nonnull profile_dir,
                          TurnliltCmpCore *_Nullable *_Nonnull out_core,
                          TurnliltCmpError *_Nonnull out_error);
int32_t turnlilt_cmp_preferences(const TurnliltCmpCore *_Nullable core,
                                 TurnliltCmpState *_Nonnull out_state,
                                 TurnliltCmpError *_Nonnull out_error);
int32_t turnlilt_cmp_set_keep_suggestions_floating(const TurnliltCmpCore *_Nullable core,
                                                   const char *_Nonnull request_id, bool value,
                                                   TurnliltCmpState *_Nonnull out_state,
                                                   TurnliltCmpError *_Nonnull out_error);
void turnlilt_cmp_close(TurnliltCmpCore *_Nullable core);
void turnlilt_cmp_error_free(TurnliltCmpError *_Nullable error);

TurnliltCmpState turnlilt_cmp_echo(TurnliltCmpState state);
int32_t turnlilt_cmp_uniffi_echo(RustBuffer buffer, RustBuffer *_Nonnull out);
