/* A C host using lina.h, built and run by tests/c_smoke.rs. */
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "lina.h"

/* The Rust side passes its own layout, so the header cannot drift. */
_Static_assert(sizeof(LinaRunOptions) == RUST_RUN_OPTIONS_SIZE, "LinaRunOptions size");
_Static_assert(offsetof(LinaRunOptions, time_zone) == RUST_RUN_OPTIONS_TIME_ZONE, "time_zone offset");
_Static_assert(offsetof(LinaRunOptions, cancel) == RUST_RUN_OPTIONS_CANCEL, "cancel offset");
_Static_assert(offsetof(LinaRunOptions, properties) == RUST_RUN_OPTIONS_PROPERTIES, "properties offset");
_Static_assert(offsetof(LinaRunOptions, property_user_data) == RUST_RUN_OPTIONS_PROPERTY_USER_DATA,
               "property_user_data offset");
_Static_assert(sizeof(LinaProperty) == RUST_PROPERTY_SIZE, "LinaProperty size");
_Static_assert(sizeof(LinaInput) == RUST_INPUT_SIZE, "LinaInput size");
_Static_assert(offsetof(LinaInput, mime) == RUST_INPUT_MIME, "mime offset");
_Static_assert(sizeof(LinaReader) == RUST_READER_SIZE, "LinaReader size");
_Static_assert(offsetof(LinaReader, mime) == RUST_READER_MIME, "reader mime offset");
_Static_assert(sizeof(LinaRunStats) == RUST_RUN_STATS_SIZE, "LinaRunStats size");
_Static_assert(offsetof(LinaRunStats, elapsed_us) == RUST_RUN_STATS_ELAPSED, "elapsed_us offset");

