/* The C header must work from plain C. */
#include "ferriskit.h"
#include <stdio.h>
#include <string.h>

int main(void) {
    ferriskit_input *input = ferriskit_input_new();
    ferriskit_input_text(input, "{\"a\": 1}", 8);
    ferriskit_output *output = ferriskit_run("json-to-yaml", input);
    ferriskit_view text = ferriskit_output_text(output);
    int ok = ferriskit_output_error(output).data == NULL && text.size >= 4 && memcmp(text.data, "a: 1", 4) == 0;
    ferriskit_output_free(output);
    ferriskit_input_free(input);

    output = ferriskit_run("no-such-tool", NULL);
    ok = ok && ferriskit_output_error(output).data != NULL && ferriskit_output_file_name(output, 5).data == NULL;
    ferriskit_output_free(output);
    puts(ok ? "ok" : "FAILED");
    return !ok;
}
