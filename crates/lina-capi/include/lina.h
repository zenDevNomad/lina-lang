/*
 * lina.h: the C ABI of Lina, a data transformation engine.
 *
 * Written by hand; `cargo test -p lina-capi --test header` fails when this
 * file and the Rust exports in crates/lina-capi/src/lib.rs disagree.
 *
 * OWNERSHIP
 *   - Handles (LinaEngine, LinaScript, LinaResult, LinaError, LinaCancel)
 *     are opaque. Each one returned to you is yours: release it exactly
 *     once with its lina_*_free function. Every free function accepts NULL.
 *   - Strings and byte buffers returned by accessors are borrowed from the
 *     handle they come from. They stay valid, unchanged, until that handle
 *     is freed. Copy them if you need them longer.
 *   - Everything you pass in (sources, inputs, options, strings) is only
 *     read during the call; Lina copies what it keeps.
 *   - Strings are NUL-terminated UTF-8, in and out.
 *   - Using a handle after freeing it, freeing it twice, or passing a
 *     pointer that is not a live handle of the expected type is undefined
 *     behaviour: Lina cannot tell such a pointer from a live handle.
 *     Neither can it check that a buffer holds the length passed with it.
 *
 * ERRORS
 *   Functions that can fail take a trailing `LinaError **error`. On
 *   success they set *error to NULL; on failure they return NULL and set
 *   *error to a new error, which you must free with lina_error_free. Pass
 *   NULL for `error` to ignore the details. Error codes are stable:
 *     LP...  syntax errors            LC...  compile errors
 *     LR...  runtime errors (LR010 a limit was exceeded, LR011 cancelled
 *            or timed out)
 *     LI001  a file could not be read
 *     LI090  an invalid argument (NULL, out of range, not UTF-8)
 *     LI091  an invalid run option (unknown time zone, bad struct size)
 *     LI093  a compiled program from another Lina version, or damaged
 *     LI094  a script that has no binary form (lina_script_serialize)
 *     LI099  Lina panicked; a bug in Lina. The process stays usable.
 *   No function unwinds into the caller.
 *
 * THREADS
 *   A LinaEngine may compile from many threads at once. A LinaScript is
 *   immutable: lina_script_run may be called on one script from any number
 *   of threads concurrently. Results and errors may move between threads
 *   but must not be freed while another thread reads them.
 *   lina_cancel_cancel may be called from any thread at any time.
 *   Do not free a handle while another call is using it.
 */
#ifndef LINA_H
#define LINA_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The ABI version; see lina_abi_version. */
#define LINA_ABI_VERSION 2

/* LinaRunOptions.flags */
#define LINA_RUN_FIXED_CLOCK 1u /* use fixed_clock_ms as now() */
#define LINA_RUN_UNTRUSTED 4u /* grant the script no host privileges */
#define LINA_RUN_RANDOM_SEED 2u /* use random_seed for random, randomInt, uuid */

/*
 * The media type of native values. An input with this media type holds a
 * value in Lina's native value encoding instead of a data format, and
 * lina_script_run_value (and lina_script_run for a script whose output is
 * application/java) returns results in it. The encoding is described in
 * docs/hosts.md ("Native values").
 */
#define LINA_VALUE_MEDIA_TYPE "application/vnd.lina.value"

/* Results of lina_script_run_stream. */
#define LINA_RUN_STREAMED 1     /* the payload was read record by record */
#define LINA_RUN_MATERIALIZED 0 /* the payload was read whole first */

/* Log levels passed to a LinaLogFn. */
#define LINA_LOG_DEBUG 0
#define LINA_LOG_INFO 1
#define LINA_LOG_WARN 2
#define LINA_LOG_ERROR 3

typedef struct LinaEngine LinaEngine;
typedef struct LinaScript LinaScript;
typedef struct LinaResult LinaResult;
typedef struct LinaError LinaError;
typedef struct LinaCancel LinaCancel;

/* One input of a run. */
typedef struct LinaInput {
    /* The name the script uses, such as "payload", "vars" or "headers". */
    const char *name;
    /* The input's bytes; may be NULL when len is 0. */
    const uint8_t *bytes;
    size_t len;
    /* The media type, such as "application/json"; NULL to rely on the
     * script's `input` directive. A declared media type wins. */
    const char *mime;
} LinaInput;