#define CHECK(cond)                                                     \
    do {                                                                \
        if (!(cond)) {                                                  \
            fprintf(stderr, "check failed at line %d: %s\n", __LINE__, #cond); \
            return 1;                                                   \
        }                                                               \
    } while (0)

static int logged = 0;

/* A read callback over a string, three bytes at a time. */
typedef struct Source {
    const char *text;
    size_t at;
} Source;

static intptr_t read_source(void *user_data, uint8_t *buffer, size_t capacity) {
    Source *source = user_data;
    size_t left = strlen(source->text) - source->at;
    size_t count = left < capacity ? left : capacity;
    if (count > 3) {
        count = 3;
    }
    memcpy(buffer, source->text + source->at, count);
    source->at += count;
    return (intptr_t)count;
}

/* A write callback appending to a fixed buffer. */
typedef struct Sink {
    char bytes[256];
    size_t len;
} Sink;

static int32_t write_sink(void *user_data, const uint8_t *bytes, size_t len) {
    Sink *sink = user_data;
    if (sink->len + len >= sizeof(sink->bytes)) {
        return 1;
    }
    memcpy(sink->bytes + sink->len, bytes, len);
    sink->len += len;
    sink->bytes[sink->len] = '\0';
    return 0;
}

static void on_log(int32_t level, const char *prefix, const char *text, void *user_data) {
    (void)text;
    if (level == LINA_LOG_INFO && strcmp(prefix, "count") == 0 && user_data == &logged) {
        logged++;
    }
}

/* A property callback that knows only "port". */
static const char *lookup_property(void *user_data, const char *name) {
    (void)user_data;
    return strcmp(name, "port") == 0 ? "8080" : NULL;
}

int main(void) {
    CHECK(lina_abi_version() == LINA_ABI_VERSION);
    CHECK(strlen(lina_version()) > 0);

    LinaError *error = NULL;
    LinaEngine *engine = lina_engine_new(NULL, 0, &error);
    CHECK(engine != NULL && error == NULL);

    const char *source =
        "%lina 0.1\n"
        "output application/json\n"
        "---\n"
        "{ total: sum(payload.items map ((i) -> i.price)), n: log(\"count\", sizeOf(payload.items)) }";
    LinaScript *script = lina_engine_compile(engine, (const uint8_t *)source, strlen(source), "smoke.lina", NULL, &error);
    CHECK(script != NULL && error == NULL);
    CHECK(strcmp(lina_script_output_media_type(script), "application/json") == 0);

    const char *payload = "{\"items\": [{\"price\": 2}, {\"price\": 40}]}";
    LinaInput input = {"payload", (const uint8_t *)payload, strlen(payload), "application/json"};
    LinaRunOptions options;
    lina_run_options_init(&options);
    CHECK(options.size == sizeof(LinaRunOptions));
    options.max_call_depth = 100;
    options.log = on_log;
    options.log_user_data = &logged;
    LinaCancel *cancel = lina_cancel_new();
    options.cancel = cancel;

    LinaResult *result = lina_script_run(script, &input, 1, &options, &error);
    CHECK(result != NULL && error == NULL);
    CHECK(strcmp(lina_result_media_type(result), "application/json") == 0);
    size_t len = lina_result_len(result);
    char *json = malloc(len + 1);
    CHECK(json != NULL);
    memcpy(json, lina_result_bytes(result), len);
    json[len] = '\0';
    CHECK(strstr(json, "42") != NULL);
    CHECK(logged == 1);
    free(json);
    lina_result_free(result);

    /* A run with stats reports the steps it took. */
    LinaRunStats stats;
    lina_run_stats_init(&stats);
    CHECK(stats.size == sizeof(LinaRunStats) && stats.steps == 0);
    result = lina_script_run_with_stats(script, &input, 1, &options, &stats, &error);
    CHECK(result != NULL && error == NULL);
    CHECK(stats.size == sizeof(LinaRunStats));
    CHECK(stats.steps > 0 && stats.peak_depth > 0);
    CHECK(stats.elapsed_us >= stats.eval_us);
    lina_result_free(result);

    /* A raised token stops the next run. */
    lina_cancel_cancel(cancel);
    CHECK(lina_cancel_is_cancelled(cancel) == 1);
    const char *spin = "%lina 0.1\nvar fib = (n) -> if (n < 2) n else fib(n - 1) + fib(n - 2)\n---\nfib(40)";
    LinaScript *slow = lina_engine_compile(engine, (const uint8_t *)spin, strlen(spin), NULL, NULL, &error);
    CHECK(slow != NULL);
    CHECK(lina_script_run(slow, NULL, 0, &options, &error) == NULL);
    CHECK(strcmp(lina_error_code(error), "LR011") == 0);
    lina_error_free(error);
    lina_script_free(slow);
    lina_cancel_free(cancel);

    /* Compile errors carry a code and a location. */
    const char *broken = "%lina 0.1\n---\npayload.";
    CHECK(lina_engine_compile(engine, (const uint8_t *)broken, strlen(broken), "broken.lina", NULL, &error) == NULL);
    CHECK(error != NULL);
    CHECK(strcmp(lina_error_code(error), "LP001") == 0);
    CHECK(strcmp(lina_error_kind(error), "syntax") == 0);
    CHECK(lina_error_line(error) == 3 && lina_error_column(error) == 9);
    CHECK(strstr(lina_error_rendered(error), "broken.lina:3:9") != NULL);
    lina_error_free(error);

    /* NULL handles are reported, not dereferenced. */
    CHECK(lina_script_run(NULL, NULL, 0, NULL, &error) == NULL);
    CHECK(strcmp(lina_error_code(error), "LI090") == 0);
    lina_error_free(error);

    /* A payload read through a callback streams record by record. */
    const char *pipeline = "%lina 0.1\noutput application/json indent=false\n---\npayload map ($.price * 2)";
    LinaScript *mapper = lina_engine_compile(engine, (const uint8_t *)pipeline, strlen(pipeline), NULL, NULL, &error);
    CHECK(mapper != NULL);
    Source stream = {"[{\"price\": 2}, {\"price\": 40}]", 0};
    LinaReader reader = {"payload", read_source, &stream, "application/json"};
    Sink sink = {{0}, 0};
    CHECK(lina_script_run_stream(mapper, NULL, 0, &reader, 1, write_sink, &sink, NULL, &error) == LINA_RUN_STREAMED);
    CHECK(error == NULL);
    CHECK(strcmp(sink.bytes, "[4,80]") == 0);

    /* A compiled program loads into another engine. */
    LinaResult *program = lina_script_serialize(mapper, &error);
    CHECK(program != NULL && error == NULL);
    LinaEngine *other = lina_engine_new(NULL, 0, &error);
    CHECK(other != NULL);
    LinaScript *loaded = lina_engine_load(other, lina_result_bytes(program), lina_result_len(program), &error);
    CHECK(loaded != NULL && error == NULL);
    lina_result_free(program);
    stream.at = 0;
    sink.len = 0;
    CHECK(lina_script_run_stream(loaded, NULL, 0, &reader, 1, write_sink, &sink, NULL, &error) == LINA_RUN_STREAMED);
    CHECK(strcmp(sink.bytes, "[4,80]") == 0);
    lina_script_free(loaded);
    lina_engine_free(other);
    lina_script_free(mapper);

    /* prop() answers from the run's properties and callback. */
    const char *uses_p = "%lina 0.1\nimport prop from lina::Runtime\noutput application/json indent=false\n---\n[prop('host'), prop('port'), prop('none')]";
    LinaScript *props = lina_engine_compile(engine, (const uint8_t *)uses_p, strlen(uses_p), NULL, NULL, &error);
    CHECK(props != NULL && error == NULL);
    LinaProperty property = {"host", "example.org"};
    LinaRunOptions with_props;
    lina_run_options_init(&with_props);
    with_props.properties = &property;
    with_props.property_count = 1;
    with_props.property = lookup_property;
    LinaResult *answered = lina_script_run(props, NULL, 0, &with_props, &error);
    CHECK(answered != NULL && error == NULL);
    CHECK(lina_result_len(answered) == strlen("[\"example.org\",\"8080\",null]"));
    CHECK(memcmp(lina_result_bytes(answered), "[\"example.org\",\"8080\",null]", lina_result_len(answered)) == 0);
    lina_result_free(answered);
    lina_script_free(props);

    /* Native values in and out: the string "ab" doubled as application/java. */
    const uint8_t native[] = {6, 2, 0, 0, 0, 'a', 'b'};
    LinaInput value_input = {"payload", native, sizeof(native), LINA_VALUE_MEDIA_TYPE};
    const char *java = "%lina 0.1\noutput application/java\n---\npayload ++ payload";
    LinaScript *doubler = lina_engine_compile(engine, (const uint8_t *)java, strlen(java), NULL, NULL, &error);
    CHECK(doubler != NULL && error == NULL);
    LinaResult *doubled = lina_script_run(doubler, &value_input, 1, NULL, &error);
    CHECK(doubled != NULL && error == NULL);
    CHECK(strcmp(lina_result_media_type(doubled), LINA_VALUE_MEDIA_TYPE) == 0);
    const uint8_t expected[] = {6, 4, 0, 0, 0, 'a', 'b', 'a', 'b'};
    CHECK(lina_result_len(doubled) == sizeof(expected));
    CHECK(memcmp(lina_result_bytes(doubled), expected, sizeof(expected)) == 0);
    lina_result_free(doubled);
    lina_script_free(doubler);

    lina_script_free(script);
    lina_engine_free(engine);
    puts("lina smoke ok");
    return 0;
}
