/* The program's `main` (its own object, so a library built with `pikoc build --lib` has
 * none; spec §12.4). */
#include "pikoc_rt.h"

#include <stdio.h>

void pikoc_runtime_start(int argc, char **argv);

int main(int argc, char **argv) {
    pikoc_runtime_start(argc, argv);
    pikoc_entry();
    pikoc_run_at_exit();
    fflush(stdout);
    return 0;
}