/*
 * Receives `log` output of a script: the level (LINA_LOG_*), the prefix,
 * the logged value written in the Lina format, and log_user_data.
 * Called synchronously on the thread running lina_script_run, before that
 * call returns. The strings are valid only during the callback. It must
 * not unwind (no C++ exceptions, no longjmp) and must not free the script.
 */
typedef void (*LinaLogFn)(int32_t level, const char *prefix, const char *text,
                          void *user_data);

/*
 * Reads up to capacity bytes of an input into buffer. Returns the number
 * of bytes read, 0 at the end of the input, or a negative number on an
 * error (the run then fails). Called on the thread running the script. It
 * must not unwind.
 */
typedef intptr_t (*LinaReadFn)(void *user_data, uint8_t *buffer, size_t capacity);

/*
 * Writes len bytes of output. Returns 0 on success, anything else on an
 * error (the run then fails). The bytes are valid only during the call.
 * It must not unwind.
 */
typedef int32_t (*LinaWriteFn)(void *user_data, const uint8_t *bytes, size_t len);

/* An input read through a callback. */
typedef struct LinaReader {
    const char *name;   /* the name the script uses, such as "payload" */
    LinaReadFn read;
    void *user_data;    /* passed to read */
    const char *mime;   /* NULL to rely on the script's `input` directive */
} LinaReader;

/* A property for prop(name) and props(). */
typedef struct LinaProperty {
    const char *name;
    const char *value;
} LinaProperty;

/*
 * Looks up a property that LinaRunOptions.properties does not have.
 * Returns its value (NUL-terminated UTF-8), or NULL when there is none. The
 * string must stay valid until the run returns; Lina copies it at once.
 * Called on the thread running the script. It must not unwind.
 */
typedef const char *(*LinaPropertyFn)(void *user_data, const char *name);

/* What a LinaModuleFn returned, written to its kind argument. */
#define LINA_MODULE_DEFAULT 0 /* Lina source */
#define LINA_MODULE_ERROR 2   /* a message that fails the import */

/*
 * Finds the source of the module `path` ("acme::billing::Fees") a script
 * imports. Returns NUL-terminated UTF-8 source, or NULL when the host has
 * no such module. *kind is LINA_MODULE_DEFAULT on entry; set it to
 * LINA_MODULE_ERROR when the text is an error message. The
 * text must stay valid until the compilation returns; Lina copies it at
 * once. Called on whichever thread compiles with the engine. It must not
 * unwind.
 */
typedef const char *(*LinaModuleFn)(void *user_data, const char *path, int32_t *kind);

/*
 * Options of one run. Initialise with lina_run_options_init, then set the
 * fields you need. For every limit, 0 means Lina's default.
 */
typedef struct LinaRunOptions {
    uint32_t size;               /* sizeof(LinaRunOptions); set by init */
    uint32_t flags;              /* the LINA_RUN_* flags above */
    uint64_t max_call_depth;     /* nested calls; default 10000 */
    uint64_t max_steps;          /* evaluation steps; default unlimited */
    uint64_t max_string_bytes;   /* longest built string; default 256 MiB */
    uint64_t max_collection_len; /* largest array or object; default 1e8 */
    uint64_t timeout_ms;         /* wall-clock limit; default none */
    int64_t fixed_clock_ms;      /* epoch millis, with LINA_RUN_FIXED_CLOCK */
    uint64_t random_seed;        /* with LINA_RUN_RANDOM_SEED */
    /* An IANA zone ("Europe/Vienna"), an offset ("+02:00"), "UTC" or
     * "system". NULL means UTC. */
    const char *time_zone;
    LinaLogFn log;               /* NULL discards log output */
    void *log_user_data;         /* passed to log */
    const LinaCancel *cancel;    /* NULL: the run cannot be cancelled */
    const LinaProperty *properties; /* property_count properties for prop() */
    size_t property_count;
    LinaPropertyFn property;     /* NULL: no other properties */
    void *property_user_data;    /* passed to property */
    uint64_t max_output_bytes;   /* most output bytes; default unlimited */
    uint64_t max_json_depth;     /* deepest JSON nesting read; default 1000 */
    uint64_t max_memory_bytes;   /* most heap bytes a run holds; default unlimited */
} LinaRunOptions;

