#include "wiretype.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int report_error(const char *operation, int32_t status,
                        WireTypeBuffer error) {
  fprintf(stderr, "%s failed with status %d", operation, status);
  if (error.data != NULL && error.length > 0) {
    fputs(": ", stderr);
    fwrite(error.data, 1, error.length, stderr);
    wiretype_buffer_free(error);
  }
  fputc('\n', stderr);
  return status == 0 ? 1 : status;
}

static int buffer_contains(WireTypeBuffer buffer, const char *needle) {
  const size_t needle_length = strlen(needle);
  if (needle_length == 0) {
    return 1;
  }
  if (buffer.data == NULL || needle_length > buffer.length) {
    return 0;
  }
  for (size_t index = 0; index + needle_length <= buffer.length; ++index) {
    if (memcmp(buffer.data + index, needle, needle_length) == 0) {
      return 1;
    }
  }
  return 0;
}

int main(int argc, char **argv) {
  if (argc != 3) {
    fprintf(stderr,
            "usage: ffi_extended_smoke RUNTIME_DICTIONARY STORE_DIRECTORY\n");
    return 64;
  }

  WireTypeBuffer output = {0};
  WireTypeBuffer error = {0};
  int32_t status = wiretype_dictionary_active_path_json(
      argv[2], argv[1], &output, &error);
  if (status != WIRETYPE_STATUS_OK) {
    return report_error("resolve bundled dictionary", status, error);
  }
  if (!buffer_contains(output, "wiretype-v1.wtd")) {
    fprintf(stderr, "fallback dictionary path was not returned\n");
    wiretype_buffer_free(output);
    return 65;
  }
  wiretype_buffer_free(output);

  output = (WireTypeBuffer){0};
  error = (WireTypeBuffer){0};
  status = wiretype_dictionary_install_json(argv[2], argv[1], &output, &error);
  if (status != WIRETYPE_STATUS_OK) {
    return report_error("install dictionary", status, error);
  }
  if (!buffer_contains(output, "\"sha256\"") ||
      !buffer_contains(output, "\"candidate_count\"")) {
    fprintf(stderr, "dictionary install result is incomplete\n");
    wiretype_buffer_free(output);
    return 66;
  }
  wiretype_buffer_free(output);

  output = (WireTypeBuffer){0};
  error = (WireTypeBuffer){0};
  status = wiretype_dictionary_active_path_json(
      argv[2], argv[1], &output, &error);
  if (status != WIRETYPE_STATUS_OK) {
    return report_error("resolve installed dictionary", status, error);
  }
  if (!buffer_contains(output, "wiretype-") ||
      !buffer_contains(output, ".wtd")) {
    fprintf(stderr, "managed dictionary path was not returned\n");
    wiretype_buffer_free(output);
    return 67;
  }
  wiretype_buffer_free(output);

  WireTypeEngine *engine = NULL;
  error = (WireTypeBuffer){0};
  status = wiretype_engine_create(argv[1], NULL, &engine, &error);
  if (status != WIRETYPE_STATUS_OK) {
    return report_error("create engine", status, error);
  }

  const char text_json[] = "\"\xE4\xB8\x80\"";
  output = (WireTypeBuffer){0};
  error = (WireTypeBuffer){0};
  status = wiretype_engine_system_candidates_for_text_json(
      engine, (const uint8_t *)text_json, strlen(text_json), &output, &error);
  if (status != WIRETYPE_STATUS_OK) {
    wiretype_engine_destroy(engine);
    return report_error("query system encodings", status, error);
  }
  if (!buffer_contains(output, "\xE4\xB8\x80") ||
      buffer_contains(output, "\"source\":\"user\"")) {
    fprintf(stderr, "system encoding query returned unexpected candidates\n");
    wiretype_buffer_free(output);
    wiretype_engine_destroy(engine);
    return 68;
  }
  wiretype_buffer_free(output);
  wiretype_engine_destroy(engine);

  output = (WireTypeBuffer){0};
  error = (WireTypeBuffer){0};
  status = wiretype_dictionary_rollback_json(argv[2], &output, &error);
  if (status != WIRETYPE_STATUS_ERROR || error.data == NULL) {
    fprintf(stderr, "first-install rollback did not fail safely\n");
    if (output.data != NULL) {
      wiretype_buffer_free(output);
    }
    if (error.data != NULL) {
      wiretype_buffer_free(error);
    }
    return 69;
  }
  wiretype_buffer_free(error);

  puts("extended WireType C ABI smoke test passed");
  return 0;
}
