#ifndef WIRETYPE_H
#define WIRETYPE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define WIRETYPE_ABI_VERSION 1u
#define WIRETYPE_STATUS_OK 0
#define WIRETYPE_STATUS_INVALID_ARGUMENT 1
#define WIRETYPE_STATUS_ERROR 2
#define WIRETYPE_STATUS_PANIC 255

typedef struct WireTypeEngine WireTypeEngine;
typedef struct WireTypeSession WireTypeSession;

typedef struct WireTypeBuffer {
  uint8_t *data;
  size_t length;
  size_t capacity;
} WireTypeBuffer;

uint32_t wiretype_abi_version(void);

int32_t wiretype_engine_create(const char *dictionary_path,
                               const char *user_data_path,
                               WireTypeEngine **out_engine,
                               WireTypeBuffer *out_error);
void wiretype_engine_destroy(WireTypeEngine *engine);

int32_t wiretype_session_create(const WireTypeEngine *engine,
                                const uint8_t *settings_json,
                                size_t settings_length,
                                WireTypeSession **out_session,
                                WireTypeBuffer *out_error);
void wiretype_session_destroy(WireTypeSession *session);

int32_t wiretype_session_handle_json(const WireTypeSession *session,
                                     const uint8_t *event_json,
                                     size_t event_length,
                                     WireTypeBuffer *out_update,
                                     WireTypeBuffer *out_error);
int32_t wiretype_session_snapshot_json(const WireTypeSession *session,
                                       WireTypeBuffer *out_update,
                                       WireTypeBuffer *out_error);

int32_t wiretype_settings_load_json(const char *settings_path,
                                    WireTypeBuffer *out_json,
                                    WireTypeBuffer *out_error);
int32_t wiretype_settings_save_json(const char *settings_path,
                                    const uint8_t *settings_json,
                                    size_t settings_length,
                                    WireTypeBuffer *out_json,
                                    WireTypeBuffer *out_error);
int32_t wiretype_settings_reset_json(const char *settings_path,
                                     WireTypeBuffer *out_json,
                                     WireTypeBuffer *out_error);
int32_t wiretype_dictionary_active_path_json(const char *store_root,
                                             const char *bundled_path,
                                             WireTypeBuffer *out_json,
                                             WireTypeBuffer *out_error);
int32_t wiretype_dictionary_install_json(const char *store_root,
                                         const char *source_path,
                                         WireTypeBuffer *out_json,
                                         WireTypeBuffer *out_error);
int32_t wiretype_dictionary_rollback_json(const char *store_root,
                                          WireTypeBuffer *out_json,
                                          WireTypeBuffer *out_error);

int32_t wiretype_engine_user_data_warning_json(const WireTypeEngine *engine,
                                               WireTypeBuffer *out_json,
                                               WireTypeBuffer *out_error);
int32_t wiretype_engine_user_export_json(const WireTypeEngine *engine,
                                         WireTypeBuffer *out_json,
                                         WireTypeBuffer *out_error);
int32_t wiretype_engine_system_candidates_for_text_json(
    const WireTypeEngine *engine,
    const uint8_t *text_json,
    size_t text_length,
    WireTypeBuffer *out_json,
    WireTypeBuffer *out_error);
int32_t wiretype_engine_user_import_json(const WireTypeEngine *engine,
                                         const uint8_t *input_json,
                                         size_t input_length,
                                         WireTypeBuffer *out_error);
int32_t wiretype_engine_user_phrase_upsert_json(const WireTypeEngine *engine,
                                                const uint8_t *phrase_json,
                                                size_t phrase_length,
                                                WireTypeBuffer *out_error);
int32_t wiretype_engine_user_phrase_delete_json(const WireTypeEngine *engine,
                                                const uint8_t *phrase_json,
                                                size_t phrase_length,
                                                WireTypeBuffer *out_error);
int32_t wiretype_engine_user_suppress_json(const WireTypeEngine *engine,
                                           const uint8_t *text_json,
                                           size_t text_length,
                                           WireTypeBuffer *out_error);
int32_t wiretype_engine_user_restore_json(const WireTypeEngine *engine,
                                          const uint8_t *text_json,
                                          size_t text_length,
                                          WireTypeBuffer *out_error);
int32_t wiretype_engine_user_clear(const WireTypeEngine *engine,
                                   WireTypeBuffer *out_error);
int32_t wiretype_engine_user_clear_learning(const WireTypeEngine *engine,
                                            WireTypeBuffer *out_error);
int32_t wiretype_engine_user_flush(const WireTypeEngine *engine,
                                   uint64_t timeout_ms,
                                   WireTypeBuffer *out_error);
int32_t wiretype_engine_write_diagnostics_json(
    const WireTypeEngine *engine,
    const uint8_t *request_json,
    size_t request_length,
    WireTypeBuffer *out_json,
    WireTypeBuffer *out_error);

void wiretype_buffer_free(WireTypeBuffer buffer);

#ifdef __cplusplus
}
#endif

#endif