/* The Lina version, such as "0.1.0". A static string. */
const char *lina_version(void);

/* LINA_ABI_VERSION of the loaded library. Check it against the header. */
uint32_t lina_abi_version(void);

/* Fills *options with the defaults and sets options->size. */
void lina_run_options_init(LinaRunOptions *options);

/*
 * Creates an engine. module_roots holds root_count directories scripts may
 * import modules from (module a::b::C is the file a/b/C.lina under a root; nothing outside the roots can be read). With root_count 0 (and
 * module_roots NULL) scripts can import only the standard library.
 * Returns NULL on failure. Free with lina_engine_free.
 */
LinaEngine *lina_engine_new(const char *const *module_roots, size_t root_count,
                            LinaError **error);

/*
 * Adds a callback that resolves the modules scripts import by name, asked
 * after the bundled standard library and before the module roots; earlier
 * callbacks are asked first. No other thread may use the engine during the
 * call; the callback and user_data must stay usable while the engine
 * compiles. Returns 0, or -1 with *error set.
 */
int32_t lina_engine_add_module_resolver(LinaEngine *engine, LinaModuleFn resolve,
                                        void *user_data, LinaError **error);

/* Releases an engine. Scripts compiled with it stay valid. */
void lina_engine_free(LinaEngine *engine);

/*
 * Compiles source_len bytes of UTF-8 Lina source. name may be NULL
 * ("main"). When options is not NULL, the timeout_ms, max_memory_bytes
 * and cancel fields apply to this compilation. Returns NULL on failure.
 * Free the script with lina_script_free.
 */
LinaScript *lina_engine_compile(const LinaEngine *engine, const uint8_t *source,
                                size_t source_len, const char *name,
                                const LinaRunOptions *options, LinaError **error);

/* The media type the script writes, such as "application/json" (the
 * default without an `output` directive). Owned by the script. */
const char *lina_script_output_media_type(const LinaScript *script);

/* The number of inputs the script declares or refers to. */
size_t lina_script_input_count(const LinaScript *script);

/* The name of input index, or NULL if out of range. Owned by the script. */
const char *lina_script_input_name(const LinaScript *script, size_t index);

/* The media type input index declares, or NULL. Owned by the script. */
const char *lina_script_input_media_type(const LinaScript *script, size_t index);

/*
 * Runs a script on input_count inputs (inputs may be NULL when the count
 * is 0). options may be NULL for the defaults. Returns the result, or NULL
 * with *error set. Thread-safe for concurrent runs of one script. A script
 * whose output is application/java returns a native value (media type
 * LINA_VALUE_MEDIA_TYPE). Free the result with lina_result_free.
 */
LinaResult *lina_script_run(const LinaScript *script, const LinaInput *inputs,
                            size_t input_count, const LinaRunOptions *options,
                            LinaError **error);

/*
 * What a run did, filled by lina_script_run_with_stats. Initialise with
 * lina_run_stats_init. Later versions append fields and fill only those
 * size covers. Times are in microseconds.
 */
typedef struct LinaRunStats {
    uint32_t size;       /* sizeof(LinaRunStats); set by init */
    uint64_t steps;      /* evaluation steps (what max_steps bounds) */
    uint64_t peak_depth; /* deepest call nesting (what max_call_depth bounds) */
    uint64_t read_us;    /* reading the inputs in their formats */
    uint64_t eval_us;    /* evaluating the script */
    uint64_t write_us;   /* writing the output in its format */
    uint64_t elapsed_us; /* the whole run */
} LinaRunStats;

/* Fills *stats with zeros and sets stats->size. */
void lina_run_stats_init(LinaRunStats *stats);

/*
 * Runs a script as lina_script_run does and stores what the run did in
 * *stats, also when the run fails (then with what it did up to the
 * failure). stats may be NULL.
 */
LinaResult *lina_script_run_with_stats(const LinaScript *script,
                                       const LinaInput *inputs, size_t input_count,
                                       const LinaRunOptions *options,
                                       LinaRunStats *stats, LinaError **error);

/*
 * Runs a script as lina_script_run does, but returns the result as a
 * native value (media type LINA_VALUE_MEDIA_TYPE) whatever its output
 * directive says. Functions and types have no native form (LR007).
 */
