#include <jni.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

extern char *vd_call(const char *);
extern int32_t vd_cancel(const char *);
extern void vd_free(char *);

static char *copy(JNIEnv *env, jbyteArray input, size_t *size) {
    jsize n = (*env)->GetArrayLength(env, input);
    *size = (size_t)n + 1;
    char *buf = calloc(*size, 1);
    if (buf) (*env)->GetByteArrayRegion(env, input, 0, n, (jbyte *)buf);
    return buf;
}

JNIEXPORT jbyteArray JNICALL
Java_org_veildraft_android_Core_call(JNIEnv *env, jobject self, jbyteArray input) {
    size_t n;
    char *buf = copy(env, input, &n);
    if (!buf) return NULL;
    char *out = vd_call(buf);
    for (volatile char *p = buf; n; --n) *p++ = 0;
    free(buf);
    if (!out) return NULL;
    size_t len = strlen(out);
    jbyteArray bytes = len <= INT32_MAX ? (*env)->NewByteArray(env, (jsize)len) : NULL;
    if (bytes) (*env)->SetByteArrayRegion(env, bytes, 0, (jsize)len, (jbyte *)out);
    vd_free(out);
    return bytes;
}

JNIEXPORT jint JNICALL
Java_org_veildraft_android_Core_cancel(JNIEnv *env, jobject self, jbyteArray input) {
    size_t n;
    char *buf = copy(env, input, &n);
    if (!buf) return -1;
    int result = vd_cancel(buf);
    free(buf);
    return result;
}
