/* FerrisKit for C: 254 offline tools for PDFs, images, data, text and more.
 * For C++, ferriskit.hpp is easier.
 *
 * All text is UTF-8. Different threads may run tools at the same time, each with its own input. */
#ifndef FERRISKIT_H
#define FERRISKIT_H

#include <stddef.h>

#if defined(_WIN32)
#define FERRISKIT_API __declspec(dllimport)
#else
#define FERRISKIT_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

/* Text or bytes owned by the library. Text has no zero at the end, so use `size`. `data` is NULL when there is nothing. */
typedef struct {
    const char *data;
    size_t size;
} ferriskit_view;

typedef struct ferriskit_input ferriskit_input;
typedef struct ferriskit_output ferriskit_output;

/* What a tool works on. The library copies everything it is given. */
FERRISKIT_API ferriskit_input *ferriskit_input_new(void);
FERRISKIT_API void ferriskit_input_free(ferriskit_input *input);
FERRISKIT_API void ferriskit_input_text(ferriskit_input *input, const char *text, size_t size);
FERRISKIT_API void ferriskit_input_file(ferriskit_input *input, const char *name, const void *data, size_t size);
/* Options are text, such as "target_kb" and "200". ferriskit_tools_json lists them. */
FERRISKIT_API void ferriskit_input_option(ferriskit_input *input, const char *name, const char *value);

/* Runs one tool. `input` may be NULL. Never returns NULL: check ferriskit_output_error first, then free the output. */
FERRISKIT_API ferriskit_output *ferriskit_run(const char *tool, const ferriskit_input *input);
/* Also ends every view taken from this output. */
FERRISKIT_API void ferriskit_output_free(ferriskit_output *output);

/* Why the tool failed, or a NULL `data` when it worked. */
FERRISKIT_API ferriskit_view ferriskit_output_error(const ferriskit_output *output);
FERRISKIT_API ferriskit_view ferriskit_output_text(const ferriskit_output *output);
/* A formatted version, for the tools that make one. */
FERRISKIT_API ferriskit_view ferriskit_output_html(const ferriskit_output *output);
/* The files the tool made. Nothing is written to disk. */
FERRISKIT_API size_t ferriskit_output_file_count(const ferriskit_output *output);
FERRISKIT_API ferriskit_view ferriskit_output_file_name(const ferriskit_output *output, size_t index);
FERRISKIT_API ferriskit_view ferriskit_output_file_data(const ferriskit_output *output, size_t index);
/* Details, such as page counts and sizes. */
FERRISKIT_API size_t ferriskit_output_info_count(const ferriskit_output *output);
FERRISKIT_API ferriskit_view ferriskit_output_info_name(const ferriskit_output *output, size_t index);
FERRISKIT_API ferriskit_view ferriskit_output_info_value(const ferriskit_output *output, size_t index);

/* Every tool with its options under "inputs", as JSON. Stays valid while the program runs. */
FERRISKIT_API ferriskit_view ferriskit_tools_json(void);

#ifdef __cplusplus
}
#endif
#endif
