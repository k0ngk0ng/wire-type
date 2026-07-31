#include "wiretype.h"

#include <stdio.h>
#include <string.h>

static int report_error(int32_t status, WireTypeBuffer error) {
  if (error.data != NULL && error.length > 0) {
    fwrite(error.data, 1, error.length, stderr);
    fputc('\n', stderr);
    wiretype_buffer_free(error);
  }
  return status;
}

int main(int argc, char **argv) {
  if (argc != 2) {
    fprintf(stderr, "usage: ffi_smoke RUNTIME_DICTIONARY\n");
    return 64;
  }
  if (wiretype_abi_version() != WIRETYPE_ABI_VERSION) {
    fprintf(stderr, "ABI version mismatch\n");
    return 65;
  }

  WireTypeEngine *engine = NULL;
  WireTypeBuffer error = {0};
  int32_t status = wiretype_engine_create(argv[1], NULL, &engine, &error);
  if (status != WIRETYPE_STATUS_OK) {
    return report_error(status, error);
  }

  WireTypeSession *session = NULL;
  status = wiretype_session_create(engine, NULL, 0, &session, &error);
  if (status != WIRETYPE_STATUS_OK) {
    wiretype_engine_destroy(engine);
    return report_error(status, error);
  }

  const char *event = "{\"type\":\"key\",\"event\":{\"key\":{\"character\":\"y\"}}}";
  WireTypeBuffer update = {0};
  status = wiretype_session_handle_json(
      session, (const uint8_t *)event, strlen(event), &update, &error);
  if (status == WIRETYPE_STATUS_OK) {
    fwrite(update.data, 1, update.length, stdout);
    fputc('\n', stdout);
    wiretype_buffer_free(update);
  }

  wiretype_session_destroy(session);
  wiretype_engine_destroy(engine);
  return status == WIRETYPE_STATUS_OK ? 0 : report_error(status, error);
}
