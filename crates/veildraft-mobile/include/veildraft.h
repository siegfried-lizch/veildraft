#ifndef VEILDRAFT_H
#define VEILDRAFT_H
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
/* NUL-terminated UTF-8. Call synchronously on a worker thread.
 * First call { "v":1, "id":"1", "cmd":"mobile_init", "params":{
 *   "platform":"ios", "dataDir":"...", "cacheDir":"...", "nerAssetDir":null } }
 * Use existing, separate, canonical private directories. Stage one file
 * under cacheDir/inbox. Results echo v and id with {ok,data} or {ok,error}.
 * Without deviceMasterKeyHex, mappings are session-only. For persistence
 * pass 32 random bytes as 64 hex digits from private device storage.
 * Erase the caller-owned request after return. Free each result once. */
char *vd_call(const char *json);
/* Concurrent. 1 signalled, 0 no running task, -1 null or invalid UTF-8. */
int32_t vd_cancel(const char *task_id);
/* Accepts NULL or the unmodified pointer returned by vd_call. */
void vd_free(char *result);
/* Borrowed constant. Do not free. */
const char *vd_version(void);
#ifdef __cplusplus
}
#endif
#endif
