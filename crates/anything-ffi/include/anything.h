#ifndef ANYTHING_FFI_H
#define ANYTHING_FFI_H

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Generates a fresh Ed25519 device identity and returns a heap-allocated JSON string:
 * { "device_id", "fingerprint_hex", "fingerprint_short", "public_key_hex" }.
 * Caller must free via anything_free_string().
 */
char *anything_generate_identity_json(void);

/**
 * Parses and validates an "anything://pair?..." URI into JSON, or returns NULL on invalid input.
 * Caller must free via anything_free_string().
 */
char *anything_parse_pairing_uri_json(const char *uri);

/**
 * Sanitizes an untrusted relative file path; returns canonical safe path or NULL if unsafe.
 * Caller must free via anything_free_string().
 */
char *anything_sanitize_relative_path(const char *raw);

/**
 * Frees any string returned by the functions above.
 */
void anything_free_string(char *ptr);

#ifdef __cplusplus
}
#endif

#endif /* ANYTHING_FFI_H */