LinaResult *lina_script_run_value(const LinaScript *script, const LinaInput *inputs,
                                  size_t input_count, const LinaRunOptions *options,
                                  LinaError **error);

/*
 * Runs a script on inputs given as bytes and through read callbacks, and
 * writes the output through write (with write_user_data). A "payload"
 * reader is read record by record when the script streams (a map/filter
 * pipeline over payload, see `lina stream-plan`): memory then stays flat,
 * the output is written as it is produced, and an error in a later record
 * leaves the earlier output written. Other readers are read whole first.
 * Returns LINA_RUN_STREAMED or LINA_RUN_MATERIALIZED, or -1 with *error
 * set. The output media type is lina_script_output_media_type.
 */
int32_t lina_script_run_stream(const LinaScript *script, const LinaInput *inputs,
                               size_t input_count, const LinaReader *readers,
                               size_t reader_count, LinaWriteFn write,
                               void *write_user_data, const LinaRunOptions *options,
                               LinaError **error);

/*
 * The compiled program as bytes for lina_engine_load, for compiling at
 * build time and loading at start-up. The result's media type is
 * "application/vnd.lina.program". The bytes load only into the same Lina
 * version. Returns NULL with *error set (LI094) for a script with a
 * constant that has no binary form. Free with lina_result_free.
 */
LinaResult *lina_script_serialize(const LinaScript *script, LinaError **error);

/*
 * Loads a program written by lina_script_serialize. The program holds every
 * module it imports; the engine's module roots are not read. Returns NULL
 * with *error set (LI093) when the bytes come from another Lina version or
 * are damaged. Free the script with lina_script_free.
 */
LinaScript *lina_engine_load(const LinaEngine *engine, const uint8_t *bytes,
                             size_t len, LinaError **error);

/* Releases a script. No run may be in progress on it. */
void lina_script_free(LinaScript *script);

/* The output bytes (NULL when empty), valid until the result is freed. */
const uint8_t *lina_result_bytes(const LinaResult *result);

/* The number of output bytes. */
size_t lina_result_len(const LinaResult *result);

/* The media type of the output. Owned by the result. */
const char *lina_result_media_type(const LinaResult *result);

/* Releases a result. */
void lina_result_free(LinaResult *result);

/* The stable error code, such as "LP001" or "LR010". Owned by the error. */
const char *lina_error_code(const LinaError *error);

/* The stage: "syntax", "compile", "runtime", "format", "io", "argument"
 * or "internal". Owned by the error. */
const char *lina_error_kind(const LinaError *error);

/* The message, without location. Owned by the error. */
const char *lina_error_message(const LinaError *error);

/* The script or module name the error refers to; "" if unknown. */
const char *lina_error_module(const LinaError *error);

/* A hint on how to fix the error, or NULL. Owned by the error. */
const char *lina_error_help(const LinaError *error);

/* Where in the input or output data the error happened, such as
 * "payload.items[2].price" or "output.rows[0]"; NULL when unknown. Owned by
 * the error. */
const char *lina_error_data_path(const LinaError *error);

/* The error rendered like a compiler diagnostic, with the source line and a
 * caret when the location is known. Owned by the error. */
const char *lina_error_rendered(const LinaError *error);

/* The 1-based line of the error in its module, or 0 if unknown. */
uint32_t lina_error_line(const LinaError *error);

/* The 1-based column (in characters), or 0 if unknown. */
uint32_t lina_error_column(const LinaError *error);

/* Releases an error. */
void lina_error_free(LinaError *error);

/* Creates a cancellation token, not raised. Free with lina_cancel_free. */
LinaCancel *lina_cancel_new(void);

/* Raises the token; runs using it stop soon with LR011. Any thread. */
void lina_cancel_cancel(const LinaCancel *cancel);

/* Lowers the token so it can be reused. */
void lina_cancel_reset(const LinaCancel *cancel);

/* 1 if the token is raised, else 0. */
int32_t lina_cancel_is_cancelled(const LinaCancel *cancel);

/* Releases a token. Runs that already started with it are unaffected, but
 * no call may be reading the pointer at the time. */
void lina_cancel_free(LinaCancel *cancel);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* LINA_H */
